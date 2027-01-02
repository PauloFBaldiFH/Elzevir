// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.undo_import`: takes away what an import created and gives back what it wrote over
//! (docs/specs/catalog/undoing-an-import.md, items 15 to 27). Koha:
//! `C4::ImportBatch::BatchRevertRecords`.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::{EntityImage, InstanceImage};
use elzevir_app::import::recipe::project::SYSTEM;
use elzevir_app::import::register::ImportUndoRefusal;
use elzevir_app::import::undoing::{ImportObstacle, ImportSlice, SHARED_SLICE, SLICE};
use elzevir_app::item_deletion::{DeleteRefusal, KeepRecord};
use elzevir_app::undo::{InstancePart, LeftWhy, Parts, to_undo};
use elzevir_domain::catalog::{BatchId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::{record_changed, refused};
use crate::editing::{bump, instances_of};
use crate::instance_deletion::{keeper, take_instance};
use crate::instance_move::{relating, remove_lone_work, take_works};
use crate::item_deletion::{applies, move_to_deleted};
use crate::record_bin::{ItemsBack, entity, whole_now, write_instance, write_work};
use crate::statements::{kind_number, kind_of};
use crate::{CommandFailed, StoreError, WriteTx, import_shared};
use elzevir_app::staff_profiles::Reach;

type Failed = CommandFailed<WriteRefusal>;

/// The states of a row.
pub(crate) const WAITS: i64 = 0;
pub(crate) const WENT: i64 = 1;
const STAYED: i64 = 2;

/// Something the import wrote over, as it was and as the import left it.
struct Changed {
    block: EntityRef,
    /// The last entry of the log in which the import wrote it.
    seq: i64,
    before: EntityImage,
    after: EntityImage,
}

/// What the import did to one record.
struct Record {
    instance: InstanceId,
    /// Whether the import created it.
    created: bool,
    /// What the import created with it, and the entry of the log that wrote each.
    new: Vec<(EntityRef, i64)>,
    changed: Vec<Changed>,
    /// What the import only tied to its number where it came from.
    tied: Vec<EntityRef>,
}

impl Record {
    fn new_items(&self) -> impl Iterator<Item = ItemId> {
        self.new
            .iter()
            .filter(|(block, _)| block.entity == EntityKind::Item)
            .map(|(block, _)| ItemId(block.id))
    }
}

/// The next slice of the undoing of `batch`; the last one closes it.
pub(crate) fn undo_slice(
    tx: &WriteTx<'_>,
    batch: BatchId,
    at: Timestamp,
) -> Result<ImportSlice, Failed> {
    let connection = tx.connection();
    may_undo(connection, batch)?;
    // One that stopped midway ends here: a program still writing it finds it ended.
    connection
        .execute_cached(
            "UPDATE operation_batches SET finished_at = max(?2, started_at)
             WHERE id = ?1 AND finished_at IS NULL",
            params![batch.0, at.as_second()],
        )
        .map_err(StoreError::from)?;
    let mut slice = ImportSlice {
        batch,
        back: Vec::new(),
        works: Vec::new(),
        left: Vec::new(),
        finished: false,
    };
    let next = waiting(connection, batch, SLICE)?;
    if next.is_empty() {
        let gone = import_shared::take(tx, batch, SHARED_SLICE)?;
        slice.works = gone.works;
        slice.finished = gone.last;
    }
    let mut ties = Ties::new(connection, batch);
    for instance in next {
        let record = record(connection, batch, instance)?;
        let (state, obstacle) = match obstacle(connection, &record, &mut ties)? {
            Some(obstacle) => (STAYED, Some(obstacle)),
            None if give_back(tx, batch, &record, &mut slice.works)? => (WENT, None),
            None => (WENT, Some(ImportObstacle::Partly)),
        };
        connection
            .execute_cached(
                "UPDATE import_batch_rows SET state = ?3, obstacle = ?4
                 WHERE batch_id = ?1 AND instance_id = ?2",
                params![
                    batch.0,
                    instance.0,
                    state,
                    obstacle.map(ImportObstacle::name)
                ],
            )
            .map_err(StoreError::from)?;
        match obstacle {
            Some(obstacle) if state == STAYED => slice.left.push((instance, obstacle)),
            _ => slice.back.push(instance),
        }
    }
    if slice.finished {
        connection
            .execute_cached(
                "UPDATE operation_batches SET undone_at = max(?2, started_at), undone_by = ?3
                 WHERE id = ?1",
                params![batch.0, at.as_second(), tx.actor()],
            )
            .map_err(StoreError::from)?;
    }
    Ok(slice)
}

/// What undoing an import would do (item 31).
#[derive(Default)]
pub(crate) struct Would {
    /// How many records it created would go.
    pub(crate) gone: usize,
    /// How many it changed would go back.
    pub(crate) restored: usize,
    /// The ones that would stay.
    pub(crate) left: Vec<(InstanceId, ImportObstacle)>,
}

/// What [`undo_slice`] would do with every record that waits, with nothing written.
pub(crate) fn would_undo(connection: &Connection, batch: BatchId) -> Result<Would, StoreError> {
    let mut would = Would::default();
    let mut ties = Ties::new(connection, batch);
    for instance in waiting(connection, batch, usize::MAX)? {
        let record = record(connection, batch, instance)?;
        match obstacle(connection, &record, &mut ties)? {
            Some(obstacle) => would.left.push((instance, obstacle)),
            None if record.created => would.gone += 1,
            None => would.restored += 1,
        }
    }
    Ok(would)
}

/// Refuses an import that is not there, was undone, or of which nothing is kept (item 27).
fn may_undo(connection: &Connection, batch: BatchId) -> Result<(), Failed> {
    let found: Option<(bool, bool)> = connection
        .query_row_cached(
            "SELECT b.undone_at IS NOT NULL, i.emptied_at IS NOT NULL
             FROM operation_batches b JOIN import_batches i ON i.batch_id = b.id
             WHERE b.id = ?1",
            params![batch.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let refusal = match found {
        None => ImportUndoRefusal::Unknown(batch),
        Some((true, _)) => ImportUndoRefusal::Undone(batch),
        Some((_, true)) => ImportUndoRefusal::NothingKept(batch),
        Some((false, false)) => return Ok(()),
    };
    Err(refused(CatalogRefusal::ImportUndo(refusal)))
}

/// The first `limit` records of `batch` that wait, the last written first: a Work that two
/// records wrote over goes back through both, in the opposite order (item 24).
fn waiting(
    connection: &Connection,
    batch: BatchId,
    limit: usize,
) -> Result<Vec<InstanceId>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT instance_id FROM import_batch_rows
         WHERE batch_id = ?1 AND state = 0 ORDER BY audit_seq DESC, instance_id DESC",
    )?;
    let mut rows = statement.query(params![batch.0])?;
    let mut next: Vec<InstanceId> = Vec::new();
    let mut seen = BTreeSet::new();
    while next.len() < limit
        && let Some(row) = rows.next()?
    {
        let instance = InstanceId(row.get(0)?);
        if seen.insert(instance.0) {
            next.push(instance);
        }
    }
    Ok(next)
}

/// What `batch` keeps of `instance`.
fn record(
    connection: &Connection,
    batch: BatchId,
    instance: InstanceId,
) -> Result<Record, StoreError> {
    let mut record = Record {
        instance,
        created: false,
        new: Vec::new(),
        changed: Vec::new(),
        tied: Vec::new(),
    };
    let mut statement = connection.prepare_cached(
        "SELECT entity_kind, entity_id, created, audit_seq, before, after
         FROM import_batch_rows WHERE batch_id = ?1 AND instance_id = ?2
         ORDER BY entity_kind, entity_id",
    )?;
    let mut rows = statement.query(params![batch.0, instance.0])?;
    while let Some(row) = rows.next()? {
        let block = entity(kind_of(row.get(0)?)?, row.get(1)?);
        let seq = row.get(3)?;
        if row.get(2)? {
            record.created |= block.entity == EntityKind::Instance;
            record.new.push((block, seq));
        } else if let (Some(before), Some(after)) = (
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
        ) {
            record.changed.push(Changed {
                block,
                seq,
                before: decoded(batch, block, &before)?,
                after: decoded(batch, block, &after)?,
            });
        } else {
            record.tied.push(block);
        }
    }
    Ok(record)
}

fn decoded(batch: BatchId, block: EntityRef, text: &str) -> Result<EntityImage, StoreError> {
    EntityImage::decode(text).map_err(|error| {
        StoreError::Serialize(format!(
            "what import {} kept of {block:?} cannot be read: {error}",
            batch.0
        ))
    })
}

fn asks(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection.query_row_cached(sql, params![id], |row| row.get(0))?)
}

