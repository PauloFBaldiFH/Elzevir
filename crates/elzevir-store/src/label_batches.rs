// SPDX-License-Identifier: GPL-3.0-or-later
//! Label batches on SQLite (docs/specs/catalog/labels.md, items 54 to 57).
//!
//! [`LabelBatchCommand::checked`] applies the rules that need no database; the batch, its
//! size with what it already holds and the Items that still exist are checked here, in the
//! command's transaction. Positions only order a batch's entries: a removed entry leaves a
//! gap, and a move numbers the batch again from 1.

use std::collections::BTreeSet;

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::label_batches::{
    BatchChanged, Direction, EntryId, LabelBatchCommand, LabelBatchId, LabelBatchOutput,
    LabelBatchRefusal, duplicates, moved, within_limit,
};
use elzevir_domain::catalog::ItemId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: LabelBatchRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::LabelBatches(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The database's time, in UTC, as the audit log keeps it.
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%SZ', 'now')";

/// Applies a label batch command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &LabelBatchCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let command = command.checked().map_err(refused)?;
    let connection = tx.connection();
    let changed = match &command {
        LabelBatchCommand::Create { description, items } => {
            connection
                .execute(
                    &format!(
                        "INSERT INTO label_batches
                             (description, created_at, created_by, changed_at, changed_by)
                         VALUES (?1, {NOW}, ?2, {NOW}, ?2)"
                    ),
                    params![description, tx.actor()],
                )
                .map_err(storage)?;
            let batch = LabelBatchId(connection.last_insert_rowid());
            append(connection, batch, items)?
        }
        LabelBatchCommand::Add { batch, items } => {
            let has = entries(connection, *batch)?.len();
            let items = within_limit(has, items).map_err(refused)?;
            append(connection, *batch, &items)?
        }
        LabelBatchCommand::Remove {
            batch,
            entries: chosen,
        } => {
            entries(connection, *batch)?;
            remove(connection, *batch, chosen)?
        }
        LabelBatchCommand::RemoveDuplicates { batch } => {
            let current = entries(connection, *batch)?;
            remove(connection, *batch, &duplicates(&current))?
        }
        LabelBatchCommand::Move {
            batch,
            entries: chosen,
            direction,
        } => move_entries(connection, *batch, chosen, *direction)?,
        LabelBatchCommand::Describe { batch, description } => {
            entries(connection, *batch)?;
            connection
                .execute(
                    "UPDATE label_batches SET description = ?2 WHERE id = ?1",
                    params![batch.0, description],
                )
                .map_err(storage)?;
            unchanged(*batch)
        }
        LabelBatchCommand::Delete { batch } => {
            entries(connection, *batch)?;
            connection
                .execute("DELETE FROM label_batches WHERE id = ?1", [batch.0])
                .map_err(storage)?;
            return Ok(WriteOutput::LabelBatches(LabelBatchOutput::Deleted(*batch)));
        }
    };
    connection
        .execute(
            &format!("UPDATE label_batches SET changed_at = {NOW}, changed_by = ?2 WHERE id = ?1"),
            params![changed.batch.0, tx.actor()],
        )
        .map_err(storage)?;
    Ok(WriteOutput::LabelBatches(LabelBatchOutput::Changed(
        changed,
    )))
}

const fn unchanged(batch: LabelBatchId) -> BatchChanged {
    BatchChanged {
        batch,
        added: 0,
        removed: 0,
        gone: 0,
    }
}

/// The batch's entries in order with their Items; refuses an unknown batch.
fn entries(connection: &Connection, batch: LabelBatchId) -> Checked<Vec<(EntryId, ItemId)>> {
    let known = connection
        .query_row(
            "SELECT 1 FROM label_batches WHERE id = ?1",
            [batch.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(storage)?;
    if known.is_none() {
        return Err(refused(LabelBatchRefusal::UnknownBatch(batch)));
    }
    let mut statement = connection
        .prepare_cached(
            "SELECT id, item_id FROM label_batch_entries WHERE batch_id = ?1
             ORDER BY position, id",
        )
        .map_err(storage)?;
    statement
        .query_map([batch.0], |row| {
            Ok((EntryId(row.get(0)?), ItemId(row.get(1)?)))
        })
        .map_err(storage)?
        .collect::<Result<_, _>>()
        .map_err(storage)
}

/// Appends the Items that still exist after the batch's last entry; counts the rest gone.
fn append(connection: &Connection, batch: LabelBatchId, items: &[ItemId]) -> Checked<BatchChanged> {
    let last: i64 = connection
        .query_row(
            "SELECT coalesce(max(position), 0) FROM label_batch_entries WHERE batch_id = ?1",
            [batch.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    let mut insert = connection
        .prepare_cached(
            "INSERT INTO label_batch_entries (batch_id, position, item_id)
             SELECT ?1, ?2, id FROM items WHERE id = ?3",
        )
        .map_err(storage)?;
    let mut added = 0;
    for item in items {
        let position = last.saturating_add(i64::try_from(added).unwrap_or(i64::MAX)) + 1;
        added += insert
            .execute(params![batch.0, position, item.0])
            .map_err(storage)?;
    }
    Ok(BatchChanged {
        batch,
        added,
        removed: 0,
        gone: items.len() - added,
    })
}

/// Removes the chosen entries of the batch; counts those already gone.
fn remove(
    connection: &Connection,
    batch: LabelBatchId,
    chosen: &[EntryId],
) -> Checked<BatchChanged> {
    let mut delete = connection
        .prepare_cached("DELETE FROM label_batch_entries WHERE id = ?1 AND batch_id = ?2")
        .map_err(storage)?;
    let distinct: BTreeSet<EntryId> = chosen.iter().copied().collect();
    let mut removed = 0;
    for entry in &distinct {
        removed += delete.execute(params![entry.0, batch.0]).map_err(storage)?;
    }
    Ok(BatchChanged {
        batch,
        added: 0,
        removed,
        gone: distinct.len() - removed,
    })
}

/// Moves the chosen entries one place and numbers the batch again from 1.
fn move_entries(
    connection: &Connection,
    batch: LabelBatchId,
    chosen: &[EntryId],
    direction: Direction,
) -> Checked<BatchChanged> {
    let current = entries(connection, batch)?;
    let order: Vec<EntryId> = current.iter().map(|(entry, _)| *entry).collect();
    let chosen: BTreeSet<EntryId> = chosen.iter().copied().collect();
    let gone = chosen.iter().filter(|entry| !order.contains(entry)).count();
    let mut number = connection
        .prepare_cached("UPDATE label_batch_entries SET position = ?2 WHERE id = ?1")
        .map_err(storage)?;
    for (place, entry) in (1_i64..).zip(moved(&order, &chosen, direction)) {
        number.execute(params![entry.0, place]).map_err(storage)?;
    }
    Ok(BatchChanged {
        gone,
        ..unchanged(batch)
    })
}
