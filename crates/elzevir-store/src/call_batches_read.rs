// SPDX-License-Identifier: GPL-3.0-or-later
//! The batches of call numbers, as the pages read them
//! (docs/specs/catalog/call-number.md, section 45).

use std::collections::HashMap;

use elzevir_app::call_batches::{
    CallBatchItem, CallBatchPage, CallBatchRow, CallBatches, CallObstacle, ItemFate, PAGE, Versions,
};
use elzevir_app::catalog::CatalogReadError;
use elzevir_app::spine_labels::{LabelQuery, SpineLabelPage};
use elzevir_domain::catalog::{BatchId, ItemId};
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};

use crate::ElzevirStore;

/// The batches; the reader adds which and in which order.
const BATCHES: &str = "SELECT b.id, a.login, b.started_at, b.finished_at IS NOT NULL, b.asked,
            b.changed, b.undone_at, u.login, c.rules
     FROM operation_batches b JOIN call_batches c ON c.batch_id = b.id
     LEFT JOIN staff_accounts a ON a.id = b.author_id
     LEFT JOIN staff_accounts u ON u.id = b.undone_by";

/// The Items of a batch and what became of each, by the rule the undoing follows: 0 it would
/// get its number back, 1 its number is kept since, 2 it has another number, 3 it was deleted,
/// 4 given back, 5 left at the undoing, 6 left by the batch.
const FATES: &str = "SELECT r.item_id AS item, r.before, r.after, r.obstacle,
            i.call_number AS now, i.barcode, n.title,
            CASE r.state WHEN 1 THEN 4 WHEN 2 THEN 5 WHEN 3 THEN 6 ELSE
                CASE WHEN i.id IS NULL THEN 3
                     WHEN i.call_number IS NOT r.after THEN 2
                     WHEN k.number IS i.call_number THEN 1
                     ELSE 0 END
            END AS fate
     FROM call_batch_rows r
     LEFT JOIN items i ON i.id = r.item_id
     LEFT JOIN instances n ON n.id = i.instance_id
     LEFT JOIN kept_call_numbers k ON k.item_id = r.item_id
     WHERE r.batch_id = ?1";

fn unreadable(column: usize, kind: Type, why: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, kind, why.into().into())
}

