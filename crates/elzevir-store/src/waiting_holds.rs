// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup read from SQLite (docs/specs/circulation/holds.md,
//! items 26 to 35). The list reads the same holds the home counts; its actions notify
//! again, move the last day and cancel.

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::HoldRefused;
use elzevir_app::waiting_holds::{
    MOST_HOLDS_AT_ONCE, WaitingAction, WaitingHold, WaitingHoldsActed, WaitingHoldsChange,
    WaitingRefusal,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::holds::{date, end_hold, fix_priority};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: HoldRefused) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(refusal)))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The waiting holds at `branch`, or at every branch.
pub(crate) fn waiting_holds(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<Vec<WaitingHold>> {
    // `found = 'W'` is the predicate of the home count (pending.rs), so with no branch
    // the list and the count agree.
    let mut statement = connection.prepare_cached(
        "SELECT h.id, h.patron_id, p.surname, p.first_name, n.title, i.barcode,
                h.pickup_id, b.name, h.waiting_since, h.expires_on
         FROM holds h
         JOIN patrons p ON p.id = h.patron_id
         JOIN instances n ON n.id = h.instance_id
         JOIN branches b ON b.id = h.pickup_id
         LEFT JOIN items i ON i.id = h.item_id
         WHERE h.found = 'W' AND (?1 IS NULL OR h.pickup_id = ?1)",
    )?;
    statement
        .query_map([branch.map(|branch| branch.0)], |row| {
            let since: Option<String> = row.get(8)?;
            let last: Option<String> = row.get(9)?;
            Ok(WaitingHold {
                hold: HoldId(row.get(0)?),
                patron: PatronId(row.get(1)?),
                surname: row.get(2)?,
                first_name: row.get(3)?,
                title: row.get(4)?,
                barcode: row
                    .get::<_, Option<String>>(5)?
                    .filter(|barcode| !barcode.is_empty()),
                pickup_id: BranchId(row.get(6)?),
                pickup: row.get(7)?,
                waiting_since: since.map(|day| date(&day, 8)).transpose()?,
                last_day: last.map(|day| date(&day, 9)).transpose()?,
            })
        })?
        .collect()
}

/// A waiting hold as an action reads it.
struct Waiting {
    patron: PatronId,
    instance: i64,
    pickup: BranchId,
    item: Option<i64>,
    last_day: Option<String>,
}

fn waiting(connection: &Connection, hold: HoldId) -> rusqlite::Result<Option<Waiting>> {
    connection
        .query_row(
            "SELECT patron_id, instance_id, pickup_id, item_id, expires_on
             FROM holds WHERE id = ?1 AND found = 'W'",
            [hold.0],
            |row| {
                Ok(Waiting {
                    patron: PatronId(row.get(0)?),
                    instance: row.get(1)?,
                    pickup: BranchId(row.get(2)?),
                    item: row.get(3)?,
                    last_day: row.get(4)?,
                })
            },
        )
        .optional()
}

/// Applies `circ.act_on_waiting_holds` inside the writer's transaction: each hold that
/// still waits takes the action; the others are reported and left as they are.
///
/// Koha: `circ/waitingreserves.pl` (cancel) and `reserve/modrequest.pl` (`ModReserve`
/// with `expirationdate`); notifying again has no Koha counterpart.
pub(crate) fn act(connection: &Connection, change: &WaitingHoldsChange) -> Applied {
    if change.holds.len() > MOST_HOLDS_AT_ONCE {
        return Err(refused(HoldRefused::TooManyAtOnce {
            most: MOST_HOLDS_AT_ONCE,
        }));
    }
    let today = change.at.date();
    let reason = match change.action {
        WaitingAction::Cancel(Some(reason)) => Some(
            crate::hold_reasons::name(connection, reason)
                .map_err(storage)?
                .ok_or_else(|| refused(HoldRefused::UnknownReason))?,
        ),
        _ => None,
    };
    let mut acted = WaitingHoldsActed::default();
    for &hold in &change.holds {
        let Some(found) = waiting(connection, hold).map_err(storage)? else {
            acted.refused.push((hold, WaitingRefusal::NotWaiting));
            continue;
        };
        let outcome = match change.action {
            WaitingAction::NotifyAgain => notify_again(connection, &found, &change.at),
            WaitingAction::ChangeLastDay(day) if day < today => {
                Ok(Err(WaitingRefusal::DayPassed(day)))
            }
            WaitingAction::ChangeLastDay(day) => connection
                .execute(
                    "UPDATE holds SET expires_on = ?2 WHERE id = ?1",
                    params![hold.0, day.to_string()],
                )
                .map(|_| Ok(())),
            WaitingAction::Cancel(_) => end_hold(
                connection,
                hold.0,
                &change.at.to_string(),
                ("CANCELLED", reason.as_deref()),
            )
            .and_then(|()| fix_priority(connection, found.instance))
            .map(Ok),
        }
        .map_err(storage)?;
        match outcome {
            Ok(()) => acted.done.push((hold, found.patron)),
            Err(refusal) => acted.refused.push((hold, refusal)),
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::WaitingHoldsActed(acted),
    ))
}

/// Queues the "hold waiting" notice again, with the hold's last day as it is now.
fn notify_again(
    connection: &Connection,
    found: &Waiting,
    at: &jiff::Zoned,
) -> rusqlite::Result<Result<(), WaitingRefusal>> {
    let (Some(item), Some(last_day)) = (found.item, found.last_day.as_deref()) else {
        // A hold brought from Koha without its Item or last day has nothing to tell.
        return Ok(Err(WaitingRefusal::NoNotice));
    };
    let notice = crate::notices::WaitingHold {
        patron: found.patron,
        pickup: found.pickup,
        item,
        until: date(last_day, 4)?,
    };
    Ok(
        if crate::notices::queue_hold_notice(connection, &notice, at)? {
            Ok(())
        } else {
            Err(WaitingRefusal::NoNotice)
        },
    )
}
