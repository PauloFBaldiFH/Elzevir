// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's ended holds, read for the patron record
//! (docs/specs/circulation/holds.md, item 25).

use elzevir_app::holds::{EndedHold, HOLD_HISTORY_LIMIT, HoldEnding, HoldHistory};
use elzevir_domain::patron::PatronId;
use rusqlite::Connection;
use rusqlite::types::Type;

use crate::holds::date;

/// The patron's ended holds, the latest first, and how many there are.
pub(crate) fn hold_history(
    connection: &Connection,
    patron: PatronId,
) -> rusqlite::Result<HoldHistory> {
    let total: i64 = connection.query_row(
        "SELECT count(*) FROM ended_holds WHERE patron_id = ?1",
        [patron.0],
        |row| row.get(0),
    )?;
    let mut statement = connection.prepare_cached(
        // A deleted Instance or Item is read from where its deletion kept it
        // (item-batches.md, items 27 and 32).
        "SELECT coalesce(n.title, dn.title, ''), coalesce(i.barcode, di.barcode), b.name,
                h.placed_on, h.ended_at, h.outcome, h.cancellation_reason, h.volume
         FROM ended_holds h
         LEFT JOIN instances n ON n.id = h.instance_id
         LEFT JOIN deleted_instances dn ON dn.id = h.instance_id
         JOIN branches b ON b.id = h.pickup_id
         LEFT JOIN items i ON i.id = h.item_id
         LEFT JOIN deleted_items di ON di.id = h.item_id
         WHERE h.patron_id = ?1
         ORDER BY h.ended_at DESC, h.id DESC
         LIMIT ?2",
    )?;
    let limit = i64::try_from(HOLD_HISTORY_LIMIT).unwrap_or(i64::MAX);
    let holds = statement
        .query_map(rusqlite::params![patron.0, limit], |row| {
            let placed_on: String = row.get(3)?;
            let ended_at: String = row.get(4)?;
            let outcome: String = row.get(5)?;
            Ok(EndedHold {
                title: row.get(0)?,
                barcode: row.get(1)?,
                pickup: row.get(2)?,
                placed_on: date(&placed_on, 3)?,
                ended_at: elzevir_domain::moment::stored(&ended_at).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(4, Type::Text, error.into())
                })?,
                // The table's check allows only these two.
                ending: if outcome == "FILLED" {
                    HoldEnding::Filled
                } else {
                    HoldEnding::Cancelled
                },
                reason: row.get(6)?,
                volume: row.get(7)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(HoldHistory {
        holds,
        total: usize::try_from(total).unwrap_or(0),
    })
}
