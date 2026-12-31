// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the merge of two Works or of two Hubs (docs/specs/catalog/record-merge.md, item
//! 26).

use elzevir_app::catalog::CatalogOutput;
use elzevir_app::entity_image::HubImage;
use elzevir_app::record_bin::Unfit;
use elzevir_app::record_merge::{
    HubManifest, ListPlaces, RelatedBy, Standing, Unmerged, WorkManifest,
};
use elzevir_app::undo::{WorkPart, work_parts};
use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, params};

use super::titles::{hub, relate, show_hub, work, write_hub};
use super::undo::{Merge, above, add, close, free, name_absorbed, renamed_since, whereabouts};
use super::{Checked, each, standing};
use crate::cached::CachedStatements;
use crate::record_bin::{bring_back, entity, hub_now, work_now, write_work};
use crate::statements::{changed, current_version};
use crate::work_move::set_hub;
use crate::{StoreError, WriteTx};

/// The undoing of a merge of Works.
pub(super) fn works(tx: &WriteTx<'_>, merge: &Merge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let manifest: WorkManifest = merge.manifest()?;
    let (kept, absorbed) = (WorkId(merge.kept.id), WorkId(merge.absorbed.id));
    free(work_standing(connection, kept, &manifest)?)?;
    let WorkManifest {
        before,
        after,
        instances,
        related,
        named,
        lists,
        reading_entries,
        ..
    } = manifest;
    close(tx, merge.batch)?;
    let restored = bring_back(tx, merge.deletion)?;
    let mut unfit = restored.unfit.clone();
    for entry in reading_entries {
        connection
            .execute_cached(
                "UPDATE course_entries SET work_id = ?2 WHERE id = ?3 AND work_id = ?1",
                params![kept.0, absorbed.0, entry],
            )
            .map_err(StoreError::from)?;
    }
    for instance in instances {
        connection
            .execute_cached(
                "UPDATE instances SET work_id = ?2 WHERE id = ?3 AND work_id = ?1",
                params![kept.0, absorbed.0, instance.0],
            )
            .map_err(StoreError::from)?;
    }
    if before.hub != after.hub {
        let back = match before.hub {
            Some(was) => {
                let stands = standing(connection, hub(was))?;
                if current_version(connection, stands)?.is_none() {
                    add(&mut unfit, vec![Unfit::HubMissing(was)]);
                }
                current_version(connection, stands)?.map(|_| HubId(stands.id))
            }
            None => None,
        };
        set_hub(connection, kept, back)?;
    }
    let parts = work_parts(&before, &after);
    add(
        &mut unfit,
        write_work(connection, &before, &parts, merge.deletion)?,
    );
    let mut named = name_absorbed(tx, &named)?;
    for RelatedBy {
        work: by, before, ..
    } in related
    {
        if current_version(connection, work(by))?.is_some() {
            relate(tx, by, &before)?;
            if !named.contains(&work(by)) {
                named.push(work(by));
            }
        }
    }
    out_of_family(connection, &lists)?;
    changed(tx, work(kept))?;
    changed(tx, work(absorbed))?;

    let now = work_now(connection, absorbed)?;
    Ok(CatalogOutput::Unmerged(Unmerged {
        batch: merge.batch,
        kept: merge.kept,
        absorbed: merge.absorbed,
        above: now.hub.map(hub),
        moved: each(
            EntityKind::Instance,
            crate::editing::instances_of(connection, absorbed)?
                .into_iter()
                .map(|instance| instance.0),
        ),
        restored: above(&restored, merge.absorbed),
        named,
        unfit,
    }))
}

/// Everything that stands in the way of undoing a merge of Works.
fn work_standing(
    connection: &Connection,
    kept: WorkId,
    manifest: &WorkManifest,
) -> Result<Vec<Standing>, StoreError> {
    let mut found = Vec::new();
    let now = work_now(connection, kept)?;
    let merged = work_parts(&manifest.before, &manifest.after);
    let parts: Vec<WorkPart> = work_parts(&manifest.after, &now)
        .into_iter()
        .filter(|part| merged.contains(part))
        .collect();
    if !parts.is_empty() {
        found.push(Standing::WorkChanged(parts));
    }
    if manifest.before.hub != manifest.after.hub
        && now.hub != standing_hub(connection, manifest.after.hub)?
    {
        found.push(Standing::HubChanged);
    }
    for instance in &manifest.instances {
        let instance = entity(EntityKind::Instance, instance.0);
        found.extend(whereabouts(connection, instance, kept.0)?);
    }
    for by in &manifest.related {
        if current_version(connection, work(by.work))?.is_some()
            && work_now(connection, by.work)?.relations != by.after
        {
            found.push(Standing::Named(work(by.work)));
        }
    }
    renamed_since(connection, &manifest.named, &mut found)?;
    Ok(found)
}

