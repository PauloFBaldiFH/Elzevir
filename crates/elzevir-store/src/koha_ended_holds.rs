// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's ended holds and cancellation reasons, in the write of the history
//! (docs/specs/migration/koha-circulation.md, items 18 to 21).

use elzevir_app::holds::HoldChannel;
use elzevir_app::koha_migration::{KohaEndedHold, KohaHistoryMigrated, KohaHoldEnd};
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;
use crate::koha_circulation::{Found, branch, instance, item, patron};
use crate::koha_migration::{Keyed, key, set_key};

/// Item 20: each reason joins the library's list unless one has its name, ignoring case.
pub(crate) fn add_reasons(
    connection: &Connection,
    reasons: &[String],
    done: &mut KohaHistoryMigrated,
) -> Result<(), StoreError> {
    for name in reasons {
        // The name is unique ignoring case, so an existing one ignores the insert.
        let added = connection.execute(
            "INSERT OR IGNORE INTO hold_cancellation_reasons (name) VALUES (?1)",
            [name],
        )?;
        if added == 0 {
            done.reasons_existing += 1;
        } else {
            done.reasons += 1;
        }
    }
    Ok(())
}

/// Items 18 and 20: each ended hold once, by its `reserve_id`.
pub(crate) fn add_ended_holds(
    connection: &Connection,
    holds: &[KohaEndedHold],
    done: &mut KohaHistoryMigrated,
) -> Result<(), StoreError> {
    for hold in holds {
        let number = if hold.recall {
            crate::koha_recalls::number(hold.reserve_id)
        } else {
            hold.reserve_id.to_string()
        };
        if key(connection, Keyed::EndedHold, &number)?.is_some() {
            done.ended_already_migrated += 1;
            continue;
        }
        match add_ended(connection, hold)? {
            Ok((id, with_patron)) => {
                set_key(connection, Keyed::EndedHold, &number, id)?;
                done.ended_holds += 1;
                done.ended_with_patron += usize::from(with_patron);
            }
            Err(why) => done.ended_left.push((hold.reserve_id, why)),
        }
    }
    Ok(())
}

/// Items 18 and 19: the ended hold, with its patron only when the patron came and keeps a
/// reading history, and a cancelled one with its reason's name.
fn add_ended(
    connection: &Connection,
    hold: &KohaEndedHold,
) -> Result<Found<(i64, bool)>, StoreError> {
    let instance = match instance(connection, hold.biblionumber)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let pickup = match branch(connection, &hold.pickup)? {
        Ok(id) => id,
        Err(why) => return Ok(Err(why)),
    };
    let item = match &hold.item {
        Some(koha) => match item(connection, koha)? {
            Ok(id) => Some(id),
            Err(why) => return Ok(Err(why)),
        },
        None => None,
    };
    let reader = match hold.borrowernumber {
        Some(number) => match patron(connection, number)? {
            Ok(id) => connection
                .query_row(
                    "SELECT id FROM patrons WHERE id = ?1 AND reading_history = 1",
                    [id],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?,
            Err(_) => None,
        },
        None => None,
    };
    let (outcome, reason) = match &hold.end {
        KohaHoldEnd::Filled => ("FILLED", None),
        KohaHoldEnd::Cancelled { reason } => ("CANCELLED", reason.as_deref()),
    };
    connection.execute(
        "INSERT INTO ended_holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                  ended_at, outcome, cancellation_reason, channel)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            reader,
            instance,
            item,
            pickup,
            hold.placed_on.to_string(),
            hold.ended_at,
            outcome,
            reason,
            HoldChannel::Imported.code()
        ],
    )?;
    Ok(Ok((connection.last_insert_rowid(), reader.is_some())))
}
