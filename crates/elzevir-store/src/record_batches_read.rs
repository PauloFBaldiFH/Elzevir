// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens of the batches of records read (docs/specs/catalog/record-batches.md,
//! items 27 to 31).

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::entity_image::EntityImage;
use elzevir_app::listing::FamilyHead;
use elzevir_app::record_batches::{
    LeftRecord, Obstacle, ReadBlock, RecordBatchReader, RecordBatchView, SeenRecord,
};
use elzevir_domain::catalog::{BatchId, HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::record_bin::image_now;
use crate::statements::{current_version, kind_number};
use crate::{ElzevirStore, StoreError};

fn unread(error: impl std::fmt::Display) -> CatalogReadError {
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

fn family(work: i64, hub: Option<i64>) -> FamilyHead {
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

/// A batch of the register, with the records it left.
fn view(connection: &Connection, batch: BatchId) -> Result<Option<RecordBatchView>, StoreError> {
    let found = connection
        .query_row_cached(
            "SELECT b.change, coalesce(a.login, ''), b.started_at, b.finished_at, b.asked,
                    b.changed, r.entity_kind
             FROM operation_batches b JOIN record_batches r ON r.batch_id = b.id
             LEFT JOIN staff_accounts a ON a.id = b.author_id
             WHERE b.id = ?1",
            [batch.0],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, u32>(4)?,
                    row.get::<_, u32>(5)?,
                    row.get::<_, i64>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((change, author, started, finished, asked, changed, kind)) = found else {
        return Ok(None);
    };
    let entity = if kind == kind_number(EntityKind::Work) {
        EntityKind::Work
    } else {
        EntityKind::Instance
    };
    Ok(Some(RecordBatchView {
        batch,
        change: serde_json::from_str(&change)?,
        author,
        started: moment(started)?,
        finished: finished.map(moment).transpose()?,
        asked: count(asked),
        changed: count(changed),
        left: left(connection, batch, entity)?,
    }))
}

fn moment(second: i64) -> Result<Timestamp, StoreError> {
    Timestamp::from_second(second)
        .map_err(|error| StoreError::Serialize(format!("a batch at second {second}: {error}")))
}

fn left(
    connection: &Connection,
    batch: BatchId,
    entity: EntityKind,
) -> Result<Vec<LeftRecord>, StoreError> {
    // The Work of the record, which is itself when the batch is of Works.
    let (title, of_work) = if entity == EntityKind::Work {
        ("w.title", "")
    } else {
        ("i.title", "LEFT JOIN instances i ON i.id = r.entity_id")
    };
    let work = if entity == EntityKind::Work {
        "r.entity_id"
    } else {
        "i.work_id"
    };
    let mut statement = connection.prepare_cached(&format!(
        "SELECT r.entity_id, {title}, r.obstacle, w.id, w.hub_id
         FROM record_batch_rows r {of_work} LEFT JOIN works w ON w.id = {work}
         WHERE r.batch_id = ?1 AND r.state = 3 ORDER BY r.entity_id"
    ))?;
    let rows = statement
        .query_map(params![batch.0], |row| {
            let work: Option<i64> = row.get(3)?;
            let hub = row.get(4)?;
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, String>(2)?,
                work.map(|work| family(work, hub)),
            ))
        })?
        .collect::<rusqlite::Result<Vec<(i64, Option<String>, String, Option<FamilyHead>)>>>()?;
    rows.into_iter()
        .map(|(id, title, obstacle, family)| {
            let obstacle = Obstacle::ALL
                .into_iter()
                .find(|known| known.name() == obstacle)
                .ok_or_else(|| {
                    StoreError::Serialize(format!("a record left because of {obstacle}"))
                })?;
            Ok(LeftRecord {
                block: EntityRef { entity, id },
                title,
                family,
                obstacle,
            })
        })
        .collect()
}

fn count(stored: u32) -> usize {
    usize::try_from(stored).unwrap_or(usize::MAX)
}
