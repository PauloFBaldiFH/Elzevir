// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label batches written by the switch (docs/specs/catalog/labels.md, items 67 and
//! 68). Koha's `creator_batches.batch_id` stays in `koha_keys`, kind 21, never in the rows.
//!
//! The plan already grouped and ordered each batch; here its Items are found among what the
//! switch brought, and its number is chosen. Every batch comes in one transaction: first
//! those whose Koha number no batch has, keeping it, then the rest after the highest number,
//! so that one taken number moves one batch, not every batch after it.

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaBatchOutcome, KohaBatchWritten, KohaLabelBatch};
use elzevir_app::label_batches::{LabelBatchId, MAX_ENTRIES};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError, WriteTx};

/// `koha_keys.kind` of a label batch.
const BATCH_KEY: i64 = 21;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// A batch's Items found, and what was left out.
struct Found {
    items: Vec<i64>,
    left_out: usize,
    cut: usize,
}

/// Writes Koha's label batches, in Koha's order.
pub(crate) fn apply(tx: &WriteTx<'_>, batches: &[KohaLabelBatch]) -> Written<WriteOutput> {
    let connection = tx.connection();
    let mut written = Vec::with_capacity(batches.len());
    let mut waiting = Vec::new();
    for batch in batches {
        let found = items(connection, batch).map_err(storage)?;
        let mut result = KohaBatchWritten {
            koha_id: batch.koha_id,
            outcome: KohaBatchOutcome::Empty,
            entries: found.items.len(),
            left_out: found.left_out,
            cut: found.cut,
        };
        if !found.items.is_empty() {
            match earlier(connection, batch.koha_id).map_err(storage)? {
                Some(number) => {
                    result.outcome = again(connection, number, batch, &found.items)?;
                }
                None if is_free(connection, batch.koha_id).map_err(storage)? => {
                    let wanted = i64::try_from(batch.koha_id).ok();
                    let number = insert(tx, wanted, batch, &found.items)?;
                    result.outcome = KohaBatchOutcome::Added(number);
                }
                None => waiting.push((written.len(), found.items)),
            }
        }
        written.push(result);
    }
    for (index, items) in waiting {
        let (Some(result), Some(batch)) = (written.get_mut(index), batches.get(index)) else {
            continue;
        };
        result.outcome = KohaBatchOutcome::Added(insert(tx, None, batch, &items)?);
    }
    Ok(WriteOutput::KohaLabelBatchesMigrated(written))
}

/// The Items the switch brought for the batch's entries, in order, up to [`MAX_ENTRIES`].
fn items(connection: &Connection, batch: &KohaLabelBatch) -> rusqlite::Result<Found> {
    let mut statement = connection.prepare_cached(
        "SELECT DISTINCT item_id FROM item_origins
         WHERE system = 'koha.itemnumber' AND external_id = ?1",
    )?;
    let mut found = Found {
        items: Vec::new(),
        left_out: batch.numberless,
        cut: 0,
    };
    for itemnumber in &batch.items {
        let ids = statement
            .query_map([itemnumber.to_string()], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        match ids.as_slice() {
            [item] if found.items.len() < MAX_ENTRIES => found.items.push(*item),
            [_] => found.cut += 1,
            _ => found.left_out += 1,
        }
    }
    Ok(found)
}

/// The batch an earlier switch brought for this Koha number, if it is still here.
fn earlier(connection: &Connection, koha_id: u64) -> rusqlite::Result<Option<LabelBatchId>> {
    connection
        .query_row(
            "SELECT b.id FROM koha_keys k JOIN label_batches b ON b.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![BATCH_KEY, koha_id.to_string()],
            |row| row.get(0).map(LabelBatchId),
        )
        .optional()
}

/// Whether no batch has this number.
fn is_free(connection: &Connection, number: u64) -> rusqlite::Result<bool> {
    let Ok(number) = i64::try_from(number) else {
        return Ok(false);
    };
    let taken = connection
        .query_row(
            "SELECT 1 FROM label_batches WHERE id = ?1",
            [number],
            |_| Ok(()),
        )
        .optional()?;
    Ok(taken.is_none())
}

/// Writes a new batch, with `number` or else the next after the highest ever used.
fn insert(
    tx: &WriteTx<'_>,
    number: Option<i64>,
    batch: &KohaLabelBatch,
    items: &[i64],
) -> Written<LabelBatchId> {
    let connection = tx.connection();
    let created = batch.created_at.or(batch.changed_at);
    let changed = batch.changed_at.or(created);
    connection
        .execute(
            "INSERT INTO label_batches
                 (id, description, created_at, created_by, changed_at, changed_by)
             VALUES (?1, ?2,
                     coalesce(strftime('%Y-%m-%dT%H:%M:%SZ', ?3, 'unixepoch'),
                              strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
                     ?4,
                     coalesce(strftime('%Y-%m-%dT%H:%M:%SZ', ?5, 'unixepoch'),
                              strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
                     ?4)",
            params![number, batch.description, created, tx.actor(), changed],
        )
        .map_err(storage)?;
    let id = LabelBatchId(connection.last_insert_rowid());
    entries(connection, id, items).map_err(storage)?;
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![BATCH_KEY, batch.koha_id.to_string(), id.0],
        )
        .map_err(storage)?;
    Ok(id)
}

/// A batch an earlier switch brought: left as it is when Koha's description and entries
/// are still its own, else updated in place (item 30).
fn again(
    connection: &Connection,
    number: LabelBatchId,
    batch: &KohaLabelBatch,
    items: &[i64],
) -> Written<KohaBatchOutcome> {
    let description: Option<String> = connection
        .query_row(
            "SELECT description FROM label_batches WHERE id = ?1",
            [number.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let mut statement = connection
        .prepare_cached(
            "SELECT item_id FROM label_batch_entries WHERE batch_id = ?1 ORDER BY position, id",
        )
        .map_err(storage)?;
    let held = statement
        .query_map([number.0], |row| row.get::<_, i64>(0))
        .and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)
        .map_err(storage)?;
    if description == batch.description && held == items {
        return Ok(KohaBatchOutcome::Unchanged(number));
    }
    connection
        .execute(
            "UPDATE label_batches SET description = ?2,
                 changed_at = coalesce(strftime('%Y-%m-%dT%H:%M:%SZ', ?3, 'unixepoch'),
                                       strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
             WHERE id = ?1",
            params![number.0, batch.description, batch.changed_at],
        )
        .map_err(storage)?;
    connection
        .execute(
            "DELETE FROM label_batch_entries WHERE batch_id = ?1",
            [number.0],
        )
        .map_err(storage)?;
    entries(connection, number, items).map_err(storage)?;
    Ok(KohaBatchOutcome::Updated(number))
}

/// The batch's entries, at positions from 1.
fn entries(connection: &Connection, batch: LabelBatchId, items: &[i64]) -> rusqlite::Result<()> {
    let mut statement = connection.prepare_cached(
        "INSERT INTO label_batch_entries (batch_id, position, item_id) VALUES (?1, ?2, ?3)",
    )?;
    for (position, item) in (1_i64..).zip(items) {
        statement.execute(params![batch.0, position, item])?;
    }
    Ok(())
}
