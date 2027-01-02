// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.restore`: an entity of the bin back in the catalog, under the same number
//! (docs/specs/catalog/record-bin.md, items 11 to 18). Koha: `Koha::Old::Biblio::restore`
//! and `Koha::Old::Item::restore`.

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal, NewWorkRelation};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::entity_image::{
    CourseRuleImage, EntityImage, HubImage, ImageError, ImportActivity, InstanceImage, ItemImage,
    Named, SavedPlace, WorkImage,
};
use elzevir_app::listing::{filing_key, sort_key};
use elzevir_app::record_bin::{
    MissingLink, MissingPlace, Restore, RestoreDeletion, RestoreRefusal, Restored, RestoredItems,
    Unfit,
};
use elzevir_domain::catalog::{
    BranchId, CollectionId, HubId, InstanceId, ItemId, PolicyId, SublocationId, Vocabulary, WorkId,
};
use elzevir_domain::course_rule::CourseChange;
use elzevir_domain::shelf_rule::Standing;
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use super::described;
use super::fitting::{self, Registry, Unfits};
use super::{entity, table};
use crate::cached::CachedStatements;
use crate::catalog::{
    exists, insert_identifiers, insert_links, insert_notes, link_languages, link_relations,
    optional_term, record_changed, refused, reindex,
};
use crate::courses::lists::{Of, point_back};
use crate::shelf_rules::note_passing;
use crate::statements::store_description;
use crate::{CommandFailed, StoreError, WriteTx};
use crate::{edition_contributions, edition_places};

pub(super) type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: impl Into<StoreError>) -> CommandFailed<WriteRefusal> {
    error.into().into()
}

pub(super) fn stopped(refusal: RestoreRefusal) -> CommandFailed<WriteRefusal> {
    refused(CatalogRefusal::Restore(refusal))
}

/// An image out of the bin, with the deletion that put it there.
struct Kept {
    image: EntityImage,
    /// The audit entry of the deletion.
    since: i64,
    /// Whether it was put together from its columns (item 63).
    described: bool,
}

/// What a restoration brought back so far.
#[derive(Default)]
pub(super) struct Progress {
    pub(super) restored: Restored,
    pub(super) unfits: Unfits,
    /// The links of what came back to other entities. They are written last: the other may
    /// be coming back too (item 36).
    links: Vec<Links>,
    /// The Instances whose image is from before the model read the linking entries of a
    /// record (item 13a). They are read after the links, which write descriptions whole.
    entries_unread: Vec<InstanceId>,
}

/// The relations and the statements of an entity that came back, each of which may name
/// another one.
struct Links {
    subject: EntityRef,
    description: Description,
    relations: Vec<NewWorkRelation>,
}

impl Progress {
    /// Keeps the links of `subject` to be written by [`Progress::finish`].
    fn link(&mut self, subject: EntityRef, was: &Description, relations: &[NewWorkRelation]) {
        self.links.push(Links {
            subject,
            description: was.clone(),
            relations: relations.to_vec(),
        });
    }

    /// Writes the links that still fit, now that everything is back, and answers.
    fn finish(mut self, connection: &Connection) -> Checked<Restored> {
        for links in &self.links {
            let relations = fitting::relations(
                connection,
                WorkId(links.subject.id),
                &links.relations,
                &mut self.unfits,
            )?;
            link_relations(connection, links.subject.id, &relations)?;
            let description = fitting::description(
                connection,
                links.subject.entity,
                &links.description,
                &mut self.unfits,
            )?;
            store_description(connection, links.subject, &description)?;
        }
        for instance in &self.entries_unread {
            crate::linking_entries::of_restored(connection, instance.0)?;
        }
        self.restored.unfit = self.unfits.into_vec();
        Ok(self.restored)
    }
}

/// `catalog.restore`.
pub(crate) fn restore(tx: &WriteTx<'_>, command: &Restore) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let mut progress = Progress::default();
    let subject = command.entity;
    if let Some(deletion) = taken_by(connection, subject)?
        && let Some(refusal) = crate::record_merge::merged_away(connection, deletion)?
    {
        return Err(stopped(refusal));
    }
    if subject.entity == EntityKind::Instance && described::is_described(connection, subject)? {
        let instance = InstanceId(subject.id);
        let items = match &command.items {
            RestoredItems::SameDeletion => described::items_with(connection, instance)?,
            RestoredItems::These(items) => items.clone(),
            RestoredItems::None => Vec::new(),
        };
        described::restore_instance(tx, instance, &mut progress)?;
        restore_chosen(connection, instance, items, &mut progress)?;
        return Ok(CatalogOutput::Restored(progress.finish(connection)?));
    }
    let Kept {
        image,
        since,
        described,
    } = kept(connection, subject)?;
    match image {
        EntityImage::Hub(hub) => restore_hub(connection, &hub, &mut progress)?,
        EntityImage::Work(work) => restore_work(connection, &work, since, &mut progress)?,
        EntityImage::Instance(instance) => {
            restore_instance(tx, &instance, since, &mut progress)?;
            restore_items(
                connection,
                (instance.id, since),
                &command.items,
                &mut progress,
            )?;
        }
        EntityImage::Item(mut item) => {
            item.instance = standing(connection, item.instance)?;
            if !in_catalog(connection, item.instance)? {
                return Err(stopped(RestoreRefusal::InstanceMissing(item.instance)));
            }
            restore_item(connection, &item, since, &mut progress)?
                .map_err(|missing| stopped(RestoreRefusal::PlaceMissing(missing)))?;
            if described {
                progress.unfits.add(Unfit::FromDescription(subject));
            }
            changed(tx, &mut progress, item.instance)?;
        }
    }
    Ok(CatalogOutput::Restored(progress.finish(connection)?))
}

