// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's own reading history, as the OPAC account shows it
//! (docs/specs/opac/patron-account.md, items 54 to 58): the returned loans that still
//! name the patron, only while the patron keeps a reading history.

use elzevir_app::patron_account::{
    HISTORY_PAGE, HistoryAsk, HistoryOrder, ReadLoan, ReadingHistoryPage, last_history_page,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

/// The loans counted and listed: the patron's, returned inside the retention period. The
/// stored moments start with the library's day, so their first ten characters compare as
/// dates (docs/specs/circulation/lgpd.md, item 13).
const KEPT: &str = "t.patron_id = ?1 AND (?2 IS NULL OR substr(t.returned_at, 1, 10) >= ?2)";

/// The main author of the Instance's Work.
const AUTHOR: &str = "(SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
      WHERE c.work_id = n.work_id ORDER BY c.position LIMIT 1)";

/// The `ORDER BY` of each order: fixed text, never built from the request. Titles follow
/// the Work's listing key, which folds capitals and accents as the staff listing does; a
/// title whose record is gone has none and comes last.
const fn order_by(order: HistoryOrder) -> &'static str {
    match order {
        HistoryOrder::Returned => "t.returned_at DESC, t.id DESC",
        HistoryOrder::Title => {
            "w.sort_key IS NULL, w.sort_key, read_title COLLATE NOCASE, t.returned_at DESC,
             t.id DESC"
        }
        HistoryOrder::Author => {
            "read_author IS NULL, read_author COLLATE NOCASE, w.sort_key, t.returned_at DESC,
             t.id DESC"
        }
    }
}

/// The page `ask` names of the history of `patron`, or `None` when the patron is gone,
/// anonymized or does not keep a reading history now (spec, item 54).
pub(crate) fn page(
    c: &Connection,
    patron: PatronId,
    ask: HistoryAsk,
) -> rusqlite::Result<Option<ReadingHistoryPage>> {
    let consents = c
        .query_row(
            "SELECT 1 FROM patrons
             WHERE id = ?1 AND anonymized_at IS NULL AND reading_history = 1",
            params![patron.0],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    if !consents {
        return Ok(None);
    }
    let kept_from = ask.kept_from.map(|day| day.to_string());
    let total: i64 = c.query_row(
        &format!("SELECT count(*) FROM returned_loans t WHERE {KEPT}"),
        params![patron.0, kept_from],
        |row| row.get(0),
    )?;
    let total = usize::try_from(total).unwrap_or(0);
    let page = ask.page.clamp(1, last_history_page(total));
    // A deleted Item is read from `deleted_items`, and its Instance may still exist
    // (item-batches.md, item 27).
    let sql = format!(
        "SELECT coalesce(n.title, di.title) AS read_title, {AUTHOR} AS read_author,
                CASE WHEN n.opac_hidden = 0 THEN n.id END,
                substr(t.issued_at, 1, 10), substr(t.returned_at, 1, 10)
         FROM returned_loans t
         LEFT JOIN items i ON i.id = t.item_id
         LEFT JOIN deleted_items di ON di.id = t.item_id
         LEFT JOIN instances n ON n.id = coalesce(i.instance_id, di.instance_id)
         LEFT JOIN works w ON w.id = n.work_id
         WHERE {KEPT} ORDER BY {} LIMIT ?3 OFFSET ?4",
        order_by(ask.order)
    );
    let limit = i64::try_from(HISTORY_PAGE).unwrap_or(i64::MAX);
    let offset = i64::try_from((page - 1).saturating_mul(HISTORY_PAGE)).unwrap_or(i64::MAX);
    let mut statement = c.prepare_cached(&sql)?;
    let loans = statement
        .query_map(params![patron.0, kept_from, limit, offset], loan_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(ReadingHistoryPage { total, page, loans }))
}

fn loan_of(row: &Row<'_>) -> rusqlite::Result<ReadLoan> {
    Ok(ReadLoan {
        title: row.get(0)?,
        author: row.get(1)?,
        record: row.get::<_, Option<i64>>(2)?.map(InstanceId),
        issued: day_at(row, 3)?,
        returned: day_at(row, 4)?,
    })
}

/// The day column `index` holds.
fn day_at(row: &Row<'_>, index: usize) -> rusqlite::Result<Date> {
    let text: String = row.get(index)?;
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(index, Type::Text, Box::new(error))
    })
}
