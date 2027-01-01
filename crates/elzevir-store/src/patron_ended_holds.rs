// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's own ended holds, as the OPAC account shows them
//! (docs/specs/opac/patron-account.md, items 75 to 77): the holds that ended still
//! carrying the patron's name, only while the patron keeps a reading history.

use elzevir_app::patron_account::{
    EndedHold, EndedHoldsPage, HISTORY_PAGE, HoldEnd, last_history_page,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, Row, params};

use crate::patron_reading_history::{AUTHOR, consents};

/// The holds counted and listed: the patron's, ended inside the retention period. The
/// stored moments start with the library's day (docs/specs/circulation/lgpd.md, item 13).
const KEPT: &str = "t.patron_id = ?1 AND (?2 IS NULL OR substr(t.ended_at, 1, 10) >= ?2)";

/// Page `page` of the ended holds of `patron`, the latest placed first, or `None` when the
/// patron is gone, anonymized or does not keep a reading history now (spec, item 72a).
///
/// Koha: `opac/opac-holdshistory.pl`, ordered by `reservedate`.
pub(crate) fn page(
    c: &Connection,
    patron: PatronId,
    page: usize,
    kept_from: Option<Date>,
) -> rusqlite::Result<Option<EndedHoldsPage>> {
    if !consents(c, patron)? {
        return Ok(None);
    }
    let kept_from = kept_from.map(|day| day.to_string());
    let total: i64 = c.query_row(
        &format!("SELECT count(*) FROM ended_holds t WHERE {KEPT}"),
        params![patron.0, kept_from],
        |row| row.get(0),
    )?;
    let total = usize::try_from(total).unwrap_or(0);
    let page = page.clamp(1, last_history_page(total));
    // A deleted record is read from `deleted_instances` (item-batches.md, item 32).
    let sql = format!(
        "SELECT coalesce(n.title, dn.title), {AUTHOR},
                CASE WHEN NOT EXISTS (SELECT 1 FROM opac_hidden_instances h
                                      WHERE h.id = n.id) THEN n.id END, b.name,
                substr(t.placed_on, 1, 10), substr(t.ended_at, 1, 10), t.outcome,
                t.cancellation_reason, t.volume
         FROM ended_holds t
         JOIN branches b ON b.id = t.pickup_id
         LEFT JOIN instances n ON n.id = t.instance_id
         LEFT JOIN deleted_instances dn ON dn.id = t.instance_id
         WHERE {KEPT} ORDER BY t.placed_on DESC, t.id DESC LIMIT ?3 OFFSET ?4"
    );
    let limit = i64::try_from(HISTORY_PAGE).unwrap_or(i64::MAX);
    let offset = i64::try_from((page - 1).saturating_mul(HISTORY_PAGE)).unwrap_or(i64::MAX);
    let mut statement = c.prepare_cached(&sql)?;
    let holds = statement
        .query_map(params![patron.0, kept_from, limit, offset], hold_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(EndedHoldsPage { total, page, holds }))
}

fn hold_of(row: &Row<'_>) -> rusqlite::Result<EndedHold> {
    let end = match row.get::<_, String>(6)?.as_str() {
        "FILLED" => HoldEnd::PickedUp,
        _ => HoldEnd::Cancelled(row.get(7)?),
    };
    Ok(EndedHold {
        title: row.get(0)?,
        author: row.get(1)?,
        record: row.get::<_, Option<i64>>(2)?.map(InstanceId),
        pickup: row.get(3)?,
        placed: day_at(row, 4)?,
        ended: day_at(row, 5)?,
        end,
        volume: row.get(8)?,
    })
}

/// The day column `index` holds.
fn day_at(row: &Row<'_>, index: usize) -> rusqlite::Result<Date> {
    let text: String = row.get(index)?;
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}