/// The audit entry of the command that put `subject` in the bin.
fn taken_by(connection: &Connection, subject: EntityRef) -> Result<Option<i64>, StoreError> {
    Ok(connection
        .query_row_cached(
            &format!(
                "SELECT audit_seq FROM {} WHERE id = ?1",
                table(subject.entity)
            ),
            params![subject.id],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// The record an Item of `instance` comes back to: another, if it was merged since
/// (record-merge.md, item 5).
fn standing(connection: &Connection, instance: InstanceId) -> Result<InstanceId, StoreError> {
    let stands =
        crate::record_merge::standing(connection, entity(EntityKind::Instance, instance.0))?;
    Ok(InstanceId(stands.id))
}

fn in_catalog(connection: &Connection, instance: InstanceId) -> Result<bool, StoreError> {
    exists(
        connection,
        "SELECT 1 FROM instances WHERE id = ?1",
        instance.0,
    )
}

/// Raises the version of a record that was in the catalog and has an Item back, once.
fn changed(
    tx: &WriteTx<'_>,
    progress: &mut Progress,
    record: InstanceId,
) -> Result<(), StoreError> {
    let restored = &mut progress.restored;
    if !restored.instances.contains(&record) && !restored.records.contains(&record) {
        restored.records.push(record);
        record_changed(tx, record)?;
    }
    Ok(())
}

/// `catalog.restore_deletion`: whatever one command deleted and is still in the bin, from
/// the Hubs to the Items (item 36).
pub(crate) fn restore_deletion(
    tx: &WriteTx<'_>,
    command: RestoreDeletion,
) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let deletion = command.deletion;
    let gone = in_bin(connection, deletion)?;
    if gone.is_empty() {
        return Err(stopped(RestoreRefusal::DeletionGone(deletion)));
    }
    if !command.records && gone.iter().any(|gone| gone.entity != EntityKind::Item) {
        return Err(stopped(RestoreRefusal::DeletionOfRecords(deletion)));
    }
    if let Some(refusal) = crate::record_merge::merged_away(connection, deletion)? {
        return Err(stopped(refusal));
    }
    Ok(CatalogOutput::Restored(all_back(tx, gone)?))
}

/// Brings back what the command of audit entry `deletion` put in the bin, for the undoing of
/// a merge.
pub(crate) fn bring_back(tx: &WriteTx<'_>, deletion: i64) -> Checked<Restored> {
    all_back(tx, in_bin(tx.connection(), deletion)?)
}

fn all_back(tx: &WriteTx<'_>, gone: Vec<EntityRef>) -> Checked<Restored> {
    let connection = tx.connection();
    let mut progress = Progress::default();
    for subject in gone {
        // One above it that came back earlier in this loop may have brought it along.
        let Some(Kept { image, since, .. }) = still_kept(connection, subject)? else {
            continue;
        };
        match image {
            EntityImage::Hub(hub) => restore_hub(connection, &hub, &mut progress)?,
            EntityImage::Work(work) => restore_work(connection, &work, since, &mut progress)?,
            EntityImage::Instance(instance) => {
                restore_instance(tx, &instance, since, &mut progress)?;
            }
            EntityImage::Item(mut item) => {
                item.instance = standing(connection, item.instance)?;
                let back = restore_item_if_fits(connection, &item, since, &mut progress)?;
                if back {
                    changed(tx, &mut progress, item.instance)?;
                }
            }
        }
    }
    progress.finish(connection)
}

/// What of `deletion` is in the bin with an image, from the Hubs to the Items.
pub(super) fn in_bin(connection: &Connection, deletion: i64) -> Result<Vec<EntityRef>, StoreError> {
    let mut found = Vec::new();
    for kind in [
        EntityKind::Hub,
        EntityKind::Work,
        EntityKind::Instance,
        EntityKind::Item,
    ] {
        let mut query = connection.prepare(&format!(
            "SELECT id FROM {} WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL
             ORDER BY id",
            table(kind)
        ))?;
        let ids = query.query_map(params![deletion], |row| row.get(0))?;
        for id in ids {
            found.push(entity(kind, id?));
        }
    }
    Ok(found)
}

/// The image of `subject`, or `None` when it is not in the bin any more.
fn still_kept(connection: &Connection, subject: EntityRef) -> Checked<Option<Kept>> {
    match kept(connection, subject) {
        Ok(kept) => Ok(Some(kept)),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Restore(
            RestoreRefusal::NotInBin(_),
        )))) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The image of `entity` in the bin, or why there is none to restore (item 16).
fn kept(connection: &Connection, entity: EntityRef) -> Checked<Kept> {
    let found: Option<(Option<String>, Option<i64>, bool)> = connection
        .query_row(
            &format!(
                "SELECT image, audit_seq, purged_at IS NOT NULL FROM {} WHERE id = ?1",
                table(entity.entity)
            ),
            params![entity.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(storage)?;
    let refusal = match found {
        None | Some((_, _, true)) => RestoreRefusal::NotInBin(entity),
        Some((Some(image), Some(since), false)) => match EntityImage::decode(&image) {
            Ok(image) if image.entity() == entity => {
                return Ok(Kept {
                    image,
                    since,
                    described: false,
                });
            }
            Ok(_) => return Err(damaged(entity, "it is the image of another entity")),
            Err(ImageError::Newer { found }) => RestoreRefusal::NewerImage {
                entity,
                format: found,
            },
            Err(error @ ImageError::Damaged(_)) => return Err(damaged(entity, &error)),
        },
        Some(_) if entity.entity == EntityKind::Item => {
            match described::item(connection, ItemId(entity.id))? {
                Some((item, since)) => {
                    return Ok(Kept {
                        image: EntityImage::Item(Box::new(item)),
                        since,
                        described: true,
                    });
                }
                None => RestoreRefusal::NotInBin(entity),
            }
        }
        // Only a Hub that became a series is kept without an image after the bin began, and
        // there is nothing of it to bring back; a Work never is, and an Instance does not
        // come this way.
        Some(_) => RestoreRefusal::NotInBin(entity),
    };
    Err(stopped(refusal))
}

/// The image of the entity is there and does not read: the database is damaged.
fn damaged(entity: EntityRef, why: impl std::fmt::Display) -> CommandFailed<WriteRefusal> {
    storage(StoreError::Serialize(format!(
        "image of {:?} {}: {why}",
        entity.entity, entity.id
    )))
}

/// Puts family `head` back in the saved lists that still have their name.
pub(super) fn rejoin_saved_lists(
    connection: &Connection,
    head: &str,
    places: &[SavedPlace],
    unfits: &mut Unfits,
) -> Result<(), StoreError> {
    for place in places {
        let joined = connection.execute_cached(
            "INSERT INTO saved_list_families (list_id, head, added)
             SELECT id, ?2, ?3 FROM saved_lists WHERE name = ?1",
            params![place.list, head, place.added],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::List);
        }
    }
    Ok(())
}

pub(super) fn leave_bin(connection: &Connection, entity: EntityRef) -> Result<(), StoreError> {
    connection.execute(
        &format!("DELETE FROM {} WHERE id = ?1", table(entity.entity)),
        params![entity.id],
    )?;
    Ok(())
}

fn restore_hub(connection: &Connection, hub: &HubImage, progress: &mut Progress) -> Checked<()> {
    connection
        .execute_cached(
            "INSERT INTO hubs (id, title, row_version, nonsort, sort_key, title_key)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                hub.id.0,
                hub.title,
                hub.row_version + 1,
                hub.nonsort,
                filing_key::<&str>(&hub.title, hub.nonsort, &[]),
                sort_key(&hub.title)
            ],
        )
        .map_err(storage)?;
    let subject = entity(EntityKind::Hub, hub.id.0);
    progress.link(subject, &hub.description, &[]);
    rejoin_saved_lists(
        connection,
        &format!("h{}", hub.id.0),
        &hub.saved_lists,
        &mut progress.unfits,
    )?;
    leave_bin(connection, subject)?;
    progress.restored.hubs.push(hub.id);
    Ok(())
}

/// The Hub a Work goes back to, out of the bin when it is there; `None`, and an unfit, when it
/// is gone (moving.md, item 38).
pub(super) fn hub_again(
    connection: &Connection,
    hub: HubId,
    unfits: &mut Unfits,
) -> Checked<Option<HubId>> {
    let mut progress = Progress::default();
    let found = hub_of(connection, hub, &mut progress)?;
    for unfit in progress.finish(connection)?.unfit {
        unfits.add(unfit);
    }
    Ok(found)
}

/// The Hub of a Work that comes back: in the catalog, or back from the bin with it.
fn hub_of(connection: &Connection, hub: HubId, progress: &mut Progress) -> Checked<Option<HubId>> {
    // One that was merged since is the one that stayed (record-merge.md, item 25).
    let hub = HubId(crate::record_merge::standing(connection, entity(EntityKind::Hub, hub.0))?.id);
    if exists(connection, "SELECT 1 FROM hubs WHERE id = ?1", hub.0)? {
        return Ok(Some(hub));
    }
    if let Some(Kept {
        image: EntityImage::Hub(image),
        ..
    }) = still_kept(connection, entity(EntityKind::Hub, hub.0))?
    {
        restore_hub(connection, &image, progress)?;
        return Ok(Some(hub));
    }
    // It became a series, or was purged: the Work comes back without it (item 13).
    progress.unfits.add(Unfit::HubMissing(hub));
    Ok(None)
}

fn restore_work(
    connection: &Connection,
    work: &WorkImage,
    since: i64,
    progress: &mut Progress,
) -> Checked<()> {
    let id = work.id.0;
    let hub = match work.hub {
        Some(hub) => hub_of(connection, hub, progress)?,
        None => None,
    };
    let scheme = optional_term(
        connection,
        Vocabulary::ClassificationScheme,
        work.classification_scheme.as_deref(),
    )?;
    connection
        .execute_cached(
            "INSERT INTO works (id, title, hub_id, classification, classification_scheme,
                                summary, audience, sort_key, row_version, nonsort)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                id,
                work.title,
                hub.map(|hub| hub.0),
                work.classification,
                scheme,
                work.summary,
                work.audience,
                filing_key(&work.title, work.nonsort, &work.languages),
                work.row_version + 1,
                work.nonsort
            ],
        )
        .map_err(storage)?;
    link_languages(connection, id, &work.languages)?;
    name_contributors(connection, work, since, &mut progress.unfits)?;
    name_subjects(connection, work, since, &mut progress.unfits)?;
    let subject = entity(EntityKind::Work, id);
    progress.link(subject, &work.description, &work.relations);
    rejoin_saved_lists(
        connection,
        &format!("w{id}"),
        &work.saved_lists,
        &mut progress.unfits,
    )?;
    point_back(connection, &Of::Work(id), &work.reading_entries).map_err(StoreError::from)?;
    leave_bin(connection, subject)?;
    progress.restored.works.push(work.id);
    Ok(())
}

