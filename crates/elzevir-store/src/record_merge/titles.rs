// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.merge_works` and `catalog.merge_hubs`: two Works of the same work, or two Hubs,
//! become one (docs/specs/catalog/record-merge.md, section 7).

use elzevir_app::block_deletion::EmptiedAbove;
use elzevir_app::catalog::{CatalogOutput, NewWorkRelation, WorkChange};
use elzevir_app::entity_image::HubImage;
use elzevir_app::listing::{FamilyHead, filing_key, sort_key};
use elzevir_app::record_merge::{
    FORMAT, HubManifest, HubMerge, LeftPlace, ListPlaces, MergeRefusal, Merged, RelatedBy,
    WorkManifest, WorkMerge, hub_union, relations_renamed, work_union,
};
use elzevir_app::undo::work_parts;
use elzevir_domain::catalog::{HubId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, params};

use super::moving::numbers;
use super::{
    Checked, as_read, each, keep_manifest, name_kept, naming, open_batch, register, stopped,
};
use crate::cached::CachedStatements;
use crate::courses::lists::{Of, repoint};
use crate::editing::apply_work_change;
use crate::instance_deletion::named_by;
use crate::instance_move::{relating, take_hub, take_works};
use crate::interlibrary::not_ours;
use crate::record_bin::{entity, hub_now, work_now, write_work};
use crate::statements::{changed, store_description};
use crate::{StoreError, WriteTx};

pub(super) const fn work(id: WorkId) -> EntityRef {
    entity(EntityKind::Work, id.0)
}

pub(super) const fn hub(id: HubId) -> EntityRef {
    entity(EntityKind::Hub, id.0)
}

/// `catalog.merge_works` (items 20 to 22).
pub(crate) fn merge_works(tx: &WriteTx<'_>, merge: &WorkMerge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let (kept, absorbed) = (merge.kept.id, merge.absorbed.id);
    if kept == absorbed {
        return Err(stopped(MergeRefusal::Same));
    }
    for read in [merge.kept, merge.absorbed] {
        as_read(connection, read.entity(), read.version)?;
    }
    for (one, other) in [(kept, absorbed), (absorbed, kept)] {
        // Whether anything but the others names it is whether `one` does.
        let not_one = |by: EntityRef| by != work(one);
        if relating(connection, other, &not_one)?.is_some() {
            return Err(stopped(MergeRefusal::Related));
        }
    }
    if not_ours(connection, work(kept))? || not_ours(connection, work(absorbed))? {
        return Err(stopped(MergeRefusal::OfPartner));
    }
    let before = work_now(connection, kept)?;
    let gone = work_now(connection, absorbed)?;
    let merged = work_union(&before, &gone, &merge.decisions).map_err(stopped)?;

    let batch = open_batch(tx, work(kept), work(absorbed))?;
    let parts = work_parts(&before, &merged);
    write_work(connection, &merged, &parts, tx.audit_seq())?;
    set_hub(connection, kept, merged.hub)?;
    let instances = numbers(
        connection,
        "UPDATE instances SET work_id = ?2 WHERE work_id = ?1 RETURNING id",
        params![absorbed.0, kept.0],
    )?;
    // The requests for any edition follow the editions (any-edition.md, item 10).
    connection
        .execute_cached(
            "UPDATE hold_requests SET work_id = ?2 WHERE work_id = ?1",
            params![absorbed.0, kept.0],
        )
        .map_err(StoreError::from)?;
    let reading_entries =
        repoint(connection, &Of::Work(absorbed.0), kept.0).map_err(StoreError::from)?;
    let related = relate_to_kept(tx, kept, absorbed)?;
    let named = name_kept(tx, work(kept), work(absorbed))?;
    let emptied = left_empty(
        connection,
        [before.hub, gone.hub],
        merged.hub,
        absorbed,
        merge.emptied,
    )?;
    let family = |id, hub: Option<HubId>| hub.map_or(FamilyHead::Work(id), FamilyHead::Hub);
    let stays = family(kept, merged.hub);
    let mut goes = vec![FamilyHead::Work(absorbed)];
    // A Work in a Hub is in a list by the Hub, so one that joins a Hub takes its places there.
    goes.extend(before.hub.is_none().then_some(FamilyHead::Work(kept)));
    goes.extend(emptied.map(FamilyHead::Hub));
    let lists = into_family(connection, stays, &goes, Some(FamilyHead::Work(kept)))?;
    register(tx, batch, work(kept), work(absorbed), None)?;
    take_works(tx, &[absorbed])?;
    if let Some(emptied) = emptied {
        take_hub(tx, emptied)?;
    }
    changed(tx, work(kept))?;

    let manifest = WorkManifest {
        format: FORMAT,
        after: work_now(connection, kept)?,
        before,
        instances: instances.iter().copied().map(InstanceId).collect(),
        related,
        named,
        lists,
        reading_entries,
    };
    keep_manifest(connection, batch, &manifest)?;
    let related = manifest.related.iter().map(|by| work(by.work));
    Ok(CatalogOutput::Merged(Merged {
        entry: tx.audit_seq(),
        batch,
        kept: work(kept),
        absorbed: work(absorbed),
        above: gone.hub.map(hub),
        moved: each(EntityKind::Instance, instances),
        holds: 0,
        emptied: emptied.map(hub).into_iter().collect(),
        named: related
            .chain(manifest.named.iter().map(|named| named.subject))
            .collect(),
    }))
}