/// Why `record` stays as it is, if it does (items 17 to 20).
fn obstacle(
    connection: &Connection,
    record: &Record,
    ties: &mut Ties<'_>,
) -> Result<Option<ImportObstacle>, StoreError> {
    if let Some(own) = own_obstacle(connection, record)? {
        return Ok(Some(own));
    }
    if !record.created {
        return Ok(None);
    }
    Ok(ties.keeper(record.instance)?.map(ImportObstacle::Kept))
}

/// Why `record` stays, by itself: without looking at the records it is tied to.
fn own_obstacle(
    connection: &Connection,
    record: &Record,
) -> Result<Option<ImportObstacle>, StoreError> {
    let instance = record.instance;
    let itself = entity(EntityKind::Instance, instance.0);
    if !asks(
        connection,
        "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ?1)",
        instance.0,
    )? {
        let merged = crate::record_merge::standing(connection, itself)? != itself;
        return Ok(Some(if merged {
            ImportObstacle::Merged
        } else {
            ImportObstacle::Gone
        }));
    }
    for (block, seq) in &record.new {
        if changed_since(connection, *block, *seq)? {
            return Ok(Some(ImportObstacle::Changed));
        }
    }
    if let Some(obstacle) = written_over(connection, record)? {
        return Ok(Some(obstacle));
    }
    let brought: BTreeSet<ItemId> = record.new_items().collect();
    let mut others = 0_usize;
    for item in items_of(connection, instance)? {
        if !brought.contains(&item) {
            others += 1;
            continue;
        }
        for refusal in DeleteRefusal::ALL {
            // The holds of the record are looked at once, below, for all its Items.
            if refusal != DeleteRefusal::LastItemForHold
                && applies(connection, &Reach::Everywhere, refusal, item, instance)?
            {
                return Ok(Some(ImportObstacle::Item(refusal)));
            }
        }
    }
    if record.created && others > 0 {
        return Ok(Some(ImportObstacle::OtherItems));
    }
    // A record whose Items the import only added keeps its holds while it keeps an Item.
    let emptied = others == 0 && !brought.is_empty();
    if (record.created || emptied)
        && asks(
            connection,
            "SELECT EXISTS (SELECT 1 FROM holds WHERE instance_id = ?1)",
            instance.0,
        )?
    {
        return Ok(Some(ImportObstacle::OnHold));
    }
    Ok(None)
}