/// Links the contributions of `work` to the agents that stand for them.
pub(super) fn name_contributors(
    connection: &Connection,
    work: &WorkImage,
    since: i64,
    unfits: &mut Unfits,
) -> Checked<()> {
    let id = work.id.0;
    for (contribution, position) in work.contributions.iter().zip(0_i64..) {
        let agent = fitting::agent(connection, &contribution.agent, since, unfits)?;
        let role = optional_term(
            connection,
            Vocabulary::Relator,
            contribution.role.as_deref(),
        )?;
        connection
            .execute_cached(
                "INSERT INTO contributions (work_id, position, agent_id, role, is_primary,
                                            role_term)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    id,
                    position,
                    agent,
                    role,
                    contribution.primary,
                    contribution.role_term
                ],
            )
            .map_err(storage)?;
        insert_links(
            connection,
            "INSERT INTO contribution_identifiers (work_id, contribution, position, kind, value)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            id,
            position,
            &contribution.identifiers,
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// Links the contributors of the edition `instance` to the agents that stand for them
/// (authorities.md, item 96).
pub(super) fn name_edition_contributors(
    connection: &Connection,
    instance: &InstanceImage,
    since: i64,
    unfits: &mut Unfits,
) -> Checked<()> {
    for (contribution, position) in instance.contributions.iter().zip(0_i64..) {
        let agent = fitting::agent(connection, &contribution.agent, since, unfits)?;
        edition_contributions::insert(
            connection,
            (instance.id, position),
            agent,
            (
                contribution.role.as_deref(),
                contribution.role_term.as_deref(),
            ),
            &contribution.identifiers,
        )?;
    }
    Ok(())
}

/// Links the places of publication of the edition `instance` to the ones that stand for
/// them (authorities.md, item 101).
pub(super) fn name_edition_places(
    connection: &Connection,
    instance: &InstanceImage,
    since: i64,
    unfits: &mut Unfits,
) -> Checked<()> {
    for (place, position) in instance.places.iter().zip(0_i64..) {
        let subject = fitting::subject(connection, place, since, unfits)?;
        edition_places::insert(
            connection,
            (instance.id, position),
            subject,
            &place.identifiers,
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// Links the subjects of `work` to the ones that stand for them.
pub(super) fn name_subjects(
    connection: &Connection,
    work: &WorkImage,
    since: i64,
    unfits: &mut Unfits,
) -> Checked<()> {
    let id = work.id.0;
    for (named, position) in work.subjects.iter().zip(0_i64..) {
        let subject = fitting::subject(connection, named, since, unfits)?;
        connection
            .execute_cached(
                "INSERT INTO work_subjects (work_id, position, subject_id) VALUES (?1, ?2, ?3)",
                params![id, position, subject],
            )
            .map_err(storage)?;
        insert_links(
            connection,
            "INSERT INTO subject_identifiers (work_id, subject, position, kind, value)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            id,
            position,
            &named.identifiers,
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// The Work an Instance comes back to: another, if its own was merged since (record-merge.md,
/// item 25), and back from the bin when it is there (item 12).
pub(super) fn work_of(
    connection: &Connection,
    work: WorkId,
    progress: &mut Progress,
) -> Checked<WorkId> {
    let work =
        WorkId(crate::record_merge::standing(connection, entity(EntityKind::Work, work.0))?.id);
    if exists(connection, "SELECT 1 FROM works WHERE id = ?1", work.0)? {
        return Ok(work);
    }
    match still_kept(connection, entity(EntityKind::Work, work.0))? {
        Some(Kept {
            image: EntityImage::Work(image),
            since,
            ..
        }) => {
            restore_work(connection, &image, since, progress)?;
            Ok(work)
        }
        _ => Err(stopped(RestoreRefusal::WorkMissing(work))),
    }
}

fn restore_instance(
    tx: &WriteTx<'_>,
    instance: &InstanceImage,
    since: i64,
    progress: &mut Progress,
) -> Checked<()> {
    let connection = tx.connection();
    let id = instance.id.0;
    let work = work_of(connection, instance.work, progress)?;
    connection
        .execute_cached(
            "INSERT INTO instances (id, work_id, title, edition, place, publisher, date, extent,
                                    series, opac_hidden, row_version, nonsort)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                work.0,
                instance.title,
                instance.edition,
                instance.place,
                instance.publisher,
                instance.date,
                instance.extent,
                instance.series,
                instance.opac_hidden,
                instance.row_version + 1,
                instance.nonsort
            ],
        )
        .map_err(storage)?;
    insert_identifiers(connection, id, &instance.identifiers)?;
    insert_notes(connection, id, &instance.notes)?;
    name_edition_contributors(connection, instance, since, &mut progress.unfits)?;
    name_edition_places(connection, instance, since, &mut progress.unfits)?;
    let subject = entity(EntityKind::Instance, id);
    progress.link(subject, &instance.description, &[]);
    restore_origins(connection, instance)?;
    if !instance.linking_entries_read {
        progress.entries_unread.push(instance.id);
    }
    restore_covers(connection, instance)?;
    rejoin(connection, instance, &mut progress.unfits)?;
    // Its files go with it (`ON DELETE CASCADE`).
    leave_bin(connection, subject)?;
    reindex(tx, instance.id)?;
    progress.restored.instances.push(instance.id);
    Ok(())
}

/// Where the Instance came from: its keys, origins, external numbers and records.
fn restore_origins(connection: &Connection, instance: &InstanceImage) -> Result<(), StoreError> {
    let id = instance.id.0;
    for key in &instance.match_keys {
        connection.execute_cached(
            "INSERT INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, ?3)",
            params![key.rule.code(), key.key, id],
        )?;
    }
    for origin in &instance.origins {
        connection.execute_cached(
            "INSERT INTO instance_origins (instance_id, origin) VALUES (?1, ?2)",
            params![id, origin],
        )?;
    }
    for identity in &instance.identities {
        connection.execute_cached(
            "INSERT INTO import_identities (origin, entity, system, external_id, instance_id)
             VALUES (?1, 'instance', ?2, ?3, ?4)",
            params![identity.origin, identity.system, identity.external_id, id],
        )?;
    }
    for row in &instance.source_rows {
        connection.execute_cached(
            "INSERT INTO import_source_rows (origin, system, external_id, instance_id,
                                             activity_id, row_sha256, preserved)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                row.identity.origin,
                row.identity.system,
                row.identity.external_id,
                id,
                activity(connection, &row.activity)?,
                row.row_sha256,
                row.preserved
            ],
        )?;
    }
    if let Some(format) = instance.source_record {
        connection.execute_cached(
            "INSERT INTO source_records (instance_id, format, record)
             SELECT instance_id, ?2, content FROM deleted_instance_files
             WHERE instance_id = ?1 AND role = 'source' AND position = 0",
            params![id, format.code()],
        )?;
    }
    if let Some(original) = &instance.original_record {
        connection.execute_cached(
            "INSERT INTO original_records (instance_id, original, declared, decoded, family,
                                           origin, serialization)
             SELECT instance_id, content, ?2, ?3, ?4, ?5, ?6 FROM deleted_instance_files
             WHERE instance_id = ?1 AND role = 'original' AND position = 0",
            params![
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

/// The import that brought a source row, written again when it went with its last row.
fn activity(connection: &Connection, was: &ImportActivity) -> Result<i64, StoreError> {
    let found = connection
        .query_row_cached(
            "SELECT id FROM import_activities
             WHERE batch = ?1 AND selection = ?2 AND kind = ?3 AND origin = ?4
               AND member_sha256 = ?5 AND recipe_sha256 = ?6 AND started_at = ?7
             ORDER BY id LIMIT 1",
            params![
                was.batch,
                was.selection,
                was.kind,
                was.origin,
                was.member_sha256,
                was.recipe_sha256,
                was.started_at
            ],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(found) = found {
        return Ok(found);
    }
    Ok(connection.query_row_cached(
        "INSERT INTO import_activities (batch, selection, kind, origin, member_sha256,
                                        recipe_sha256, engine, staff_id, started_at, ended_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                 (SELECT id FROM staff_accounts WHERE id = ?8), ?9, ?10) RETURNING id",
        params![
            was.batch,
            was.selection,
            was.kind,
            was.origin,
            was.member_sha256,
            was.recipe_sha256,
            was.engine,
            was.staff,
            was.started_at,
            was.ended_at
        ],
        |row| row.get(0),
    )?)
}

fn restore_covers(connection: &Connection, instance: &InstanceImage) -> Result<(), StoreError> {
    let id = instance.id.0;
    for cover in &instance.covers {
        connection.execute_cached(
            "INSERT INTO covers (instance_id, position, source, open_library_number,
                                 archive_identifier, media_type, image, image_width,
                                 image_height, thumbnail, thumbnail_width, thumbnail_height,
                                 added_by, added_at, sketch)
             SELECT ?1, ?2, ?3, ?4, ?5, ?6, p.content, ?7, ?8, t.content, ?9, ?10,
                    (SELECT id FROM staff_accounts WHERE id = ?11), ?12, ?13
             FROM deleted_instance_files p
             JOIN deleted_instance_files t ON t.instance_id = p.instance_id
                  AND t.position = p.position AND t.role = 'thumbnail'
             WHERE p.instance_id = ?1 AND p.position = ?2 AND p.role = 'picture'",
            params![
                id,
                cover.position,
                cover.source,
                cover.open_library_number,
                cover.archive_identifier,
                cover.media_type,
                cover.picture.width,
                cover.picture.height,
                cover.thumbnail.width,
                cover.thumbnail.height,
                cover.added_by,
                cover.added_at,
                cover.sketch
            ],
        )?;
    }
    if let Some(link) = &instance.cover_link {
        connection.execute_cached(
            "INSERT INTO cover_links (instance_id, source, address, found_at, sketch)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, link.source, link.address, link.found_at, link.sketch],
        )?;
    }
    if let Some(asked) = &instance.cover_lookup {
        connection.execute_cached(
            "INSERT INTO cover_lookups (instance_id, isbn, looked_at, blocked)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, asked.by, asked.at, asked.blocked],
        )?;
    }
    if let Some(asked) = &instance.cover_search {
        connection.execute_cached(
            "INSERT INTO cover_searches (instance_id, fingerprint, searched_at, blocked)
             VALUES (?1, ?2, ?3, ?4)",
            params![id, asked.by, asked.at, asked.blocked],
        )?;
    }
    Ok(())
}

/// Puts the Instance back in its lists, in the suggestions it answered, and in the order
/// lines that kept its number (items 13 and 14), and ties it to its titles again.
fn rejoin(
    connection: &Connection,
    instance: &InstanceImage,
    unfits: &mut Unfits,
) -> Result<(), StoreError> {
    let id = instance.id.0;
    for place in &instance.lists {
        // A list created after the deletion has the number of one that is gone.
        let joined = connection.execute_cached(
            "INSERT INTO record_list_entries (list_id, instance_id, added_at)
             SELECT l.id, ?2, ?3 FROM record_lists l
             WHERE l.id = ?1
               AND l.created_at <= (SELECT unixepoch(deleted_at) FROM deleted_instances
                                    WHERE id = ?2)",
            params![place.list, id, place.added_at],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::List);
        }
    }
    for answered in &instance.suggestions {
        let joined = connection.execute_cached(
            "UPDATE suggestions SET instance_id = ?3
             WHERE id = ?1 AND title = ?2 AND instance_id IS NULL",
            params![answered.suggestion, answered.title, id],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::Suggestion);
        }
    }
    point_back(connection, &Of::Instance(id), &instance.reading_entries)?;
    // One tied to another record meanwhile, or said to have none, stays as it is.
    for title in &instance.online_titles {
        connection.execute_cached(
            "UPDATE online_titles SET instance_id = ?2
             WHERE id = ?1 AND instance_id IS NULL AND tie IN ('found', 'chosen')",
            params![title, id],
        )?;
    }
    rejoin_order_lines(connection, instance.id)
}

/// Points the order lines that kept the number of `instance` to it again (item 14).
pub(super) fn rejoin_order_lines(
    connection: &Connection,
    instance: InstanceId,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE order_lines SET instance_id = deleted_instance_id, deleted_instance_id = NULL
         WHERE deleted_instance_id = ?1 AND instance_id IS NULL",
        params![instance.0],
    )?;
    Ok(())
}

/// Brings back the Items of `instance` that `chosen` says, each unless it cannot do
/// without a place that is gone (items 11 and 13).
fn restore_items(
    connection: &Connection,
    (instance, deletion): (InstanceId, i64),
    chosen: &RestoredItems,
    progress: &mut Progress,
) -> Checked<()> {
    let items = match chosen {
        RestoredItems::None => Vec::new(),
        RestoredItems::These(items) => items.clone(),
        RestoredItems::SameDeletion => connection
            .prepare_cached(
                "SELECT id FROM deleted_items
                 WHERE instance_id = ?1 AND audit_seq = ?2 AND purged_at IS NULL",
            )
            .and_then(|mut found| {
                found
                    .query_map(params![instance.0, deletion], |row| Ok(ItemId(row.get(0)?)))?
                    .collect()
            })
            .map_err(storage)?,
    };
    restore_chosen(connection, instance, items, progress)
}

/// Brings back `items` of `instance`, each unless it cannot do without a place that is gone.
fn restore_chosen(
    connection: &Connection,
    instance: InstanceId,
    mut items: Vec<ItemId>,
    progress: &mut Progress,
) -> Checked<()> {
    items.sort_unstable();
    items.dedup();
    for item in items {
        let subject = entity(EntityKind::Item, item.0);
        let Kept {
            image: EntityImage::Item(image),
            since,
            described,
        } = kept(connection, subject)?
        else {
            continue;
        };
        if image.instance != instance {
            return Err(stopped(RestoreRefusal::NotInBin(subject)));
        }
        if restore_item_if_fits(connection, &image, since, progress)? && described {
            progress.unfits.add(Unfit::FromDescription(subject));
        }
    }
    Ok(())
}

/// Writes `item` back, or leaves it in the bin and says what it cannot do without: whether
/// it came back.
fn restore_item_if_fits(
    connection: &Connection,
    item: &ItemImage,
    since: i64,
    progress: &mut Progress,
) -> Checked<bool> {
    let back = if in_catalog(connection, item.instance)? {
        restore_item(connection, item, since, progress)?
    } else {
        Err(MissingPlace::Record(title_in_bin(
            connection,
            item.instance,
        )?))
    };
    let Err(missing) = back else {
        return Ok(true);
    };
    progress.unfits.add(Unfit::ItemKept {
        item: item.id,
        label: item
            .barcode
            .as_ref()
            .or(item.inventory_number.as_ref())
            .cloned()
            .unwrap_or_else(|| item.id.0.to_string()),
        missing,
    });
    Ok(false)
}

/// The title of a record that is not in the catalog.
fn title_in_bin(connection: &Connection, instance: InstanceId) -> Result<String, StoreError> {
    Ok(connection
        .query_row_cached(
            "SELECT title FROM deleted_instances WHERE id = ?1",
            params![instance.0],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| instance.0.to_string()))
}

/// Where a restored Item is, by the numbers of today.
pub(super) struct Places {
    pub(super) home: i64,
    pub(super) holding: i64,
    pub(super) policy: i64,
    pub(super) sublocation: Option<i64>,
    /// The place it only passes through, and its own.
    pub(super) passing: Option<(i64, Option<i64>)>,
    pub(super) collection: Option<i64>,
}

/// The places of `item`, or the first it cannot do without.
pub(super) fn places(
    connection: &Connection,
    item: &ItemImage,
    since: i64,
    unfits: &mut Unfits,
) -> Result<Result<Places, MissingPlace>, StoreError> {
    let branch = |named: &Named<BranchId>| {
        fitting::place(connection, Registry::Branch, named, |id| id.0, since)
    };
    let Some(home) = branch(&item.home_branch)? else {
        return Ok(Err(MissingPlace::Branch(item.home_branch.name.clone())));
    };
    let Some(holding) = branch(&item.holding_branch)? else {
        return Ok(Err(MissingPlace::Branch(item.holding_branch.name.clone())));
    };
    let policy = fitting::place(connection, Registry::Policy, &item.policy, |id| id.0, since)?;
    let Some(policy) = policy else {
        return Ok(Err(MissingPlace::Policy(item.policy.name.clone())));
    };
    let mut shelf = |named: Option<&Named<SublocationId>>| {
        let Some(named) = named else {
            return Ok::<_, StoreError>(None);
        };
        let registry = Registry::Sublocation(home);
        let found = fitting::place(connection, registry, named, |id| id.0, since)?;
        if found.is_none() {
            unfits.add(Unfit::SublocationMissing {
                item: item.id,
                name: named.name.clone(),
            });
        }
        Ok(found)
    };
    let sublocation = shelf(item.sublocation.as_ref())?;
    let own = match &item.passing {
        Some(passing) => Some(shelf(passing.own.as_ref())?),
        None => None,
    };
    let mut collection = None;
    if let Some(named) = &item.collection {
        let registry = Registry::Collection(home);
        collection = fitting::place(connection, registry, named, |id| id.0, since)?;
        if collection.is_none() {
            unfits.add(Unfit::CollectionMissing {
                item: item.id,
                name: named.name.clone(),
            });
        }
    }
    Ok(Ok(Places {
        home,
        holding,
        policy,
        // An Item whose place of passage is gone is at its own.
        sublocation: sublocation.or_else(|| own.flatten()),
        passing: sublocation.zip(own),
        collection,
    }))
}

/// Writes `item` back on its Instance, which is in the catalog, or says what it cannot do
/// without.
fn restore_item(
    connection: &Connection,
    item: &ItemImage,
    since: i64,
    progress: &mut Progress,
) -> Checked<Result<(), MissingPlace>> {
    let places = match places(connection, item, since, &mut progress.unfits)? {
        Ok(places) => places,
        Err(missing) => return Ok(Err(missing)),
    };
    let barcode = free_barcode(connection, item, &mut progress.unfits)?;
    connection
        .execute_cached(
            "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                                call_number, copy_number, not_for_loan, damaged, lost, withdrawn,
                                restricted, price_cents, replacement_price_cents, acquired_on,
                                row_version, inventory_number, sublocation_id, collection_id,
                                last_seen, lost_on, damaged_on, withdrawn_on,
                                came_from, replacement_price_on)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
                     ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
            params![
                item.id.0,
                item.instance.0,
                barcode,
                places.home,
                places.holding,
                places.policy,
                item.call_number,
                item.copy_number,
                item.status.not_for_loan,
                item.status.damaged,
                item.status.lost,
                item.status.withdrawn,
                item.status.restricted,
                item.price.map(|price| price.0),
                item.replacement_price.map(|price| price.0),
                item.acquired_on,
                item.row_version + 1,
                item.inventory_number,
                places.sublocation,
                places.collection,
                item.last_seen,
                item.lost_on,
                item.damaged_on,
                item.withdrawn_on,
                item.came_from,
                item.replacement_price_on
            ],
        )
        .map_err(storage)?;
    let subject = entity(EntityKind::Item, item.id.0);
    progress.link(subject, &item.description, &[]);
    if let Some((at, own)) = places.passing {
        let passing = Standing::Passing {
            at: SublocationId(at),
            own: own.map(SublocationId),
        };
        note_passing(connection, item.id.0, passing).map_err(storage)?;
    }
    relink_item(connection, item, (&places, since), &mut progress.unfits)?;
    leave_bin(connection, subject)?;
    progress.restored.items.push(item.id);
    Ok(Ok(()))
}

/// The barcode of `item`, unless another Item has it now (item 13).
fn free_barcode<'a>(
    connection: &Connection,
    item: &'a ItemImage,
    unfits: &mut Unfits,
) -> Result<Option<&'a str>, StoreError> {
    let Some(barcode) = item.barcode.as_deref() else {
        return Ok(None);
    };
    let holder: Option<i64> = connection
        .query_row_cached(
            "SELECT id FROM items WHERE barcode = ?1",
            params![barcode],
            |row| row.get(0),
        )
        .optional()?;
    let Some(holder) = holder else {
        return Ok(Some(barcode));
    };
    unfits.add(Unfit::BarcodeTaken {
        item: item.id,
        barcode: barcode.to_owned(),
        holder: ItemId(holder),
    });
    Ok(None)
}

