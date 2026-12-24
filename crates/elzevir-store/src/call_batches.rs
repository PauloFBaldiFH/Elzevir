// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying reviewed call numbers to many Items, on SQLite
//! (docs/specs/catalog/call-number.md, section 43).

use std::collections::BTreeSet;

use elzevir_app::call_batches::{
    CallBatchCommand, CallBatchRefusal, CallObstacle, CallSlice, MAX_ITEMS, NewNumber, SLICE,
    check_slice,
};
use elzevir_app::call_number::ShelfProbe;
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::{record_changed, refused};
use crate::{CommandFailed, StoreError, WriteTx, spine_labels};

type Failed = CommandFailed<WriteRefusal>;

/// The states of a row.
const CHANGED: i64 = 0;
const GIVEN_BACK: i64 = 1;
const LEFT_AT_UNDOING: i64 = 2;
const LEFT: i64 = 3;

fn refuse(refusal: CallBatchRefusal) -> Failed {
    refused(CatalogRefusal::CallNumbers(refusal))
}

/// Runs one command of a batch inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &CallBatchCommand) -> Result<CatalogOutput, Failed> {
    let slice = match command {
        CallBatchCommand::Open { asked, rules, at } => empty(open(tx, *asked, rules, *at)?),
        CallBatchCommand::Apply {
            batch,
            rules,
            numbers,
            last,
            at,
        } => {
            check_slice(numbers).map_err(refuse)?;
            going_on(tx.connection(), *batch, rules)?;
            let mut slice = write_slice(tx, *batch, numbers, *at)?;
            slice.finished = *last;
            ended(tx.connection(), &slice, last.then_some(*at))?;
            slice
        }
        CallBatchCommand::Undo { batch, at } => {
            undoable(tx.connection(), *batch)?;
            undo_slice(tx, *batch, *at)?
        }
    };
    Ok(CatalogOutput::CallNumbers(slice))
}

const fn empty(batch: BatchId) -> CallSlice {
    CallSlice {
        batch,
        changed: Vec::new(),
        left: Vec::new(),
        right: 0,
        kept: 0,
        finished: false,
    }
}

fn open(tx: &WriteTx<'_>, asked: u32, rules: &str, at: Timestamp) -> Result<BatchId, Failed> {
    let count = usize::try_from(asked).unwrap_or(usize::MAX);
    if count == 0 || count > MAX_ITEMS {
        return Err(refuse(CallBatchRefusal::Size {
            asked: count,
            max: MAX_ITEMS,
        }));
    }
    Ok(register(tx, asked, rules, at)?)
}

fn register(
    tx: &WriteTx<'_>,
    asked: u32,
    rules: &str,
    at: Timestamp,
) -> Result<BatchId, StoreError> {
    let connection = tx.connection();
    connection.execute(
        "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
         VALUES ('items', '{\"call_numbers\":true}', ?1, ?2, ?3)",
        params![tx.actor(), at.as_second(), asked],
    )?;
    let batch = connection.last_insert_rowid();
    connection.execute(
        "INSERT INTO call_batches (batch_id, rules) VALUES (?1, ?2)",
        params![batch, rules],
    )?;
    Ok(BatchId(batch))
}

/// That the batch goes on, by the rules the person reviewed.
fn going_on(connection: &Connection, batch: BatchId, rules: &str) -> Result<(), Failed> {
    let found: Option<(bool, bool)> = connection
        .query_row_cached(
            "SELECT b.finished_at IS NULL AND b.undone_at IS NULL AND NOT EXISTS (
                 SELECT 1 FROM call_batch_rows WHERE batch_id = ?1 AND state IN (1, 2)),
                    c.rules = ?2
             FROM operation_batches b JOIN call_batches c ON c.batch_id = b.id
             WHERE b.id = ?1",
            params![batch.0, rules],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refuse(CallBatchRefusal::Unknown(batch))),
        Some((false, _)) => Err(refuse(CallBatchRefusal::Ended(batch))),
        Some((true, false)) => Err(refuse(CallBatchRefusal::Rules(batch))),
        Some((true, true)) => Ok(()),
    }
}