/// `was`, or the Hub it went into since.
fn standing_hub(connection: &Connection, was: Option<HubId>) -> Result<Option<HubId>, StoreError> {
    was.map(|was| Ok(HubId(standing(connection, hub(was))?.id)))
        .transpose()
}

/// Takes the kept family out of the lists it entered with the merge, and puts back the
/// places the kept Work left.
fn out_of_family(connection: &Connection, lists: &ListPlaces) -> Result<(), StoreError> {
    for list in &lists.entered {
        connection.execute_cached(
            "DELETE FROM saved_list_families WHERE list_id = ?1 AND head = ?2",
            params![list, lists.family],
        )?;
    }
    for place in &lists.left {
        // A list that was removed since has no place to give.
        connection.execute_cached(
            "INSERT OR IGNORE INTO saved_list_families (list_id, head, added)
             SELECT id, ?2, ?3 FROM saved_lists WHERE id = ?1",
            params![place.list, place.family, place.added],
        )?;
    }
    Ok(())
}

/// The undoing of a merge of Hubs.
pub(super) fn hubs(tx: &WriteTx<'_>, merge: &Merge) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let manifest: HubManifest = merge.manifest()?;
    let (kept, absorbed) = (HubId(merge.kept.id), HubId(merge.absorbed.id));
    free(hub_standing(connection, kept, &manifest)?)?;
    close(tx, merge.batch)?;
    let restored = bring_back(tx, merge.deletion)?;
    for id in &manifest.works {
        connection
            .execute_cached(
                "UPDATE works SET hub_id = ?2 WHERE id = ?3 AND hub_id = ?1",
                params![kept.0, absorbed.0, id.0],
            )
            .map_err(StoreError::from)?;
    }
    let now = hub_now(connection, kept)?;
    write_hub(connection, &hub_back(&manifest, now))?;
    let named = name_absorbed(tx, &manifest.named)?;
    out_of_family(connection, &manifest.lists)?;
    show_hub(tx, kept)?;
    show_hub(tx, absorbed)?;
    let moved: Vec<EntityRef> = manifest
        .works
        .iter()
        .filter(|id| matches!(current_version(connection, work(**id)), Ok(Some(_))))
        .map(|id| work(*id))
        .collect();
    Ok(CatalogOutput::Unmerged(Unmerged {
        batch: merge.batch,
        kept: merge.kept,
        absorbed: merge.absorbed,
        above: None,
        moved,
        restored: above(&restored, merge.absorbed),
        named,
        unfit: restored.unfit,
    }))
}

/// The kept Hub as it goes back: only what the merge changed.
fn hub_back(manifest: &HubManifest, mut now: HubImage) -> HubImage {
    let (before, after) = (&manifest.before, &manifest.after);
    if (&before.title, before.nonsort) != (&after.title, after.nonsort) {
        now.title.clone_from(&before.title);
        now.nonsort = before.nonsort;
    }
    if before.description != after.description {
        now.description.clone_from(&before.description);
    }
    now
}

/// Everything that stands in the way of undoing a merge of Hubs.
fn hub_standing(
    connection: &Connection,
    kept: HubId,
    manifest: &HubManifest,
) -> Result<Vec<Standing>, StoreError> {
    let mut found = Vec::new();
    let (before, after) = (&manifest.before, &manifest.after);
    let now = hub_now(connection, kept)?;
    if (before.title != after.title && now.title != after.title)
        || (before.description != after.description && now.description != after.description)
    {
        found.push(Standing::HubEdited);
    }
    for id in &manifest.works {
        found.extend(whereabouts(connection, work(*id), kept.0)?);
    }
    renamed_since(connection, &manifest.named, &mut found)?;
    Ok(found)
}
