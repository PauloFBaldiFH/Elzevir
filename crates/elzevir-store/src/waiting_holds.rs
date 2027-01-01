// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup read from SQLite (docs/specs/circulation/holds.md,
//! items 26 to 46). The list reads the same holds the home counts; its actions notify
//! again, move the last day, cancel, and collect the Item read from the hold shelf. The
//! Items that passed to the next hold by themselves are told to their branch (item 18b.6).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldRefused, PatronTold};
use elzevir_app::loans::checked_barcode;
use elzevir_app::notices::PassedOnReport;
use elzevir_app::waiting_holds::{
    CollectWaitingHold, CollectedDestination, LeftOnShelf, MOST_HOLDS_AT_ONCE, PassedOnHold,
    QueuedRequest, WaitingAction, WaitingGroup, WaitingHold, WaitingHoldCollected,
    WaitingHoldsActed, WaitingHoldsChange, WaitingRefusal,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::branch_desks::PICKUP;
use crate::circulation_rules::read_rules;
use crate::holds::{date, end_hold, fix_priority};
use crate::notices::first_run_today;
use crate::returns::{Item, find_item, hold_answered, item_with_id, open_transfer};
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
    let mut statement = connection.prepare_cached(&format!(
        "SELECT h.id, h.patron_id, p.surname, coalesce(p.preferred_name, p.first_name), n.title, i.barcode,
                h.pickup_id, {PICKUP}, h.waiting_since, h.expires_on, r.hold_id IS NOT NULL
         FROM holds h
         JOIN patrons p ON p.id = h.patron_id
         JOIN instances n ON n.id = h.instance_id
         JOIN branches b ON b.id = h.pickup_id
         LEFT JOIN items i ON i.id = h.item_id
         LEFT JOIN hold_cancellation_requests r ON r.hold_id = h.id
         WHERE h.found = 'W' AND (?1 IS NULL OR h.pickup_id = ?1)",
    ))?;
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
                asked_to_cancel: row.get(10)?,
            })
        })?
        .collect()
}

