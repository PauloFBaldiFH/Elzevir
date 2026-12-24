// SPDX-License-Identifier: GPL-3.0-or-later
//! The report of what came without a purchase (docs/specs/operations/reports.md, items 9e
//! to 9g).

use elzevir_app::gifts::{CopyCounts, GiftEntryId};
use elzevir_app::reports::{GiftLine, Period};
use rusqlite::{Connection, params};

/// The entries received in `period`, the first received first, each with its copies.
pub(super) fn lines(db: &Connection, period: Period) -> rusqlite::Result<Vec<GiftLine>> {
    db.prepare_cached(
        "SELECT e.id, e.kind, e.received_on, b.name,
                coalesce(sum(t.copies) FILTER (WHERE t.decision = 'waiting'), 0),
                coalesce(sum(t.copies) FILTER (WHERE t.decision = 'accepted'), 0),
                coalesce(sum(t.copies) FILTER (WHERE t.decision = 'refused'), 0)
         FROM gift_entries e
         JOIN branches b ON b.id = e.branch_id
         LEFT JOIN gift_titles t ON t.entry_id = e.id
         WHERE e.received_on BETWEEN ?1 AND ?2
         GROUP BY e.id ORDER BY e.received_on, e.id",
    )?
    .query_map(
        params![period.from.to_string(), period.to.to_string()],
        |row| {
            Ok(GiftLine {
                entry: GiftEntryId(row.get(0)?),
                kind: crate::gifts::kind(row, 1)?,
                received_on: crate::baskets::day(row, 2)?,
                branch: row.get(3)?,
                copies: CopyCounts {
                    waiting: row.get(4)?,
                    accepted: row.get(5)?,
                    refused: row.get(6)?,
                },
            })
        },
    )?
    .collect()
}
