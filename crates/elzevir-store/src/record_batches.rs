// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records at once, on SQLite
//! (docs/specs/catalog/record-batches.md).

use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, InstanceUpdate, WorkUpdate};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::record_batches::{
    BlockChanges, Decision, EMPTIED_AT_ONCE, MAX_RECORDS, Obstacle, RecordBatchCommand,
    RecordBatchRefusal, RecordChange, RecordSlice, SLICE, SeenRecord, only,
};
use elzevir_domain::catalog::{BatchId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::refused;
use crate::record_bin::image_now;
use crate::statements::{current_version, kind_number};
use crate::{CommandFailed, StoreError, WriteTx};

pub(crate) type Failed = CommandFailed<WriteRefusal>;

/// The states of a row: a record the batch changed, one that went back at the undoing, one
/// that stayed as it was at the undoing, and one the change itself left.
pub(crate) const CHANGED: i64 = 0;
pub(crate) const GIVEN_BACK: i64 = 1;
pub(crate) const STAYED: i64 = 2;
pub(crate) const LEFT: i64 = 3;

pub(crate) fn refuse(refusal: RecordBatchRefusal) -> Failed {
    refused(CatalogRefusal::Batch(refusal))
}

/// Runs one command of a batch inside the writer's transaction.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &RecordBatchCommand,
) -> Result<CatalogOutput, Failed> {
    let slice = match command {
        RecordBatchCommand::Open { asked, change, at } => RecordSlice {
            batch: open(tx, *asked, change, *at)?,
            changed: Vec::new(),
            left: Vec::new(),
            right: 0,
            finished: false,
        },
        RecordBatchCommand::Change {
            batch,
            records,
            last,
            at,
        } => {
            check_slice(records)?;
            let change = going_on(tx.connection(), *batch)?;
            let slice = change_slice(tx, *batch, &change, records, *last)?;
            ended(
                tx.connection(),
                *batch,
                slice.changed.len(),
                last.then_some(*at),
            )?;
            slice
        }
        RecordBatchCommand::Undo { batch, at } => {
            crate::record_batches_undo::undo_slice(tx, *batch, *at)?
        }
        RecordBatchCommand::Empty { batch, at } => RecordSlice {
            batch: *batch,
            changed: Vec::new(),
            left: Vec::new(),
            right: 0,
            finished: empty(tx.connection(), *batch, *at)?,
        },
    };
    Ok(CatalogOutput::Batch(slice))
}

/// The rows of a new batch in the register and in its own table (item 1).
fn open(
    tx: &WriteTx<'_>,
    asked: u32,
    change: &RecordChange,
    at: Timestamp,
) -> Result<BatchId, Failed> {
    let count = usize::try_from(asked).unwrap_or(usize::MAX);
    if count == 0 || count > MAX_RECORDS {
        return Err(refuse(RecordBatchRefusal::Size {
            asked: count,
            max: MAX_RECORDS,
        }));
    }
    let change = change
        .clone()
        .checked()
        .map_err(|refusal| refuse(refusal.into()))?;
    Ok(register(tx, asked, &change, at)?)
}

fn register(
    tx: &WriteTx<'_>,
    asked: u32,
    change: &RecordChange,
    at: Timestamp,
) -> Result<BatchId, StoreError> {
    let connection = tx.connection();
    connection.execute(
        "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
         VALUES ('records', ?1, ?2, ?3, ?4)",
        params![
            serde_json::to_string(change)?,
            tx.actor(),
            at.as_second(),
            asked
        ],
    )?;
    let batch = connection.last_insert_rowid();
    connection.execute(
        "INSERT INTO record_batches (batch_id, entity_kind) VALUES (?1, ?2)",
        params![batch, kind_number(change.entity())],
    )?;
    Ok(BatchId(batch))
}

fn check_slice(records: &[SeenRecord]) -> Result<(), Failed> {
    if records.is_empty() || records.len() > SLICE {
        return Err(refuse(RecordBatchRefusal::Size {
            asked: records.len(),
            max: SLICE,
        }));
    }
    let mut seen = BTreeSet::new();
    match records.iter().find(|record| !seen.insert(record.id)) {
        Some(record) => Err(refuse(RecordBatchRefusal::Repeated(record.id))),
        None => Ok(()),
    }
}

/// The change of a batch of records that has not ended nor begun to be undone.
fn going_on(connection: &Connection, batch: BatchId) -> Result<RecordChange, Failed> {
    let found: Option<(bool, String)> = connection
        .query_row_cached(
            "SELECT b.finished_at IS NULL AND b.undone_at IS NULL AND r.emptied_at IS NULL
                AND NOT EXISTS (
                 SELECT 1 FROM record_batch_rows WHERE batch_id = ?1 AND state IN (1, 2)),
                    b.change
             FROM operation_batches b JOIN record_batches r ON r.batch_id = b.id
             WHERE b.id = ?1",
            params![batch.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refuse(RecordBatchRefusal::Unknown(batch))),
        Some((false, _)) => Err(refuse(RecordBatchRefusal::Ended(batch))),
        Some((true, change)) => Ok(serde_json::from_str(&change).map_err(StoreError::from)?),
    }
}

