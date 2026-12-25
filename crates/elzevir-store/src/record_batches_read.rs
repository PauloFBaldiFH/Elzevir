// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens of the batches of records read (docs/specs/catalog/record-batches.md,
//! items 27 to 41).

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::entity_image::EntityImage;
use elzevir_app::listing::FamilyHead;
use elzevir_app::record_batches::{
    BATCH_PAGE, BatchUndoing, ChangeTemplate, LeftRecord, Obstacle, ReadBlock, RecordBatchLine,
    RecordBatchReader, RecordBatchView, RecordChange, SeenRecord,
};
use elzevir_domain::catalog::{BatchId, HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::cached::CachedStatements;
use crate::record_batches::{CHANGED, GIVEN_BACK, LEFT, STAYED};
use crate::record_batches_undo::would_undo;
use crate::record_bin::image_now;
use crate::statements::current_version;
use crate::{ElzevirStore, StoreError};

pub(crate) fn unread(error: impl std::fmt::Display) -> CatalogReadError {
    CatalogReadError(error.to_string())
}

impl RecordBatchReader for ElzevirStore {
    fn works_of(&self, instances: &[InstanceId]) -> Result<Vec<WorkId>, CatalogReadError> {
        let ids: Vec<i64> = instances.iter().map(|instance| instance.0).collect();
        self.readers().read(|c| works_of(c, &ids)).map_err(unread)
    }

    fn blocks(&self, entity: EntityKind, ids: &[i64]) -> Result<Vec<ReadBlock>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut blocks = Vec::with_capacity(ids.len());
                for id in ids {
                    blocks.extend(block(c, EntityRef { entity, id: *id })?);
                }
                Ok::<_, StoreError>(blocks)
            })
            .map_err(unread)
    }

    fn record_batch(&self, batch: BatchId) -> Result<Option<RecordBatchView>, CatalogReadError> {
        self.readers().read(|c| view(c, batch)).map_err(unread)
    }

    fn undoing(&self, batch: BatchId) -> Result<BatchUndoing, CatalogReadError> {
        self.readers().read(|c| undoing(c, batch)).map_err(unread)
    }

    fn record_batches(
        &self,
        page: usize,
    ) -> Result<(Vec<RecordBatchLine>, usize), CatalogReadError> {
        self.readers().read(|c| listed(c, page)).map_err(unread)
    }

    fn past_batches(&self, until: Date) -> Result<Vec<BatchId>, CatalogReadError> {
        self.readers().read(|c| past(c, until)).map_err(unread)
    }

    fn change_templates(&self) -> Result<Vec<ChangeTemplate>, CatalogReadError> {
        self.readers()
            .read(crate::change_templates::change_templates)
            .map_err(unread)
    }
}