pub(super) fn set_hub(
    connection: &Connection,
    work: WorkId,
    hub: Option<HubId>,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE works SET hub_id = ?2 WHERE id = ?1 AND hub_id IS NOT ?2",
        params![work.0, hub.map(|hub| hub.0)],
    )?;
    Ok(())
}

/// Every Work whose relations name the absorbed one relates to the kept one (item 21).
fn relate_to_kept(tx: &WriteTx<'_>, kept: WorkId, absorbed: WorkId) -> Checked<Vec<RelatedBy>> {
    let connection = tx.connection();
    let relating = numbers(
        connection,
        "SELECT DISTINCT work_id FROM work_relations WHERE related_work_id = ?1",
        params![absorbed.0],
    )?;
    let mut related = Vec::with_capacity(relating.len());
    for by in relating.into_iter().map(WorkId) {
        let before = work_now(connection, by)?.relations;
        let after = relations_renamed(&before, absorbed, kept);
        relate(tx, by, &after)?;
        related.push(RelatedBy {
            work: by,
            before,
            after,
        });
    }
    Ok(related)
}

/// Gives `work` these relations, and a new version.
pub(super) fn relate(tx: &WriteTx<'_>, id: WorkId, relations: &[NewWorkRelation]) -> Checked<()> {
    apply_work_change(
        tx.connection(),
        id,
        &WorkChange::Relations(relations.to_vec()),
    )?;
    changed(tx, work(id))?;
    Ok(())
}

/// The Hub of one of the two Works that has no Work now, when the person said it goes (item
/// 22).
fn left_empty(
    connection: &Connection,
    hubs: [Option<HubId>; 2],
    stays: Option<HubId>,
    absorbed: WorkId,
    answer: Option<EmptiedAbove>,
) -> Checked<Option<HubId>> {
    // They were in at most one other than the Hub that stays.
    let Some(left) = hubs.into_iter().flatten().find(|hub| Some(*hub) != stays) else {
        return Ok(None);
    };
    // The absorbed one is still there.
    let mut others = connection
        .prepare_cached("SELECT 1 FROM works WHERE hub_id = ?1 AND id <> ?2")
        .map_err(StoreError::from)?;
    if others
        .exists(params![left.0, absorbed.0])
        .map_err(StoreError::from)?
    {
        return Ok(None);
    }
    let Some(answer) = answer else {
        return Err(stopped(MergeRefusal::Emptied(hub(left))));
    };
    if !answer.takes_hub() {
        return Ok(None);
    }
    let goes = |by: EntityRef| by == hub(left) || by == work(absorbed);
    if let Some(by) = named_by(connection, hub(left), &goes)? {
        let by = crate::block_deletion::neighbor(connection, by)?;
        return Err(stopped(MergeRefusal::EmptiedKept(by)));
    }
    Ok(Some(left))
}

