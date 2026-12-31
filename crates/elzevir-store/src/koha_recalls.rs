// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's recalls, each a hold that asks for a loan to be returned sooner
//! (docs/specs/migration/koha-circulation.md, items 24 to 29).

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaHoldState, KohaRecall};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, params};

use crate::StoreError;
use crate::koha_circulation::add_hold;
use crate::recalls::first_due;
use crate::renewals::loan_of_item;

/// What tells the number of a recall from that of a hold: Koha counts them apart, and
/// `koha_keys` keeps both as holds.
const PREFIX: &str = "recall:";

/// The number of a recall as `koha_keys` keeps it.
pub(crate) fn number(recall_id: u64) -> String {
    format!("{PREFIX}{recall_id}")
}

/// The `recall_id` of a number of `koha_keys`, when it is of a recall.
pub(crate) fn recall_id(number: &str) -> Option<u64> {
    number.strip_prefix(PREFIX)?.parse().ok()
}

/// Items 25 to 27: each open recall is a hold, by the day it was asked, and asks for a loan.
pub(crate) fn add_recalls(
    connection: &Connection,
    recalls: &[KohaRecall],
    done: &mut KohaCirculationMigrated,
) -> Result<(), StoreError> {
    for recall in recalls {
        let recall_id = recall.hold.reserve_id;
        let hold = match add_hold(connection, &recall.hold, &number(recall_id))? {
            Ok(Some(hold)) => hold,
            Ok(None) => {
                done.recalls_existing += 1;
                continue;
            }
            Err(why) => {
                done.recalls_left.push((recall_id, why));
                continue;
            }
        };
        if !matches!(recall.hold.state, KohaHoldState::Queued(_)) {
            done.recalls_set_aside += 1;
            continue;
        }
        let place = by_its_day(connection, hold)?;
        done.recalls_queued.push((recall_id, place));
        if !ask(connection, hold, recall)? {
            done.recalls_without_loan.push(recall_id);
        }
    }
    Ok(())
}

/// Item 27: the hold goes before the first of the queue that was placed on a later day. The
/// order Koha had among the others stays.
fn by_its_day(connection: &Connection, hold: i64) -> rusqlite::Result<i64> {
    let instance: i64 = connection.query_row(
        "SELECT instance_id FROM holds WHERE id = ?1",
        [hold],
        |row| row.get(0),
    )?;
    let later: Option<i64> = connection.query_row(
        "SELECT min(other.priority) FROM holds other JOIN holds mine ON mine.id = ?1
          WHERE other.instance_id = mine.instance_id AND other.found IS NULL
            AND other.placed_on > mine.placed_on",
        [hold],
        |row| row.get(0),
    )?;
    if let Some(place) = later {
        connection.execute(
            "UPDATE holds SET priority = priority + 1
              WHERE instance_id = ?1 AND found IS NULL AND priority >= ?2",
            [instance, place],
        )?;
        connection.execute(
            "UPDATE holds SET priority = ?2 WHERE id = ?1",
            [hold, place],
        )?;
        crate::holds::fix_priority(connection, instance)?;
    }
    connection.query_row("SELECT priority FROM holds WHERE id = ?1", [hold], |row| {
        row.get(0)
    })
}

/// Item 26: the loan the recall is about. Koha keeps no loan with it, and looks for the one due
/// first each time. The due date it had before is not in Koha either: the one it has now stands.
///
/// Koha: `Koha::Recall::checkout`
fn ask(connection: &Connection, hold: i64, recall: &KohaRecall) -> Result<bool, StoreError> {
    let mut items = connection.prepare_cached(
        "SELECT i.id, h.patron_id FROM holds h JOIN items i ON i.instance_id = h.instance_id
          WHERE h.id = ?1 AND i.id = coalesce(h.item_id, i.id) ORDER BY i.id",
    )?;
    let items = items
        .query_map([hold], |row| Ok((row.get(0)?, PatronId(row.get(1)?))))?
        .collect::<rusqlite::Result<Vec<(i64, PatronId)>>>()?;
    let mut loans = Vec::new();
    for (item, patron) in items {
        loans.extend(
            loan_of_item(connection, item, recall.hold.placed_on)?
                .filter(|loan| loan.patron != patron && !loan.on_site),
        );
    }
    let Some(loan) = first_due(connection, loans)? else {
        return Ok(false);
    };
    connection.execute(
        "UPDATE holds SET recall_loan_id = ?2, recall_asked_at = ?3, recall_due_before = ?4
          WHERE id = ?1",
        params![hold, loan.id, recall.asked_at, loan.due.to_string()],
    )?;
    Ok(true)
}