/// What a course changed about the Item, by the policy, the location and the collection there
/// are now; `None` when one of them is gone.
fn course_change(
    connection: &Connection,
    rule: &CourseRuleImage,
    home: i64,
    since: i64,
) -> Result<Option<CourseChange>, StoreError> {
    let mut change = CourseChange::default();
    if let Some(named) = &rule.policy {
        let found = fitting::place(connection, Registry::Policy, named, |id| id.0, since)?;
        change.policy = found.map(PolicyId);
    }
    if let Some(named) = &rule.sublocation {
        let registry = Registry::Sublocation(home);
        let found = fitting::place(connection, registry, named, |id| id.0, since)?;
        change.location = found.map(SublocationId);
    }
    if let Some(named) = &rule.collection {
        let registry = Registry::Collection(home);
        let found = fitting::place(connection, registry, named, |id| id.0, since)?;
        change.collection = found.map(CollectionId);
    }
    let whole = change.policy.is_some() == rule.policy.is_some()
        && change.location.is_some() == rule.sublocation.is_some()
        && change.collection.is_some() == rule.collection.is_some();
    Ok(whole.then_some(change))
}

/// Links the Item back to the other modules, where each link still fits.
fn relink_item(
    connection: &Connection,
    item: &ItemImage,
    (places, since): (&Places, i64),
    unfits: &mut Unfits,
) -> Result<(), StoreError> {
    let id = item.id.0;
    if let Some(numbering) = &item.numbering {
        connection.execute_cached(
            "INSERT INTO item_issues (item_id, enumeration, chronology, statement)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                id,
                numbering.enumeration,
                numbering.chronology,
                numbering.statement
            ],
        )?;
    }
    for identity in &item.identities {
        let joined = connection.execute_cached(
            "INSERT INTO item_origins (origin, system, external_id, item_id)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT DO NOTHING",
            params![identity.origin, identity.system, identity.external_id, id],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::ExternalNumber);
        }
    }
    if let Some(issue) = &item.issue {
        let joined = connection.execute_cached(
            "INSERT INTO serial_items (item_id, issue_id)
             SELECT ?1, id FROM serial_issues
             WHERE id = ?2 AND subscription_id = ?3 AND number IS ?4",
            params![id, issue.issue, issue.subscription, issue.number],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::Issue);
        }
    }
    if let Some(line) = item.order_line {
        // A line never has more Items than the copies it orders: one received again since
        // has others in their place.
        let joined = connection.execute_cached(
            "INSERT INTO order_line_items (item_id, line_id)
             SELECT ?1, l.id FROM order_lines l
             WHERE l.id = ?2 AND l.instance_id = ?3
               AND (SELECT count(*) FROM order_line_items i WHERE i.line_id = l.id) < l.quantity",
            params![id, line, item.instance.0],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::OrderLine);
        }
    }
    if let Some(source) = item.source
        && !crate::gifts::restore_source(connection, item.id, item.instance, source)?
    {
        unfits.link(MissingLink::GiftTitle);
    }
    for rule in &item.course_rules {
        let joined = match course_change(connection, rule, places.home, since)? {
            Some(change) => crate::course_rules::restore(
                connection,
                item.id,
                rule.offering,
                (change, rule.put_back),
            )?,
            None => false,
        };
        if !joined {
            unfits.link(MissingLink::Course);
        }
    }
    for taken in &item.taken {
        let registry = Registry::Sublocation(places.home);
        let found = fitting::place(connection, registry, &taken.sublocation, |id| id.0, since)?;
        let back = match found {
            Some(location) => {
                crate::temporary_places::restore(connection, item.id, location, taken)?
            }
            None => false,
        };
        if !back {
            unfits.link(MissingLink::TemporaryPlace);
        }
    }
    for place in &item.label_batches {
        let joined = connection.execute_cached(
            "INSERT INTO label_batch_entries (batch_id, position, item_id)
             SELECT id, ?2, ?3 FROM label_batches WHERE id = ?1",
            params![place.batch, place.position, id],
        )?;
        if joined == 0 {
            unfits.link(MissingLink::LabelBatch);
        }
    }
    Ok(())
}
