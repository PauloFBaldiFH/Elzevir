// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.undo_batch`: gives each record a batch changed what the property said before
//! (docs/specs/catalog/record-batches.md, items 34 to 40).

use elzevir_app::entity_image::EntityImage;
use elzevir_app::record_batches::{
    Obstacle, RecordBatchRefusal, RecordChange, RecordSlice, SLICE, goes_back,
};
use elzevir_app::record_bin::Unfit;
use elzevir_app::undo::{InstancePart, Parts};
use elzevir_domain::catalog::BatchId;
use elzevir_domain::statement::EntityRef;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::record_changed;
use crate::editing::{bump, instances_of};
use crate::record_batches::{CHANGED, Failed, GIVEN_BACK, STAYED, refuse};
use crate::record_bin::{image_now, write_instance, write_work};
use crate::statements::{current_version, kind_number};
use crate::{StoreError, WriteTx};

/// A record the batch changed, with what was kept of it.
struct Kept {
    id: i64,
    before: EntityImage,
    after: EntityImage,
}

/// The next slice of the undoing of `batch`; the last one closes it.
pub(crate) fn undo_slice(
    tx: &WriteTx<'_>,
    batch: BatchId,
    at: Timestamp,
) -> Result<RecordSlice, Failed> {
    let connection = tx.connection();
    let change = change_of(connection, batch)?;
    let kept = kept(connection, batch, SLICE)?;
    if kept.is_empty() {
        return Err(refuse(RecordBatchRefusal::NothingKept(batch)));
    }
    let mut slice = RecordSlice {
        batch,
        changed: Vec::with_capacity(kept.len()),
        left: Vec::new(),
        right: 0,
        finished: false,
    };
    for record in kept {
        let block = EntityRef {
            entity: change.entity(),
            id: record.id,
        };
        let (state, obstacle) = match give_back(tx, batch, &change, block, &record)? {
            Outcome::Back { whole: true } => (GIVEN_BACK, None),
            Outcome::Back { whole: false } => (GIVEN_BACK, Some(Obstacle::Partly)),
            Outcome::Stays(obstacle) => (STAYED, Some(obstacle)),
        };
        match obstacle {
            Some(obstacle) if state == STAYED => slice.left.push((block, obstacle)),
            _ => slice.changed.push(block),
        }
        connection
            .execute_cached(
                "UPDATE record_batch_rows SET state = ?3, obstacle = ?4
                 WHERE batch_id = ?1 AND entity_id = ?2",
                params![batch.0, record.id, state, obstacle.map(Obstacle::name)],
            )
            .map_err(StoreError::from)?;
    }
    slice.finished = close(tx, batch, at)?;
    Ok(slice)
}