/// An Item as the writer finds it.
struct Current {
    instance: InstanceId,
    number: Option<String>,
    branch: i64,
    collection: Option<i64>,
    item_version: i64,
    record_version: i64,
    kept: bool,
}

fn current(connection: &Connection, item: ItemId) -> Result<Option<Current>, StoreError> {
    Ok(connection
        .query_row_cached(
            "SELECT i.instance_id, i.call_number, i.home_branch, i.collection_id,
                    i.row_version, n.row_version, coalesce(k.number = i.call_number, 0)
             FROM items i JOIN instances n ON n.id = i.instance_id
             LEFT JOIN kept_call_numbers k ON k.item_id = i.id WHERE i.id = ?1",
            params![item.0],
            |row| {
                Ok(Current {
                    instance: InstanceId(row.get(0)?),
                    number: row.get(1)?,
                    branch: row.get(2)?,
                    collection: row.get(3)?,
                    item_version: row.get(4)?,
                    record_version: row.get(5)?,
                    kept: row.get(6)?,
                })
            },
        )
        .optional()?)
}

/// Writes the numbers of one slice.
fn write_slice(
    tx: &WriteTx<'_>,
    batch: BatchId,
    numbers: &[NewNumber],
    at: Timestamp,
) -> Result<CallSlice, StoreError> {
    let connection = tx.connection();
    let mut slice = empty(batch);
    let mut records = BTreeSet::new();
    for new in numbers {
        // A slice sent again, because its answer was lost, does nothing twice.
        let done = connection
            .prepare_cached("SELECT 1 FROM call_batch_rows WHERE batch_id = ?1 AND item_id = ?2")?
            .exists(params![batch.0, new.item.0])?;
        if done {
            slice.kept += 1;
            continue;
        }
        let found = current(connection, new.item)?;
        let before = found.as_ref().and_then(|found| found.number.clone());
        let number = new.number.trim();
        if before.as_deref() == Some(number) {
            slice.right += 1;
            continue;
        }
        let obstacle = obstacle(connection, new, number, found.as_ref())?;
        connection.execute_cached(
            "INSERT INTO call_batch_rows (batch_id, item_id, state, before, after, obstacle)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                batch.0,
                new.item.0,
                if obstacle.is_some() { LEFT } else { CHANGED },
                before,
                number,
                obstacle.map(CallObstacle::name)
            ],
        )?;
        match (obstacle, found) {
            (None, Some(found)) => {
                set_number(connection, new.item, Some(number))?;
                spine_labels::changed(connection, new.item, before.as_deref(), batch, at)?;
                records.insert(found.instance);
                slice.changed.push((new.item, found.instance));
            }
            (obstacle, _) => slice
                .left
                .push((new.item, obstacle.unwrap_or(CallObstacle::Gone))),
        }
    }
    // Once for each record and after every Item was compared with the version it was read at.
    for instance in records {
        record_changed(tx, instance)?;
    }
    Ok(slice)
}

/// Why the Item does not get `number`, if anything is in the way.
fn obstacle(
    connection: &Connection,
    new: &NewNumber,
    number: &str,
    found: Option<&Current>,
) -> Result<Option<CallObstacle>, StoreError> {
    let Some(found) = found else {
        return Ok(Some(CallObstacle::Gone));
    };
    if found.kept {
        return Ok(Some(CallObstacle::Kept));
    }
    if (found.item_version, found.record_version) != (new.item_version, new.record_version) {
        return Ok(Some(CallObstacle::ChangedMeanwhile));
    }
    let Some(probe) = ShelfProbe::of(new.shelf, number, found.branch, found.collection) else {
        return Ok(None);
    };
    // The Items this batch already wrote are on the shelf too: two books of the batch do not
    // get one number.
    let taken = crate::shelf::matches_in(connection, found.instance, &[probe])?;
    Ok((!taken.concat().is_empty()).then_some(CallObstacle::Taken))
}

fn set_number(
    connection: &Connection,
    item: ItemId,
    number: Option<&str>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE items SET call_number = ?2, row_version = row_version + 1 WHERE id = ?1",
        params![item.0, number],
    )?;
    Ok(())
}