/// Puts the family that stays in every list where one of `goes` was, once (item 21). `own`
/// is the family of the kept Work alone, which leaves its places when it is in another.
fn into_family(
    connection: &Connection,
    stays: FamilyHead,
    goes: &[FamilyHead],
    own: Option<FamilyHead>,
) -> Result<ListPlaces, StoreError> {
    let family = stays.name();
    let mut entered = Vec::new();
    for head in goes.iter().filter(|head| **head != stays) {
        entered.extend(
            connection
                .prepare_cached(
                    "INSERT OR IGNORE INTO saved_list_families (list_id, head, added)
                     SELECT list_id, ?2, added FROM saved_list_families WHERE head = ?1
                     RETURNING list_id",
                )?
                .query_map(params![head.name(), family], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<i64>>>()?,
        );
    }
    entered.sort_unstable();
    let mut left = Vec::new();
    if let Some(own) = own.filter(|own| *own != stays && goes.contains(own)) {
        left = connection
            .prepare_cached(
                "DELETE FROM saved_list_families WHERE head = ?1 RETURNING list_id, added",
            )?
            .query_map(params![own.name()], |row| {
                Ok(LeftPlace {
                    list: row.get(0)?,
                    family: own.name(),
                    added: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        left.sort_unstable_by_key(|place| place.list);
    }
    Ok(ListPlaces {
        family,
        entered,
        left,
    })
}

/// `catalog.merge_hubs` (item 23).
pub(crate) fn merge_hubs(tx: &WriteTx<'_>, merge: &HubMerge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let (kept, absorbed) = (merge.kept.id, merge.absorbed.id);
    if kept == absorbed {
        return Err(stopped(MergeRefusal::Same));
    }
    for read in [merge.kept, merge.absorbed] {
        as_read(connection, read.entity(), read.version)?;
    }
    if naming(connection, hub(absorbed))?.contains(&hub(kept))
        || naming(connection, hub(kept))?.contains(&hub(absorbed))
    {
        return Err(stopped(MergeRefusal::Related));
    }
    let before = hub_now(connection, kept)?;
    let gone = hub_now(connection, absorbed)?;
    let merged = hub_union(&before, &gone, merge.title).map_err(stopped)?;

    let batch = open_batch(tx, hub(kept), hub(absorbed))?;
    write_hub(connection, &merged)?;
    let works = numbers(
        connection,
        "UPDATE works SET hub_id = ?2 WHERE hub_id = ?1 RETURNING id",
        params![absorbed.0, kept.0],
    )?;
    let named = name_kept(tx, hub(kept), hub(absorbed))?;
    let lists = into_family(
        connection,
        FamilyHead::Hub(kept),
        &[FamilyHead::Hub(absorbed)],
        None,
    )?;
    register(tx, batch, hub(kept), hub(absorbed), None)?;
    take_hub(tx, absorbed)?;
    show_hub(tx, kept)?;

    let manifest = HubManifest {
        format: FORMAT,
        after: hub_now(connection, kept)?,
        before,
        works: works.iter().copied().map(WorkId).collect(),
        named,
        lists,
    };
    keep_manifest(connection, batch, &manifest)?;
    Ok(CatalogOutput::Merged(Merged {
        entry: tx.audit_seq(),
        batch,
        kept: hub(kept),
        absorbed: hub(absorbed),
        above: None,
        moved: each(EntityKind::Work, works),
        holds: 0,
        emptied: Vec::new(),
        named: manifest.named.iter().map(|named| named.subject).collect(),
    }))
}

/// Writes the title and the description of `image`, which the kept Hub has now.
pub(super) fn write_hub(connection: &Connection, image: &HubImage) -> Checked<()> {
    connection
        .execute_cached(
            "UPDATE hubs SET title = ?2, nonsort = ?3, sort_key = ?4, title_key = ?5
             WHERE id = ?1",
            params![
                image.id.0,
                image.title,
                image.nonsort,
                filing_key::<&str>(&image.title, image.nonsort, &[]),
                sort_key(&image.title)
            ],
        )
        .map_err(StoreError::from)?;
    store_description(connection, hub(image.id), &image.description)
}

/// Raises the version of a Hub and of what shows it: its Works and their Instances.
pub(super) fn show_hub(tx: &WriteTx<'_>, id: HubId) -> Result<(), StoreError> {
    changed(tx, hub(id))?;
    let works = numbers(
        tx.connection(),
        "SELECT id FROM works WHERE hub_id = ?1",
        params![id.0],
    )?;
    for id in works {
        changed(tx, work(WorkId(id)))?;
    }
    Ok(())
}