/// The change of a batch of records not undone yet.
fn change_of(connection: &Connection, batch: BatchId) -> Result<RecordChange, Failed> {
    let found: Option<(bool, bool, String)> = connection
        .query_row_cached(
            "SELECT b.undone_at IS NOT NULL, r.emptied_at IS NOT NULL, b.change
             FROM operation_batches b JOIN record_batches r ON r.batch_id = b.id
             WHERE b.id = ?1",
            params![batch.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    match found {
        None => Err(refuse(RecordBatchRefusal::Unknown(batch))),
        Some((true, ..)) => Err(refuse(RecordBatchRefusal::Undone(batch))),
        // What is left of one being emptied would undo only part of it.
        Some((_, true, _)) => Err(refuse(RecordBatchRefusal::NothingKept(batch))),
        Some((false, false, change)) => {
            Ok(serde_json::from_str(&change).map_err(StoreError::from)?)
        }
    }
}

/// The first `limit` records of `batch` no undoing looked at yet, by number.
fn kept(connection: &Connection, batch: BatchId, limit: usize) -> Result<Vec<Kept>, StoreError> {
    let rows: Vec<(i64, String, String)> = connection
        .prepare_cached(
            "SELECT entity_id, before, after FROM record_batch_rows
             WHERE batch_id = ?1 AND state = ?2 AND before IS NOT NULL
             ORDER BY entity_id LIMIT ?3",
        )?
        .query_map(
            params![batch.0, CHANGED, i64::try_from(limit).unwrap_or(i64::MAX)],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(id, before, after)| {
            Ok(Kept {
                id,
                before: decoded(batch, id, &before)?,
                after: decoded(batch, id, &after)?,
            })
        })
        .collect()
}

fn decoded(batch: BatchId, id: i64, text: &str) -> Result<EntityImage, StoreError> {
    EntityImage::decode(text).map_err(|error| {
        StoreError::Serialize(format!(
            "what batch {} kept of {id} cannot be read: {error}",
            batch.0
        ))
    })
}

/// What becomes of one record: the parts of it that go back, or why it stays.
fn decide(
    connection: &Connection,
    change: &RecordChange,
    block: EntityRef,
    kept: &Kept,
) -> Result<Result<Parts, Obstacle>, StoreError> {
    if current_version(connection, block)?.is_none() {
        return Ok(Err(Obstacle::Gone));
    }
    let Some(now) = image_now(connection, block)? else {
        return Ok(Err(Obstacle::Gone));
    };
    Ok(goes_back(change, &kept.before, &kept.after, now).ok_or(Obstacle::ChangedMeanwhile))
}

/// What the undoing did with one record.
enum Outcome {
    /// It went back; not whole when something it named is no longer there.
    Back {
        whole: bool,
    },
    Stays(Obstacle),
}

/// Writes back what the batch changed of one record, as the undoing of a save does
/// (undo.md, items 8 and 12).
fn give_back(
    tx: &WriteTx<'_>,
    batch: BatchId,
    change: &RecordChange,
    block: EntityRef,
    kept: &Kept,
) -> Result<Outcome, Failed> {
    let connection = tx.connection();
    let parts = match decide(connection, change, block, kept)? {
        Ok(parts) => parts,
        Err(obstacle) => return Ok(Outcome::Stays(obstacle)),
    };
    let unfit = match (&kept.before, parts) {
        (EntityImage::Work(before), Parts::Work(parts)) => {
            let since = written_at(connection, batch, block)?;
            let unfit = write_work(connection, before, &parts, since)?;
            bump(
                connection,
                "UPDATE works SET row_version = row_version + 1 WHERE id = ?1
                 RETURNING row_version",
                block.id,
            )?;
            for instance in instances_of(connection, before.id)? {
                record_changed(tx, instance)?;
            }
            unfit
        }
        (EntityImage::Instance(before), Parts::Instance(parts)) => {
            let since = written_at(connection, batch, block)?;
            let unfit = write_instance(connection, before, &parts, since)?;
            record_changed(tx, before.id)?;
            if parts.contains(&InstancePart::Title) {
                // A part's document holds its host's title (parts-and-host.md, item 25).
                crate::host_links::reindex_parts(tx, before.id)?;
            }
            unfit
        }
        // A batch keeps only Works or Instances, and `to_undo` pairs each with its parts.
        _ => return Ok(Outcome::Stays(Obstacle::Gone)),
    };
    Ok(Outcome::Back {
        // An authority deleted since is there again with the heading it had.
        whole: unfit
            .iter()
            .all(|unfit| matches!(unfit, Unfit::AuthorityDeleted(_))),
    })
}

/// The entry of the log in which `batch` wrote `block`: an authority whose number was given
/// to another one later is not the one the image names. Without it, 0, after which every
/// authority that went counts.
fn written_at(
    connection: &Connection,
    batch: BatchId,
    block: EntityRef,
) -> Result<i64, StoreError> {
    Ok(connection.query_row_cached(
        "SELECT coalesce(max(l.seq), 0)
         FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
         WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND l.kind = 'catalog.change_batch'
           AND json_extract(l.command, '$.Catalog.Batch.Change.batch') = ?3",
        params![kind_number(block.entity), block.id, batch.0],
        |row| row.get(0),
    )?)
}

/// Dates the undoing once no record waits for it (item 37); whether it did.
fn close(tx: &WriteTx<'_>, batch: BatchId, at: Timestamp) -> Result<bool, StoreError> {
    let connection = tx.connection();
    let finished = !connection
        .prepare_cached("SELECT 1 FROM record_batch_rows WHERE batch_id = ?1 AND state = ?2")?
        .exists(params![batch.0, CHANGED])?;
    if finished {
        connection.execute_cached(
            "UPDATE operation_batches SET undone_at = ?2, undone_by = ?3 WHERE id = ?1",
            params![batch.0, at.as_second(), tx.actor()],
        )?;
    }
    Ok(finished)
}

/// What undoing `batch` would do now: how many records go back, and the ones that stay
/// (item 38). The images are read a slice at a time.
pub(crate) fn would_undo(
    connection: &Connection,
    batch: BatchId,
    change: &RecordChange,
) -> Result<(usize, Vec<(i64, Obstacle)>), StoreError> {
    let (mut back, mut left) = (0, Vec::new());
    let mut statement = connection.prepare_cached(
        "SELECT entity_id, before, after FROM record_batch_rows
         WHERE batch_id = ?1 AND state = ?2 AND before IS NOT NULL ORDER BY entity_id",
    )?;
    let mut rows = statement.query(params![batch.0, CHANGED])?;
    while let Some(row) = rows.next()? {
        let id = row.get(0)?;
        let kept = Kept {
            id,
            before: decoded(batch, id, &row.get::<_, String>(1)?)?,
            after: decoded(batch, id, &row.get::<_, String>(2)?)?,
        };
        let block = EntityRef {
            entity: change.entity(),
            id,
        };
        match decide(connection, change, block, &kept)? {
            Ok(_) => back += 1,
            Err(obstacle) => left.push((id, obstacle)),
        }
    }
    Ok((back, left))
}