/// The Works of `instances`, in the order their first Instance has there.
fn works_of(connection: &Connection, instances: &[i64]) -> Result<Vec<WorkId>, StoreError> {
    let works = connection
        .prepare_cached(
            "SELECT i.work_id FROM json_each(?1) asked JOIN instances i ON i.id = asked.value
             GROUP BY i.work_id ORDER BY min(asked.key)",
        )?
        .query_map([serde_json::to_string(instances)?], |row| {
            Ok(WorkId(row.get(0)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(works)
}

/// The Work of a block and the Work's Hub: of the Work ?1 when ?2, else of the Instance ?1.
const FAMILY: &str = "SELECT id, hub_id FROM works
     WHERE id = CASE WHEN ?2 THEN ?1 ELSE (SELECT work_id FROM instances WHERE id = ?1) END";

pub(crate) fn family(work: i64, hub: Option<i64>) -> FamilyHead {
    hub.map_or(FamilyHead::Work(WorkId(work)), |hub| {
        FamilyHead::Hub(HubId(hub))
    })
}

/// One block as it is now; `None` when it is not in the catalog.
fn block(connection: &Connection, block: EntityRef) -> Result<Option<ReadBlock>, StoreError> {
    let Some(row_version) = current_version(connection, block)? else {
        return Ok(None);
    };
    let Some(image) = image_now(connection, block)? else {
        return Ok(None);
    };
    let title = match &image {
        EntityImage::Work(work) => work.title.clone(),
        EntityImage::Instance(instance) => instance.title.clone(),
        EntityImage::Hub(_) | EntityImage::Item(_) => return Ok(None),
    };
    let family = connection.query_row_cached(
        FAMILY,
        params![block.id, block.entity == EntityKind::Work],
        |row| Ok(family(row.get(0)?, row.get(1)?)),
    )?;
    Ok(Some(ReadBlock {
        seen: SeenRecord {
            id: block.id,
            row_version,
        },
        title,
        family,
        image,
    }))
}

/// The columns of a batch that [`register_row`] reads.
const BATCHES: &str = "SELECT b.id, b.change, coalesce(a.login, ''), b.started_at, b.finished_at,
            b.asked, b.changed, b.undone_at, coalesce(u.login, ''), r.emptied_at
     FROM operation_batches b JOIN record_batches r ON r.batch_id = b.id
     LEFT JOIN staff_accounts a ON a.id = b.author_id
     LEFT JOIN staff_accounts u ON u.id = b.undone_by";

/// A row of the register as it is stored.
struct RegisterRow {
    batch: BatchId,
    change: String,
    author: String,
    started: i64,
    finished: Option<i64>,
    asked: u32,
    changed: u32,
    undone: Option<i64>,
    undone_by: String,
    emptied: Option<i64>,
}

fn register_row(row: &Row<'_>) -> rusqlite::Result<RegisterRow> {
    Ok(RegisterRow {
        batch: BatchId(row.get(0)?),
        change: row.get(1)?,
        author: row.get(2)?,
        started: row.get(3)?,
        finished: row.get(4)?,
        asked: row.get(5)?,
        changed: row.get(6)?,
        undone: row.get(7)?,
        undone_by: row.get(8)?,
        emptied: row.get(9)?,
    })
}

fn one(connection: &Connection, batch: BatchId) -> Result<Option<RegisterRow>, StoreError> {
    Ok(connection
        .query_row_cached(
            &format!("{BATCHES} WHERE b.id = ?1"),
            [batch.0],
            register_row,
        )
        .optional()?)
}

/// A batch of the register, with the records it and its undoing left.
fn view(connection: &Connection, batch: BatchId) -> Result<Option<RecordBatchView>, StoreError> {
    let Some(row) = one(connection, batch)? else {
        return Ok(None);
    };
    let change: RecordChange = serde_json::from_str(&row.change)?;
    let entity = change.entity();
    let (kept, back): (u32, u32) = connection.query_row_cached(
        "SELECT count(*) FILTER (WHERE state = ?2 AND before IS NOT NULL), count(*) FILTER (WHERE state = ?3)
         FROM record_batch_rows WHERE batch_id = ?1",
        params![batch.0, CHANGED, GIVEN_BACK],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let why = |state| why_left(connection, batch, entity, state);
    Ok(Some(RecordBatchView {
        batch,
        author: row.author,
        started: moment(row.started)?,
        finished: row.finished.map(moment).transpose()?,
        asked: count(row.asked),
        changed: count(row.changed),
        left: why(LEFT)?,
        undone: match row.undone {
            Some(second) => Some((moment(second)?, row.undone_by)),
            None => None,
        },
        // What is left of a batch being emptied is not enough to undo it.
        kept: if row.emptied.is_some() {
            0
        } else {
            count(kept)
        },
        emptied: row.emptied.map(moment).transpose()?,
        back: count(back),
        stayed: why(STAYED)?,
        partly: why(GIVEN_BACK)?,
        change,
    }))
}

/// The batches of one page of the list, the newest first, and how many there are.
fn listed(
    connection: &Connection,
    page: usize,
) -> Result<(Vec<RecordBatchLine>, usize), StoreError> {
    let total: u32 =
        connection.query_row_cached("SELECT count(*) FROM record_batches", [], |row| row.get(0))?;
    let from = page.saturating_sub(1).saturating_mul(BATCH_PAGE);
    let rows = connection
        .prepare_cached(&format!("{BATCHES} ORDER BY b.id DESC LIMIT ?1 OFFSET ?2"))?
        .query_map(
            params![
                i64::try_from(BATCH_PAGE).unwrap_or(i64::MAX),
                i64::try_from(from).unwrap_or(i64::MAX)
            ],
            register_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let lines = rows
        .into_iter()
        .map(|row| {
            Ok(RecordBatchLine {
                batch: row.batch,
                change: serde_json::from_str(&row.change)?,
                author: row.author,
                started: moment(row.started)?,
                asked: count(row.asked),
                changed: count(row.changed),
                finished: row.finished.is_some(),
                undone: row.undone.is_some(),
            })
        })
        .collect::<Result<_, StoreError>>()?;
    Ok((lines, count(total)))
}

/// The batches that began up to the day `until` and still keep images (item 49).
fn past(connection: &Connection, until: Date) -> Result<Vec<BatchId>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT r.batch_id FROM record_batches r JOIN operation_batches b ON b.id = r.batch_id
             WHERE date(b.started_at, 'unixepoch') <= ?1
               AND EXISTS (SELECT 1 FROM record_batch_rows k
                           WHERE k.batch_id = r.batch_id AND k.before IS NOT NULL)
             ORDER BY r.batch_id",
        )?
        .query_map([until.to_string()], |row| Ok(BatchId(row.get(0)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// What undoing `batch` would do now; nothing for one that does not exist or was undone.
fn undoing(connection: &Connection, batch: BatchId) -> Result<BatchUndoing, StoreError> {
    let Some(row) = one(connection, batch)? else {
        return Ok(BatchUndoing::default());
    };
    if row.emptied.is_some() {
        return Ok(BatchUndoing::default());
    }
    let change: RecordChange = serde_json::from_str(&row.change)?;
    let (back, stay) = would_undo(connection, batch, &change)?;
    let left = stay
        .into_iter()
        .map(|(id, obstacle)| named(connection, change.entity(), id, obstacle))
        .collect::<Result<_, _>>()?;
    Ok(BatchUndoing { back, left })
}

pub(crate) fn moment(second: i64) -> Result<Timestamp, StoreError> {
    Timestamp::from_second(second)
        .map_err(|error| StoreError::Serialize(format!("a batch at second {second}: {error}")))
}

/// The records of `batch` in `state` with a reason written, by number.
fn why_left(
    connection: &Connection,
    batch: BatchId,
    entity: EntityKind,
    state: i64,
) -> Result<Vec<LeftRecord>, StoreError> {
    let rows: Vec<(i64, String)> = connection
        .prepare_cached(
            "SELECT entity_id, obstacle FROM record_batch_rows
             WHERE batch_id = ?1 AND state = ?2 AND obstacle IS NOT NULL ORDER BY entity_id",
        )?
        .query_map(params![batch.0, state], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(id, obstacle)| {
            let known = Obstacle::ALL
                .into_iter()
                .find(|known| known.name() == obstacle)
                .ok_or_else(|| {
                    StoreError::Serialize(format!("a record left because of {obstacle}"))
                })?;
            named(connection, entity, id, known)
        })
        .collect()
}

/// A record left, with its title and its place when it is in the catalog.
fn named(
    connection: &Connection,
    entity: EntityKind,
    id: i64,
    obstacle: Obstacle,
) -> Result<LeftRecord, StoreError> {
    let sql = if entity == EntityKind::Work {
        "SELECT w.title, w.id, w.hub_id FROM works w WHERE w.id = ?1"
    } else {
        "SELECT i.title, w.id, w.hub_id FROM instances i JOIN works w ON w.id = i.work_id
         WHERE i.id = ?1"
    };
    let (title, family) = connection
        .query_row_cached(sql, params![id], |row| {
            Ok((row.get(0)?, family(row.get(1)?, row.get(2)?)))
        })
        .optional()?
        .unzip();
    Ok(LeftRecord {
        block: EntityRef { entity, id },
        title,
        family,
        obstacle,
    })
}

pub(crate) fn count(stored: u32) -> usize {
    usize::try_from(stored).unwrap_or(usize::MAX)
}