/// Changes the records of one slice (items 18 to 22).
fn change_slice(
    tx: &WriteTx<'_>,
    batch: BatchId,
    change: &RecordChange,
    records: &[SeenRecord],
    last: bool,
) -> Result<RecordSlice, Failed> {
    let mut slice = RecordSlice {
        batch,
        changed: Vec::with_capacity(records.len()),
        left: Vec::new(),
        right: 0,
        finished: last,
    };
    for record in records {
        let block = EntityRef {
            entity: change.entity(),
            id: record.id,
        };
        match change_record(tx, batch, change, block, record.row_version)? {
            Outcome::Changed => slice.changed.push(block),
            Outcome::AlreadyRight => slice.right += 1,
            Outcome::Left(obstacle) => {
                leave(tx.connection(), batch, record.id, obstacle)?;
                slice.left.push((block, obstacle));
            }
        }
    }
    Ok(slice)
}

/// What became of one record.
enum Outcome {
    Changed,
    AlreadyRight,
    Left(Obstacle),
}

/// Changes one record as the record form would, and keeps what it was and what it is.
fn change_record(
    tx: &WriteTx<'_>,
    batch: BatchId,
    change: &RecordChange,
    block: EntityRef,
    seen: i64,
) -> Result<Outcome, Failed> {
    let connection = tx.connection();
    match current_version(connection, block)? {
        None => return Ok(Outcome::Left(Obstacle::Gone)),
        Some(version) if version != seen => {
            return Ok(Outcome::Left(Obstacle::ChangedMeanwhile));
        }
        Some(_) => {}
    }
    let Some(before) = image_now(connection, block)? else {
        return Ok(Outcome::Left(Obstacle::Gone));
    };
    match change.decide(&before) {
        Decision::AlreadyRight => return Ok(Outcome::AlreadyRight),
        Decision::LeftOut(obstacle) => return Ok(Outcome::Left(obstacle)),
        Decision::Changes(BlockChanges::Work(changes)) => {
            match crate::cataloging_rules::check_changes(tx, block.id, &changes) {
                Err(CommandFailed::Rejected(_)) => {
                    return Ok(Outcome::Left(Obstacle::HeadingNotInCatalog));
                }
                checked => checked?,
            }
            crate::editing::update_work(
                tx,
                &WorkUpdate {
                    work: WorkId(block.id),
                    row_version: seen,
                    changes,
                },
            )?;
        }
        Decision::Changes(BlockChanges::Instance(changes)) => {
            crate::editing::update_instance(
                tx,
                &InstanceUpdate {
                    instance: InstanceId(block.id),
                    row_version: seen,
                    changes,
                },
            )?;
        }
    }
    let Some(after) = image_now(connection, block)? else {
        return Ok(Outcome::Left(Obstacle::Gone));
    };
    let (before, after) = (only(change, before), only(change, after));
    connection
        .execute_cached(
            "INSERT INTO record_batch_rows (batch_id, entity_id, state, before, after)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                batch.0,
                block.id,
                CHANGED,
                before.encode().map_err(StoreError::from)?,
                after.encode().map_err(StoreError::from)?
            ],
        )
        .map_err(StoreError::from)?;
    Ok(Outcome::Changed)
}

/// Keeps why a record was left (item 22). One that an earlier slice of the batch had already
/// dealt with keeps what that slice wrote.
fn leave(
    connection: &Connection,
    batch: BatchId,
    record: i64,
    obstacle: Obstacle,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "INSERT INTO record_batch_rows (batch_id, entity_id, state, obstacle)
         VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
        params![batch.0, record, LEFT, obstacle.name()],
    )?;
    Ok(())
}

fn ended(
    connection: &Connection,
    batch: BatchId,
    changed: usize,
    finished: Option<Timestamp>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE operation_batches SET changed = changed + ?2, finished_at = ?3 WHERE id = ?1",
        params![
            batch.0,
            i64::try_from(changed).unwrap_or(i64::MAX),
            finished.map(Timestamp::as_second)
        ],
    )?;
    Ok(())
}

/// Takes away the images of some records of `batch`, dated `at` from the first time on (item
/// 48). Whether none is left.
fn empty(connection: &Connection, batch: BatchId, at: Timestamp) -> Result<bool, Failed> {
    let known = connection
        .execute(
            "UPDATE record_batches SET emptied_at = coalesce(emptied_at, ?2) WHERE batch_id = ?1",
            params![batch.0, at.as_second()],
        )
        .map_err(StoreError::from)?;
    if known == 0 {
        return Err(refuse(RecordBatchRefusal::Unknown(batch)));
    }
    let gone = connection
        .execute(
            "UPDATE record_batch_rows SET before = NULL, after = NULL
             WHERE batch_id = ?1 AND entity_id IN (
                 SELECT entity_id FROM record_batch_rows
                 WHERE batch_id = ?1 AND before IS NOT NULL ORDER BY entity_id LIMIT ?2)",
            params![batch.0, i64::try_from(EMPTIED_AT_ONCE).unwrap_or(i64::MAX)],
        )
        .map_err(StoreError::from)?;
    Ok(gone < EMPTIED_AT_ONCE)
}

/// Takes away what the batches keep of the blocks of one kind that `deletion` had, before
/// they go for good (item 22).
pub(crate) fn forget(
    connection: &Connection,
    kind: EntityKind,
    deleted: &str,
    deletion: i64,
) -> rusqlite::Result<()> {
    connection.execute(
        &format!(
            "DELETE FROM record_batch_rows
             WHERE entity_id IN (SELECT id FROM {deleted}
                                 WHERE audit_seq = ?1 AND image IS NOT NULL
                                   AND purged_at IS NULL)
               AND batch_id IN (SELECT batch_id FROM record_batches WHERE entity_kind = ?2)"
        ),
        params![deletion, kind_number(kind)],
    )?;
    Ok(())
}