fn ended(
    connection: &Connection,
    slice: &CallSlice,
    finished: Option<Timestamp>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE operation_batches SET changed = changed + ?2, finished_at = ?3 WHERE id = ?1",
        params![
            slice.batch.0,
            i64::try_from(slice.changed.len()).unwrap_or(i64::MAX),
            finished.map(Timestamp::as_second)
        ],
    )?;
    Ok(())
}

fn undoable(connection: &Connection, batch: BatchId) -> Result<(), Failed> {
    let undone: Option<bool> = connection
        .query_row_cached(
            "SELECT b.undone_at IS NOT NULL
             FROM operation_batches b JOIN call_batches c ON c.batch_id = b.id
             WHERE b.id = ?1",
            params![batch.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    match undone {
        None => Err(refuse(CallBatchRefusal::Unknown(batch))),
        Some(true) => Err(refuse(CallBatchRefusal::Undone(batch))),
        Some(false) => Ok(()),
    }
}

/// Gives the next Items the number they had. One whose number is no longer the batch's was
/// changed by somebody since, and keeps it, as does one the library chose to keep.
fn undo_slice(tx: &WriteTx<'_>, batch: BatchId, at: Timestamp) -> Result<CallSlice, StoreError> {
    let connection = tx.connection();
    let mut slice = empty(batch);
    let mut records = BTreeSet::new();
    for row in next_to_undo(connection, batch)? {
        connection.execute_cached(
            "UPDATE call_batch_rows SET state = ?3 WHERE batch_id = ?1 AND item_id = ?2",
            params![
                batch.0,
                row.item.0,
                if row.ours.is_some() {
                    GIVEN_BACK
                } else {
                    LEFT_AT_UNDOING
                }
            ],
        )?;
        if let Some(instance) = row.ours {
            set_number(connection, row.item, row.before.as_deref())?;
            spine_labels::changed(connection, row.item, Some(&row.after), batch, at)?;
            records.insert(instance);
            slice.changed.push((row.item, instance));
        } else {
            slice.kept += 1;
        }
    }
    for instance in records {
        record_changed(tx, instance)?;
    }
    slice.finished = !connection
        .prepare_cached("SELECT 1 FROM call_batch_rows WHERE batch_id = ?1 AND state = ?2")?
        .exists(params![batch.0, CHANGED])?;
    if slice.finished {
        connection.execute(
            "UPDATE operation_batches SET undone_at = ?2, undone_by = ?3 WHERE id = ?1",
            params![batch.0, at.as_second(), tx.actor()],
        )?;
    }
    Ok(slice)
}

/// An Item of the batch not undone yet.
struct ToUndo {
    item: ItemId,
    before: Option<String>,
    after: String,
    /// Its record, while the number is still the one the batch wrote.
    ours: Option<InstanceId>,
}

fn next_to_undo(connection: &Connection, batch: BatchId) -> Result<Vec<ToUndo>, StoreError> {
    let limit = i64::try_from(SLICE).unwrap_or(i64::MAX);
    let mut rows = connection.prepare_cached(
        "SELECT r.item_id, r.before, CASE WHEN i.call_number = r.after
                    AND k.number IS NOT i.call_number THEN i.instance_id END,
                r.after
         FROM call_batch_rows r LEFT JOIN items i ON i.id = r.item_id
         LEFT JOIN kept_call_numbers k ON k.item_id = r.item_id
         WHERE r.batch_id = ?1 AND r.state = ?2 ORDER BY r.item_id LIMIT ?3",
    )?;
    let rows = rows.query_map(params![batch.0, CHANGED, limit], |row| {
        Ok(ToUndo {
            item: ItemId(row.get(0)?),
            before: row.get(1)?,
            ours: row.get::<_, Option<i64>>(2)?.map(InstanceId),
            after: row.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Takes away what the batches keep of the Items that `deletion` had, before they go for good.
pub(crate) fn forget(connection: &Connection, deletion: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM call_batch_rows
         WHERE item_id IN (SELECT id FROM deleted_items
                           WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL)",
        params![deletion],
    )?;
    Ok(())
}