fn moment(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Timestamp>> {
    row.get::<_, Option<i64>>(column)?
        .map(Timestamp::from_second)
        .transpose()
        .map_err(|error| unreadable(column, Type::Integer, error.to_string()))
}

fn count(row: &Row<'_>, column: usize) -> rusqlite::Result<usize> {
    Ok(usize::try_from(row.get::<_, i64>(column)?).unwrap_or(0))
}

fn batch_row(row: &Row<'_>) -> rusqlite::Result<CallBatchRow> {
    let undone = match moment(row, 6)? {
        Some(at) => Some((at, row.get(7)?)),
        None => None,
    };
    Ok(CallBatchRow {
        id: BatchId(row.get(0)?),
        author: row.get(1)?,
        started_at: moment(row, 2)?
            .ok_or_else(|| unreadable(2, Type::Null, "a batch without its beginning"))?,
        finished: row.get(3)?,
        asked: count(row, 4)?,
        changed: count(row, 5)?,
        undone,
        rules: row.get(8)?,
    })
}

fn item_row(row: &Row<'_>) -> rusqlite::Result<CallBatchItem> {
    let title: Option<String> = row.get(6)?;
    let fate = match row.get::<_, i64>(7)? {
        0 => ItemFate::Changed,
        1 => ItemFate::KeptSince,
        2 => ItemFate::ChangedSince(row.get(4)?),
        3 => ItemFate::DeletedSince,
        4 => ItemFate::GivenBack,
        5 => ItemFate::LeftAtUndoing,
        _ => {
            let name: String = row.get(3)?;
            ItemFate::Left(
                CallObstacle::from_name(&name).ok_or_else(|| unreadable(3, Type::Text, name))?,
            )
        }
    };
    Ok(CallBatchItem {
        item: ItemId(row.get(0)?),
        before: row.get(1)?,
        after: row.get(2)?,
        book: match title {
            Some(title) => Some((row.get(5)?, title)),
            None => None,
        },
        fate,
    })
}

/// How many rows a page has, and how many come before it.
fn page_limits(page: usize) -> [i64; 2] {
    let skipped = page.saturating_sub(1).saturating_mul(PAGE);
    [PAGE, skipped].map(|number| i64::try_from(number).unwrap_or(i64::MAX))
}

fn one_batch(
    connection: &Connection,
    id: BatchId,
    page: usize,
) -> rusqlite::Result<Option<CallBatchPage>> {
    let Some(batch) = connection
        .query_row(&format!("{BATCHES} WHERE b.id = ?1"), [id.0], batch_row)
        .optional()?
    else {
        return Ok(None);
    };
    let [total, left, to_undo, stay] = connection.query_row(
        &format!(
            "SELECT count(*), coalesce(sum(fate = 6), 0), coalesce(sum(fate = 0), 0),
                    coalesce(sum(fate IN (1, 2, 3, 5)), 0) FROM ({FATES})"
        ),
        [id.0],
        |row| {
            Ok([
                count(row, 0)?,
                count(row, 1)?,
                count(row, 2)?,
                count(row, 3)?,
            ])
        },
    )?;
    let [limit, offset] = page_limits(page);
    let items = connection
        .prepare_cached(&format!(
            "SELECT item, before, after, obstacle, now, barcode, title, fate FROM ({FATES})
             ORDER BY fate <> 6, title IS NULL, title COLLATE NAMES, item LIMIT ?2 OFFSET ?3"
        ))?
        .query_map([id.0, limit, offset], item_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(CallBatchPage {
        batch,
        items,
        total,
        left,
        to_undo,
        stay,
    }))
}

fn failed(error: &rusqlite::Error) -> CatalogReadError {
    CatalogReadError(error.to_string())
}

impl CallBatches for ElzevirStore {
    fn versions(&self, items: &[ItemId]) -> Result<HashMap<ItemId, Versions>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut query = c.prepare_cached(
                    "SELECT i.row_version, n.row_version
                     FROM items i JOIN instances n ON n.id = i.instance_id WHERE i.id = ?1",
                )?;
                let mut found = HashMap::with_capacity(items.len());
                for item in items {
                    let versions = query
                        .query_row([item.0], |row| {
                            Ok(Versions {
                                item: row.get(0)?,
                                record: row.get(1)?,
                            })
                        })
                        .optional()?;
                    found.extend(versions.map(|versions| (*item, versions)));
                }
                Ok(found)
            })
            .map_err(|error| failed(&error))
    }

    fn call_batches(&self, page: usize) -> Result<(Vec<CallBatchRow>, usize), CatalogReadError> {
        self.readers()
            .read(|c| {
                let rows = c
                    .prepare_cached(&format!("{BATCHES} ORDER BY b.id DESC LIMIT ?1 OFFSET ?2"))?
                    .query_map(page_limits(page), batch_row)?
                    .collect::<rusqlite::Result<_>>()?;
                let total =
                    c.query_row("SELECT count(*) FROM call_batches", [], |row| count(row, 0))?;
                Ok((rows, total))
            })
            .map_err(|error| failed(&error))
    }

    fn call_batch(
        &self,
        batch: BatchId,
        page: usize,
    ) -> Result<Option<CallBatchPage>, CatalogReadError> {
        self.readers()
            .read(|c| one_batch(c, batch, page))
            .map_err(|error| failed(&error))
    }

    fn spine_labels(&self, asked: &LabelQuery) -> Result<SpineLabelPage, CatalogReadError> {
        self.readers().read(|c| crate::spine_labels::page(c, asked))
    }
}
