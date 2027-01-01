// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's own reading history, as the OPAC account shows it
//! (docs/specs/opac/patron-account.md, items 54 to 58): the returned loans that still
//! name the patron, only while the patron keeps a reading history.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_account::{HistoryAsk, HistoryOrder, ReadLoan, ReadingHistoryPage};
use elzevir_app::patrons::{HistoryPart, PatronOutput, PatronRefusal};
use elzevir_domain::catalog::{InstanceId, Money};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{CommandFailed, StoreError};

/// The loans counted and listed: the patron's, returned inside the retention period. The
/// stored moments start with the library's day, so their first ten characters compare as
/// dates (docs/specs/circulation/lgpd.md, item 13).
const KEPT: &str = "t.patron_id = ?1 AND (?2 IS NULL OR substr(t.returned_at, 1, 10) >= ?2)";

/// The main author of the Instance's Work.
pub(crate) const AUTHOR: &str =
    "(SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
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

/// Whether `patron` exists, is not anonymized and keeps a reading history now.
pub(crate) fn consents(c: &Connection, patron: PatronId) -> rusqlite::Result<bool> {
    Ok(c.query_row(
        "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL AND reading_history = 1",
        params![patron.0],
        |_| Ok(()),
    )
    .optional()?
    .is_some())
}

/// Every returned loan kept for `patron` since `kept_from`, in `order`, or `None` when
/// the patron is gone, anonymized or does not keep a reading history now (spec, items 54
/// and 72). A patron's history is read whole: it is one person's loans, and the search of
/// item 71 folds accents, which SQLite's `LIKE` does not.
pub(crate) fn all(
    c: &Connection,
    patron: PatronId,
    order: HistoryOrder,
    kept_from: Option<Date>,
) -> rusqlite::Result<Option<Vec<ReadLoan>>> {
    if !consents(c, patron)? {
        return Ok(None);
    }
    let kept_from = kept_from.map(|day| day.to_string());
    // A deleted Item is read from `deleted_items`, and its Instance may still exist
    // (item-batches.md, item 27).
    let sql = format!(
        "SELECT coalesce(n.title, di.title) AS read_title, {AUTHOR} AS read_author,
                CASE WHEN NOT EXISTS (SELECT 1 FROM opac_hidden_instances h
                                      WHERE h.id = n.id) THEN n.id END,
                substr(t.issued_at, 1, 10), substr(t.returned_at, 1, 10)
         FROM returned_loans t
         LEFT JOIN items i ON i.id = t.item_id
         LEFT JOIN deleted_items di ON di.id = t.item_id
         LEFT JOIN instances n ON n.id = coalesce(i.instance_id, di.instance_id)
         LEFT JOIN works w ON w.id = n.work_id
         WHERE {KEPT} ORDER BY {}",
        order_by(order)
    );
    let mut statement = c.prepare_cached(&sql)?;
    let loans = statement
        .query_map(params![patron.0, kept_from], loan_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(loans))
}

/// What the Items `patron` has on loan and those of the returned loans that name them would
/// have cost, each Item once (spec, item 72a). The returned loans of who keeps no history now
/// do not count, as the history does not show them.
///
/// Koha: `Koha::Patron::get_savings`.
pub(crate) fn savings(
    c: &Connection,
    patron: PatronId,
    kept_from: Option<Date>,
) -> rusqlite::Result<Money> {
    let kept_from = kept_from.map(|day| day.to_string());
    let sql = format!(
        "SELECT coalesce(sum(i.replacement_price_cents), 0) FROM items i
          WHERE i.id IN (SELECT item_id FROM loans WHERE patron_id = ?1)
             OR (?3 AND i.id IN (SELECT t.item_id FROM returned_loans t WHERE {KEPT}))"
    );
    let keeps = consents(c, patron)?;
    c.query_row(&sql, params![patron.0, kept_from, keeps], |row| {
        row.get(0).map(Money)
    })
}

/// The page `ask` names of the history of `patron` (spec, items 54, 55 and 71).
pub(crate) fn page(
    c: &Connection,
    patron: PatronId,
    ask: &HistoryAsk,
) -> rusqlite::Result<Option<ReadingHistoryPage>> {
    Ok(all(c, patron, ask.order, ask.kept_from)?.map(|loans| ReadingHistoryPage::of(loans, ask)))
}

/// Takes `patron` off the returned loans, the ended holds or both that still carry them
/// (spec, item 74). A patron who is gone or anonymized is refused.
pub(crate) fn forget(
    c: &Connection,
    patron: PatronId,
    part: HistoryPart,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let known = c
        .query_row(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            params![patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?
        .is_some();
    if !known {
        return Err(crate::patrons::refused(PatronRefusal::UnknownPatron));
    }
    let unlink = |sql: &str, wanted: bool| -> Result<usize, StoreError> {
        if wanted {
            Ok(c.execute(sql, params![patron.0])?)
        } else {
            Ok(0)
        }
    };
    // The staff's log says the same loans and holds (lgpd.md, items 35 to 37).
    crate::patron_loan_log::forget(c, patron, (part, crate::patron_loan_log::Reach::Asked))?;
    // And so do the notices that went out about them (lgpd.md, item 39a).
    crate::notice_retention::forget(c, patron, part).map_err(StoreError::from)?;
    Ok(PatronOutput::HistoryForgotten {
        loans: unlink(
            "UPDATE returned_loans SET patron_id = NULL WHERE patron_id = ?1",
            part.loans(),
        )?,
        holds: unlink(
            "UPDATE ended_holds SET patron_id = NULL WHERE patron_id = ?1",
            part.holds(),
        )? + unlink(
            "UPDATE ended_bookings SET patron_id = NULL WHERE patron_id = ?1",
            part.holds(),
        )?,
    })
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
