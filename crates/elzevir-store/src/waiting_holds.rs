// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup read from SQLite (docs/specs/circulation/holds.md,
//! items 26 to 30). It reads the same holds the home counts and writes nothing.

use elzevir_app::waiting_holds::WaitingHold;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use rusqlite::Connection;

use crate::holds::date;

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
