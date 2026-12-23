// SPDX-License-Identifier: GPL-3.0-or-later
//! The loans the day's counts of a patron take, read for the patron record
//! (docs/specs/circulation/loan-counts.md).

use elzevir_domain::loan_counts::{CountedItem, CountedLoan};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::{Connection, Row, params};

use crate::holds::date;

/// The open loans of `patron` and those returned on `today` that still name them. The stored
/// moments start with the library's day (docs/specs/circulation/lgpd.md, item 13). A deleted
/// Item is read from `deleted_items`.
///
/// Koha: `C4::Members::Statistics`
const LOANS: &str = "
    WITH counted (item_id, issued_on, returned_on) AS (
        SELECT item_id, substr(issued_at, 1, 10), NULL FROM loans WHERE patron_id = ?1
        UNION ALL
        SELECT item_id, substr(issued_at, 1, 10), substr(returned_at, 1, 10)
          FROM returned_loans
         WHERE patron_id = ?1 AND substr(returned_at, 1, 10) = ?2
    )
    SELECT s.name, p.name, k.name, h.name, b.name, c.issued_on, c.returned_on
      FROM counted c
      LEFT JOIN items i ON i.id = c.item_id
      LEFT JOIN deleted_items d ON d.id = c.item_id
      LEFT JOIN sublocations s ON s.id = coalesce(i.sublocation_id, d.sublocation_id)
      LEFT JOIN circulation_policies p ON p.id = coalesce(i.policy_id, d.policy_id)
      LEFT JOIN collections k ON k.id = coalesce(i.collection_id, d.collection_id)
      LEFT JOIN branches h ON h.id = coalesce(i.home_branch, d.home_branch)
      LEFT JOIN branches b ON b.id = coalesce(i.holding_branch, d.holding_branch)";

/// The loans of `patron` that the counts of `today` take.
pub(crate) fn counted_loans(
    connection: &Connection,
    patron: PatronId,
    today: Date,
) -> rusqlite::Result<Vec<CountedLoan>> {
    connection
        .prepare_cached(LOANS)?
        .query_map(params![patron.0, today.to_string()], loan)?
        .collect()
}

fn loan(row: &Row<'_>) -> rusqlite::Result<CountedLoan> {
    let issued_on: String = row.get(5)?;
    let returned_on: Option<String> = row.get(6)?;
    Ok(CountedLoan {
        item: CountedItem {
            location: row.get(0)?,
            policy: row.get(1)?,
            collection: row.get(2)?,
            home_branch: row.get(3)?,
            holding_branch: row.get(4)?,
        },
        issued_on: date(&issued_on, 5)?,
        returned_on: returned_on.map(|day| date(&day, 6)).transpose()?,
    })
}