/// The holds that took the Item of an expired one by themselves, by the branch whose hold
/// shelf has the Item: the pickup branch, or the one it is to be sent from.
pub(crate) fn passed_on_holds(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<Vec<PassedOnHold>> {
    connection
        .prepare_cached(
            "SELECT h.id, h.patron_id, p.surname, p.first_name, n.title, i.barcode, a.name,
                    CASE WHEN h.found = 'T' THEN b.name END, h.passed_on
             FROM holds h
             JOIN patrons p ON p.id = h.patron_id
             JOIN instances n ON n.id = h.instance_id
             JOIN items i ON i.id = h.item_id
             JOIN branches b ON b.id = h.pickup_id
             LEFT JOIN transfers t ON h.found = 'T' AND t.item_id = h.item_id
                                  AND t.arrived_at IS NULL
             JOIN branches a ON a.id = coalesce(t.from_branch, h.pickup_id)
             WHERE h.passed_on IS NOT NULL AND h.found IN ('W', 'T')
               AND (?1 IS NULL OR a.id = ?1)
             ORDER BY h.passed_on, h.id",
        )?
        .query_map([branch.map(|branch| branch.0)], |row| {
            Ok(PassedOnHold {
                hold: HoldId(row.get(0)?),
                patron: PatronId(row.get(1)?),
                surname: row.get(2)?,
                first_name: row.get(3)?,
                title: row.get(4)?,
                barcode: row
                    .get::<_, Option<String>>(5)?
                    .filter(|barcode| !barcode.is_empty()),
                at: row.get(6)?,
                send_to: row.get(7)?,
                since: date(&row.get::<_, String>(8)?, 8)?,
            })
        })?
        .collect()
}

/// An Item the hourly run left without a hold: the last thing written about where it is is
/// that run, in the year before the newest one. `i` is the Item and `l` the entry of the run
/// in the log, which links the Items it left (holds.md, item 26a).
const LEFT_BY_THE_RUN: &str = "l.kind = 'circ.expire_holds'
      AND l.at >= (SELECT date(substr(max(newest.at), 1, 10), '-1 year')
                   FROM audit_log newest WHERE newest.kind = 'circ.expire_holds')
      AND i.lost = 0 AND i.withdrawn = 0
      AND (i.last_seen IS NULL
           OR substr(i.last_seen, 1, 10)
              <= substr(json_extract(l.command, '$.Circulation.ExpireHolds.at'), 1, 10))
      AND NOT EXISTS (SELECT 1 FROM holds h WHERE h.item_id = i.id AND h.found IS NOT NULL)
      AND NOT EXISTS (SELECT 1 FROM items_out o WHERE o.item_id = i.id)
      AND NOT EXISTS (SELECT 1 FROM transfers t
                      WHERE t.item_id = i.id AND t.arrived_at IS NULL)
      AND NOT EXISTS (
          SELECT 1 FROM audit_entities later JOIN audit_log since ON since.seq = later.audit_seq
          WHERE later.entity_kind = 4 AND later.entity_id = i.id AND later.audit_seq > l.seq
            AND since.kind IN ('circ.checkin', 'circ.checkout', 'circ.undo_checkout',
                               'circ.transfer', 'circ.shipment', 'circ.collect_waiting_hold',
                               'circ.set_hold_aside', 'circ.item_found_again',
                               'circ.expire_holds'))";

/// The Items the hourly run left without a hold on the hold shelf of `branch`, or of every
/// branch, that nobody read since.
pub(crate) fn left_on_shelf(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<Vec<LeftOnShelf>> {
    connection
        .prepare_cached(&format!(
            "SELECT n.title, i.barcode, b.name,
                    substr(json_extract(l.command, '$.Circulation.ExpireHolds.at'), 1, 10)
             FROM audit_log l INDEXED BY audit_by_kind
             JOIN audit_entities e ON e.audit_seq = l.seq AND e.entity_kind = 4
             JOIN items i ON i.id = e.entity_id
             JOIN instances n ON n.id = i.instance_id
             JOIN branches b ON b.id = i.holding_branch
             WHERE {LEFT_BY_THE_RUN} AND (?1 IS NULL OR b.id = ?1)
             ORDER BY l.seq, i.id"
        ))?
        .query_map([branch.map(|branch| branch.0)], |row| {
            Ok(LeftOnShelf {
                title: row.get(0)?,
                barcode: row
                    .get::<_, Option<String>>(1)?
                    .filter(|barcode| !barcode.is_empty()),
                at: row.get(2)?,
                since: date(&row.get::<_, String>(3)?, 3)?,
            })
        })?
        .collect()
}

/// Whether the hourly run left this Item without a hold and nobody read it since.
fn was_left(connection: &Connection, item: i64) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(&format!(
            "SELECT 1 FROM audit_entities e
             JOIN audit_log l ON l.seq = e.audit_seq
             JOIN items i ON i.id = e.entity_id
             WHERE e.entity_kind = 4 AND e.entity_id = ?1 AND {LEFT_BY_THE_RUN}"
        ))?
        .exists([item])
}

/// The holds still in the queue whose patrons asked the staff to cancel them.
pub(crate) fn queued_requests(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<Vec<QueuedRequest>> {
    connection
        .prepare_cached(
            "SELECT h.id, h.patron_id, p.surname, coalesce(p.preferred_name, p.first_name),
                    n.title, b.name, h.priority, r.requested_at
             FROM hold_cancellation_requests r
             JOIN holds h ON h.id = r.hold_id
             JOIN patrons p ON p.id = h.patron_id
             JOIN instances n ON n.id = h.instance_id
             JOIN branches b ON b.id = h.pickup_id
             WHERE h.found IS NULL AND (?1 IS NULL OR h.pickup_id = ?1)
             ORDER BY r.requested_at, h.id",
        )?
        .query_map([branch.map(|branch| branch.0)], |row| {
            Ok(QueuedRequest {
                hold: HoldId(row.get(0)?),
                patron: PatronId(row.get(1)?),
                surname: row.get(2)?,
                first_name: row.get(3)?,
                title: row.get(4)?,
                pickup: row.get(5)?,
                priority: row.get(6)?,
                asked_on: date(&row.get::<_, String>(7)?, 7)?,
            })
        })?
        .collect()
}

/// A hold of the list as an action reads it: one that waits, or one in the queue whose
/// patron asked to cancel it.
struct Waiting {
    in_queue: bool,
    patron: PatronId,
    instance: i64,
    pickup: BranchId,
    item: Option<i64>,
    last_day: Option<String>,
    asked_to_cancel: bool,
}

fn waiting(connection: &Connection, hold: HoldId) -> rusqlite::Result<Option<Waiting>> {
    connection
        .query_row(
            "SELECT patron_id, instance_id, pickup_id, item_id, expires_on,
                    EXISTS (SELECT 1 FROM hold_cancellation_requests WHERE hold_id = ?1),
                    found IS NULL
             FROM holds WHERE id = ?1
               AND (found = 'W' OR (found IS NULL AND EXISTS
                    (SELECT 1 FROM hold_cancellation_requests WHERE hold_id = ?1)))",
            [hold.0],
            |row| {
                Ok(Waiting {
                    patron: PatronId(row.get(0)?),
                    instance: row.get(1)?,
                    pickup: BranchId(row.get(2)?),
                    item: row.get(3)?,
                    last_day: row.get(4)?,
                    asked_to_cancel: row.get(5)?,
                    in_queue: row.get(6)?,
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
pub(crate) fn act(
    connection: &Connection,
    change: &WaitingHoldsChange,
    policy: &CirculationPolicy,
) -> Applied {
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
            // Only cancelling makes sense for a hold with nothing on the shelf.
            WaitingAction::NotifyAgain | WaitingAction::ChangeLastDay(_) if found.in_queue => {
                Ok(Err(WaitingRefusal::NotWaiting))
            }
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
            WaitingAction::Cancel(_) => crate::hold_cancellation_notice::cancel(
                connection,
                hold.0,
                reason.as_deref(),
                &change.at,
            )
            .and_then(|_| fix_priority(connection, found.instance))
            .map(Ok),
        }
        .map_err(storage)?;
        match outcome {
            Ok(()) => {
                acted.done.push((hold, found.patron));
                if let (WaitingAction::Cancel(_), Some(item)) = (change.action, found.item)
                    && policy.send_when_cancelled().value
                    && let CollectedDestination::Transfer { .. } =
                        left_the_shelf(connection, item, (&change.at, policy)).map_err(storage)?
                {
                    acted.sent.push(hold);
                }
            }
            Err(refusal) => acted.refused.push((hold, refusal)),
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::WaitingHoldsActed(acted),
    ))
}

/// Applies `circ.collect_waiting_hold`: cancels the hold that the Item read waits for, past
/// its last day or with its patron's request to cancel it, and records the transfer home when no other hold can take the Item.
///
/// Koha: `circ/waitingreserves.pl`, `cancel` (`C4::Reserves::ModReserveCancelAll`, then
/// `ModItemTransfer` with the reason `CancelReserve`)
pub(crate) fn collect(
    connection: &Connection,
    request: &CollectWaitingHold,
    policy: &CirculationPolicy,
) -> Applied {
    let item = match checked_barcode(&request.barcode) {
        Some(barcode) => find_item(connection, barcode, request.at.date()).map_err(storage)?,
        None => None,
    }
    .ok_or_else(|| refused(HoldRefused::UnknownBarcode))?;
    let hold = connection
        .query_row(
            "SELECT id FROM holds WHERE item_id = ?1 AND found = 'W'",
            [item.id],
            |row| row.get(0).map(HoldId),
        )
        .optional()
        .map_err(storage)?;
    let Some(hold) = hold else {
        // The hourly run ended its hold already: the reading only says where it goes.
        if !was_left(connection, item.id).map_err(storage)? {
            return Err(refused(HoldRefused::NoWaitingHold));
        }
        let destination = send_on(connection, &item, (&request.at, policy)).map_err(storage)?;
        return Ok(WriteOutput::Circulation(
            CirculationOutput::WaitingHoldCollected(WaitingHoldCollected {
                hold: None,
                destination,
            }),
        ));
    };
    let found = waiting(connection, hold)
        .map_err(storage)?
        .ok_or_else(|| refused(HoldRefused::NoWaitingHold))?;
    let last_day = found
        .last_day
        .as_deref()
        .map(|day| date(day, 4))
        .transpose()
        .map_err(storage)?;
    let group = WaitingGroup::of(found.asked_to_cancel, last_day, request.at.date());
    if !group.is_to_collect() {
        return Err(refused(HoldRefused::NotPastLastDay(last_day)));
    }
    let at = request.at.to_string();
    end_hold(connection, hold.0, &at, ("CANCELLED", None)).map_err(storage)?;
    fix_priority(connection, found.instance).map_err(storage)?;
    let destination = send_on(connection, &item, (&request.at, policy)).map_err(storage)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::WaitingHoldCollected(WaitingHoldCollected {
            hold: Some((hold, found.patron)),
            destination,
        }),
    ))
}

/// [`send_on`] for the Item `id`, whose waiting hold was just cancelled.
fn left_the_shelf(
    connection: &Connection,
    id: i64,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<CollectedDestination> {
    let item = item_with_id(connection, id, at.date())?;
    send_on(connection, &item, (at, policy))
}

/// Where an Item goes once its waiting hold is cancelled; the transfer home starts here when
/// no other hold can take it.
///
/// Koha: `circ/waitingreserves.pl`, `cancel`.
fn send_on(
    connection: &Connection,
    item: &Item,
    (at, policy): (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<CollectedDestination> {
    let rules = read_rules(connection)?;
    let there = (item.holding, (at.date(), at.date()), policy);
    let next = hold_answered(connection, &rules, item, there)?;
    let destination = CollectedDestination::of(
        next.map(|next| next.pickup),
        item.holding,
        item.home,
        item.lost != 0,
    );
    // An Item that somebody has travels nowhere: its return decides where it goes.
    let away = connection
        .prepare_cached("SELECT 1 FROM items_out WHERE item_id = ?1")?
        .exists([item.id])?;
    if let CollectedDestination::Transfer { to } = destination
        && !away
        && open_transfer(connection, item.id)?.is_none()
    {
        connection.execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (?1, ?2, ?3, 'CancelReserve', ?4)",
            params![item.id, item.holding.0, to.0, at.to_string()],
        )?;
    }
    Ok(destination)
}

/// Queues the "hold waiting" notice again, with the hold's last day as it is now.
fn notify_again(
    connection: &Connection,
    found: &Waiting,
    at: &Zoned,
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
        match crate::notices::queue_hold_notice(connection, &notice, at)? {
            PatronTold::Message | PatronTold::Paper => Ok(()),
            PatronTold::Nothing => Err(WaitingRefusal::NoNotice),
        },
    )
}

/// What the name of a branch's report starts with in `daily_runs`; its id follows.
const REPORT: &str = "passed_on_report_";

/// How many Items of [`passed_on_holds`] each branch has that it was not told of, for the
/// branches with one, in the order of the names. What passed on a day before the last
/// message was in it.
pub(crate) fn passed_on_to_tell(connection: &Connection) -> rusqlite::Result<Vec<PassedOnReport>> {
    connection
        .prepare_cached(
            "SELECT a.id, a.name, a.email, count(*)
             FROM holds h
             LEFT JOIN transfers t ON h.found = 'T' AND t.item_id = h.item_id
                                  AND t.arrived_at IS NULL
             JOIN branches a ON a.id = coalesce(t.from_branch, h.pickup_id)
             WHERE h.passed_on IS NOT NULL AND h.found IN ('W', 'T')
               AND NOT EXISTS (SELECT 1 FROM daily_runs r
                                WHERE r.name = ?1 || a.id
                                  AND r.day >= substr(h.passed_on, 1, 10))
             GROUP BY a.id
             ORDER BY a.name COLLATE NAMES, a.id",
        )?
        .query_map([REPORT], |row| {
            Ok(PassedOnReport {
                branch: BranchId(row.get(0)?),
                library: row.get(1)?,
                email: row
                    .get::<_, Option<String>>(2)?
                    .filter(|email| !email.trim().is_empty()),
                items: row.get::<_, i64>(3)?.unsigned_abs(),
            })
        })?
        .collect()
}

/// Applies `circ.mark_passed_on_report`: the branch knows of what passed on up to `day`.
pub(crate) fn mark_told(
    connection: &Connection,
    branch: BranchId,
    day: Date,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    first_run_today(connection, &format!("{REPORT}{}", branch.0), day).map_err(StoreError::from)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::PassedOnReportMarked,
    ))
}