/// Whether the catalog wrote `block` after the entry `seq`: what the desk does with an Item
/// is not a change of it (undo.md, item 8).
fn changed_since(connection: &Connection, block: EntityRef, seq: i64) -> Result<bool, StoreError> {
    Ok(connection.query_row_cached(
        "SELECT EXISTS (SELECT 1 FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                        WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND e.audit_seq > ?3
                          AND l.kind LIKE 'catalog.%')",
        params![kind_number(block.entity), block.id, seq],
        |row| row.get(0),
    )?)
}

fn items_of(connection: &Connection, instance: InstanceId) -> Result<Vec<ItemId>, StoreError> {
    Ok(connection
        .prepare_cached("SELECT id FROM items WHERE instance_id = ?1 ORDER BY id")?
        .query_map(params![instance.0], |row| Ok(ItemId(row.get(0)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

/// What goes back of `changed`, given what it is now; `None` when it changed since.
fn goes_back(connection: &Connection, changed: &Changed) -> Result<Option<Parts>, StoreError> {
    let table = match changed.block.entity {
        EntityKind::Work => "SELECT EXISTS (SELECT 1 FROM works WHERE id = ?1)",
        EntityKind::Instance => "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ?1)",
        EntityKind::Item => "SELECT EXISTS (SELECT 1 FROM items WHERE id = ?1)",
        EntityKind::Hub => return Ok(None),
    };
    if !asks(connection, table, changed.block.id)? {
        return Ok(None);
    }
    let now = whole_now(connection, changed.block)?;
    Ok(to_undo(&changed.before, &changed.after, &now))
}

/// Why something the import wrote over cannot go back (item 19).
fn written_over(
    connection: &Connection,
    record: &Record,
) -> Result<Option<ImportObstacle>, StoreError> {
    for changed in &record.changed {
        if goes_back(connection, changed)?.is_none() {
            return Ok(Some(ImportObstacle::Changed));
        }
    }
    let why = items_back(connection, record)?.first_left(connection)?;
    Ok(why.map(|why| match why {
        LeftWhy::BarcodeTaken(_) => ImportObstacle::BarcodeTaken,
        LeftWhy::PlaceMissing(_) => ImportObstacle::PlaceMissing,
        LeftWhy::InCourse => ImportObstacle::InCourse,
        LeftWhy::TakenSomewhere => ImportObstacle::TakenSomewhere,
        LeftWhy::Changed(_) | LeftWhy::Gone | LeftWhy::HeadingTaken { .. } => {
            ImportObstacle::Changed
        }
    }))
}

/// The Items the import wrote over, as they go back.
fn items_back(connection: &Connection, record: &Record) -> Result<ItemsBack, StoreError> {
    let mut items = ItemsBack::default();
    for changed in &record.changed {
        if let EntityImage::Item(before) = &changed.before
            && let Some(Parts::Item(parts)) = goes_back(connection, changed)?
            && let EntityImage::Item(now) = whole_now(connection, changed.block)?
        {
            items.add(*now, before, parts, changed.seq);
        }
    }
    Ok(items)
}

/// The records of the import that others keep: a part goes with the record it is in only when
/// both go (item 20).
struct Ties<'a> {
    connection: &'a Connection,
    batch: BatchId,
    /// Whether each record looked at goes by itself.
    own: BTreeMap<i64, bool>,
}

impl<'a> Ties<'a> {
    fn new(connection: &'a Connection, batch: BatchId) -> Self {
        Self {
            connection,
            batch,
            own: BTreeMap::new(),
        }
    }

    /// The reason something outside the import, or a record of it that stays, keeps `first`,
    /// directly or through other records of the import.
    fn keeper(&mut self, first: InstanceId) -> Result<Option<KeepRecord>, StoreError> {
        let mut seen = BTreeSet::from([first.0]);
        let mut next = vec![first];
        while let Some(instance) = next.pop() {
            for reason in KeepRecord::ALL {
                let found = std::cell::RefCell::new(Vec::new());
                // Every record that names it is let go here and looked at after.
                let goes = |other: EntityRef| {
                    found.borrow_mut().push(other);
                    other.entity == EntityKind::Instance
                };
                if keeper(self.connection, reason, instance, &goes)?.is_some() {
                    return Ok(Some(reason));
                }
                for other in found.into_inner() {
                    if other.id == instance.0 || !seen.insert(other.id) {
                        continue;
                    }
                    if !self.goes(InstanceId(other.id))? {
                        return Ok(Some(reason));
                    }
                    next.push(InstanceId(other.id));
                }
            }
        }
        Ok(None)
    }

    /// Whether the import created `instance` and nothing but its ties could keep it.
    fn goes(&mut self, instance: InstanceId) -> Result<bool, StoreError> {
        if let Some(known) = self.own.get(&instance.0) {
            return Ok(*known);
        }
        let waits: bool = self.connection.query_row_cached(
            "SELECT EXISTS (SELECT 1 FROM import_batch_rows
                            WHERE batch_id = ?1 AND instance_id = ?2 AND entity_kind = 3
                              AND entity_id = ?2 AND created = 1 AND state = ?3)",
            params![self.batch.0, instance.0, WAITS],
            |row| row.get(0),
        )?;
        let goes = waits && {
            let record = record(self.connection, self.batch, instance)?;
            own_obstacle(self.connection, &record)?.is_none()
        };
        self.own.insert(instance.0, goes);
        Ok(goes)
    }
}

/// Takes away what the import created of `record` and gives back what it wrote over; whether
/// all of it went back. The Works that went are added to `works`.
fn give_back(
    tx: &WriteTx<'_>,
    batch: BatchId,
    record: &Record,
    works: &mut Vec<EntityRef>,
) -> Result<bool, Failed> {
    let connection = tx.connection();
    let instance = record.instance;
    let mut whole = true;
    // The Items first: one that goes may have the barcode another gets back.
    for item in record.new_items() {
        // One deleted since by hand is not there any more.
        if items_of(connection, instance)?.contains(&item) {
            move_to_deleted(tx, item)?;
        }
    }
    whole &= items_back(connection, record)?.write(connection)?;
    let mut touched = BTreeSet::from([instance.0]);
    let mut titled = false;
    for changed in &record.changed {
        let Some(parts) = goes_back(connection, changed)? else {
            continue;
        };
        match (&changed.before, &changed.after, parts) {
            (EntityImage::Work(before), _, Parts::Work(parts)) => {
                whole &= write_work(connection, before, &parts, changed.seq)?.is_empty();
                bump(
                    connection,
                    "UPDATE works SET row_version = row_version + 1 WHERE id = ?1
                     RETURNING row_version",
                    before.id.0,
                )?;
                touched.extend(instances_of(connection, before.id)?.iter().map(|id| id.0));
            }
            (
                EntityImage::Instance(before),
                EntityImage::Instance(after),
                Parts::Instance(parts),
            ) => {
                whole &= write_instance(connection, before, &parts, changed.seq)?.is_empty();
                titled = parts.contains(&InstancePart::Title);
                source_back(connection, batch, before, after)?;
            }
            _ => {}
        }
    }
    untie(connection, batch, record)?;
    if record.created {
        let work = connection
            .query_row_cached(
                "SELECT work_id FROM instances WHERE id = ?1",
                params![instance.0],
                |row| row.get(0),
            )
            .map(WorkId)
            .map_err(StoreError::from)?;
        take_instance(tx, instance)?;
        if created_work(connection, batch, work)? && remove_lone_work(tx, work)? {
            works.push(entity(EntityKind::Work, work.0));
        }
        return Ok(whole);
    }
    for id in touched {
        record_changed(tx, InstanceId(id))?;
    }
    if titled {
        // A part's document holds its host's title (parts-and-host.md, item 25).
        crate::host_links::reindex_parts(tx, instance)?;
    }
    Ok(whole)
}

/// Whether `batch` created `work`.
fn created_work(connection: &Connection, batch: BatchId, work: WorkId) -> Result<bool, StoreError> {
    Ok(connection.query_row_cached(
        "SELECT EXISTS (SELECT 1 FROM import_batch_rows
                        WHERE entity_kind = 2 AND entity_id = ?2 AND batch_id = ?1
                          AND created = 1)",
        params![batch.0, work.0],
        |row| row.get(0),
    )?)
}

/// Deletes the Works `batch` created that only its own Works relate to, now that its records
/// went.
pub(crate) fn lone_works(tx: &WriteTx<'_>, batch: BatchId) -> Result<Vec<EntityRef>, StoreError> {
    let connection = tx.connection();
    let mut lone: BTreeSet<i64> = connection
        .prepare_cached(
            "SELECT DISTINCT r.entity_id FROM import_batch_rows r JOIN works w ON w.id = r.entity_id
             WHERE r.batch_id = ?1 AND r.entity_kind = 2 AND r.created = 1 AND r.state = ?2
               AND NOT EXISTS (SELECT 1 FROM instances i WHERE i.work_id = w.id)",
        )?
        .query_map(params![batch.0, WENT], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    // One kept by a Work outside keeps the ones it relates to: look again until none is.
    loop {
        let mut kept = Vec::new();
        for &work in &lone {
            let goes =
                |other: EntityRef| other.entity == EntityKind::Work && lone.contains(&other.id);
            if relating(connection, WorkId(work), &goes)?.is_some() {
                kept.push(work);
            }
        }
        if kept.is_empty() {
            break;
        }
        for work in kept {
            lone.remove(&work);
        }
    }
    let works: Vec<WorkId> = lone.into_iter().map(WorkId).collect();
    take_works(tx, &works)?;
    Ok(works
        .into_iter()
        .map(|work| entity(EntityKind::Work, work.0))
        .collect())
}

/// Gives an Instance the records it had been read from before the import, and the numbers,
/// origins and keys of then, leaving the ones that came since (item 19).
fn source_back(
    connection: &Connection,
    batch: BatchId,
    before: &InstanceImage,
    after: &InstanceImage,
) -> Result<(), StoreError> {
    let id = before.id.0;
    for key in after
        .match_keys
        .iter()
        .filter(|key| !before.match_keys.contains(key))
    {
        connection.execute_cached(
            "DELETE FROM match_keys WHERE rule = ?1 AND key = ?2 AND instance_id = ?3",
            params![key.rule.code(), key.key, id],
        )?;
    }
    for key in before
        .match_keys
        .iter()
        .filter(|key| !after.match_keys.contains(key))
    {
        connection.execute_cached(
            "INSERT OR IGNORE INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, ?3)",
            params![key.rule.code(), key.key, id],
        )?;
    }
    for origin in after
        .origins
        .iter()
        .filter(|origin| !before.origins.contains(origin))
    {
        connection.execute_cached(
            "DELETE FROM instance_origins WHERE instance_id = ?1 AND origin = ?2",
            params![id, origin],
        )?;
    }
    for known in after
        .identities
        .iter()
        .filter(|known| !before.identities.contains(known))
    {
        connection.execute_cached(
            "DELETE FROM import_identities
             WHERE origin = ?1 AND system = ?2 AND external_id = ?3 AND instance_id = ?4",
            params![known.origin, known.system, known.external_id, id],
        )?;
    }
    connection.execute_cached(
        "DELETE FROM source_records WHERE instance_id = ?1",
        params![id],
    )?;
    if let Some(format) = before.source_record {
        connection.execute_cached(
            "INSERT INTO source_records (instance_id, format, record)
             SELECT ?2, ?3, source_before FROM import_batch_rows
             WHERE batch_id = ?1 AND instance_id = ?2 AND entity_kind = 3 AND entity_id = ?2
               AND source_before IS NOT NULL",
            params![batch.0, id, format.code()],
        )?;
    }
    connection.execute_cached(
        "DELETE FROM original_records WHERE instance_id = ?1",
        params![id],
    )?;
    if let Some(original) = &before.original_record {
        connection.execute_cached(
            "INSERT INTO original_records (instance_id, original, declared, decoded, family,
                                           origin, serialization)
             SELECT ?2, original_before, ?3, ?4, ?5, ?6, ?7 FROM import_batch_rows
             WHERE batch_id = ?1 AND instance_id = ?2 AND entity_kind = 3 AND entity_id = ?2
               AND original_before IS NOT NULL",
            params![
                batch.0,
                id,
                original.declared,
                original.decoded,
                original.family,
                original.origin,
                original.serialization
            ],
        )?;
    }
    Ok(())
}

/// Takes away the ties a recipe made between records that were there and the keys of its
/// source, with what it kept of their rows (item 21).
fn untie(connection: &Connection, batch: BatchId, record: &Record) -> Result<(), StoreError> {
    // The rows the pages of this import kept, by their activity.
    const OF_BATCH: &str = "SELECT s.origin, s.external_id FROM import_source_rows s
         JOIN import_activities a ON a.id = s.activity_id
         JOIN import_batches i ON i.staged = a.batch AND i.selection = a.selection
         WHERE i.batch_id = ?1 AND s.instance_id = ?2";
    if record.tied.is_empty() {
        return Ok(());
    }
    for block in &record.tied {
        let sql = match block.entity {
            EntityKind::Instance => format!(
                "DELETE FROM import_identities
                 WHERE instance_id = ?3 AND system = ?4 AND (origin, external_id) IN ({OF_BATCH})"
            ),
            EntityKind::Item => format!(
                "DELETE FROM item_origins
                 WHERE item_id = ?3 AND system = ?4 AND (origin, external_id) IN ({OF_BATCH})"
            ),
            EntityKind::Hub | EntityKind::Work => continue,
        };
        connection.execute_cached(&sql, params![batch.0, record.instance.0, block.id, SYSTEM])?;
    }
    connection.execute_cached(
        "DELETE FROM import_source_rows WHERE instance_id = ?2 AND activity_id IN (
             SELECT a.id FROM import_activities a
             JOIN import_batches i ON i.staged = a.batch AND i.selection = a.selection
             WHERE i.batch_id = ?1)",
        params![batch.0, record.instance.0],
    )?;
    Ok(())
}
