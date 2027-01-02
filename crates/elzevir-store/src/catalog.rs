// SPDX-License-Identifier: GPL-3.0-or-later
//! Catalog commands and reads on SQLite (docs/specs/catalog/bibliographic-model.md).

use std::collections::BTreeMap;

use crate::authority_in_work::name_in_work;
use crate::authority_linking::link_to_records;
use crate::authority_merge::merge_authorities;
use crate::authority_relatives as relatives;
use crate::authority_search_terms as search_terms;
use crate::authority_unlink::unlink_authority;
use crate::authority_unused::delete_authorities;
use crate::next_id::next_id;
use crate::record_bin::restore_deletion;
use elzevir_app::carousel::CoverOrigin;
use elzevir_app::catalog::{
    AuthorityLink, CatalogCommand, CatalogOutput, CatalogReadError, CatalogReader, CatalogRefusal,
    CodeLists, Contributor, CopyNow, HubLink, InstanceView, ItemData, ItemNotes, ItemState,
    ItemStatus, ItemView, LoanedUntil, Movement, NamePart, NewContribution, NewIdentifier,
    NewInstance, NewInstanceOfWork, NewNote, NewRecord, NewSubject, NewWorkRelation,
    RecentInstance,
};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::listing::{filing_key, hub_nonsort, sort_key};
use elzevir_app::marc_mapping::SourceTitles;
use elzevir_app::matching::{control_number_of, keys_of};
use elzevir_app::material::{Material, material_of};
use elzevir_app::opac_rules::OpacSight;
use elzevir_app::search::REINDEX_INSTANCE;
use elzevir_domain::catalog::{
    AgentKind, BranchId, CollectionId, HubId, IdentifierKind, InstanceId, ItemId, NamePartKind,
    NoteKind, PolicyId, SourceFormat, SubjectKind, SublocationId, Vocabulary, WorkId,
    WorkRelationKind,
};
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

use crate::authority_matching::{self, Usage};
use crate::cached::CachedStatements;
use crate::codes::Which;
use crate::instance_move::move_instance;
use crate::places::{self, Coded};
use crate::statements::store_description;
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};
use elzevir_domain::statement::{CONTENT_WARNING, EntityKind, EntityRef, Statement};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

/// Creates a branch with only a name.
fn new_branch(connection: &Connection, name: &str) -> Result<CatalogOutput, StoreError> {
    connection.execute_cached(
        concat!(
            "INSERT INTO branches (id, name) VALUES (",
            next_id!(branches),
            ", ?1)"
        ),
        params![name],
    )?;
    Ok(CatalogOutput::Branch(BranchId(
        connection.last_insert_rowid(),
    )))
}

/// Creates a circulation policy with only a name.
fn new_policy(connection: &Connection, name: &str) -> Result<CatalogOutput, StoreError> {
    connection.execute_cached(
        concat!(
            "INSERT INTO circulation_policies (id, name) VALUES (",
            next_id!(circulation_policies),
            ", ?1)"
        ),
        params![name],
    )?;
    Ok(CatalogOutput::Policy(PolicyId(
        connection.last_insert_rowid(),
    )))
}

/// Applies one catalog command inside the writer's savepoint, and keeps what a record of a
/// numbered import did (docs/specs/catalog/undoing-an-import.md, item 7).
pub(crate) fn apply(tx: &WriteTx<'_>, command: &CatalogCommand) -> Applied {
    let importing = crate::import_register::before(tx, command)?;
    let output = written(tx, command)?;
    if let Some(before) = importing {
        crate::import_register::keep(tx, before, &output)?;
    }
    Ok(output)
}

/// A Hub with no Work yet.
fn hub_alone(connection: &Connection, title: &str) -> Result<CatalogOutput, StoreError> {
    Ok(CatalogOutput::Hub(new_hub(connection, title, None)?))
}

fn written(tx: &WriteTx<'_>, command: &CatalogCommand) -> Applied {
    let connection = tx.connection();
    crate::cataloging_rules::check_command(tx, command)?;
    // What the command saves, as it was, for undoing it (undo.md, item 3).
    let before = crate::record_bin::before(tx, command)?;
    let output = match command {
        CatalogCommand::CreateBranch { name } => new_branch(connection, name)?,
        CatalogCommand::CreatePolicy { name } => new_policy(connection, name)?,
        CatalogCommand::CreateHub { title } => hub_alone(connection, title)?,
        CatalogCommand::AddRecord(record)
            if let elzevir_app::catalog::RecordItems::Biblivre { biblivre } = &record.items =>
        {
            CatalogOutput::Imported(crate::biblivre::confirm(tx, record, biblivre)?)
        }
        CatalogCommand::AddRecord(record) => added(tx, record, &[])?,
        CatalogCommand::AddPart(part) => added(tx, &part.record, &part.hosts)?,
        CatalogCommand::ImportRecord(import) => {
            CatalogOutput::Imported(crate::matching::import_record(tx, import)?)
        }
        CatalogCommand::ReplaceRecord { instance, record } => {
            replace_record(tx, *instance, record)?
        }
        CatalogCommand::UpdateWork(update) => crate::editing::update_work(tx, update)?,
        CatalogCommand::ConfirmIdentifiers(changes) => {
            crate::editing::confirm_identifiers(tx, changes)?
        }
        CatalogCommand::ConfirmIdentifier(change) => {
            crate::editing::confirm_identifier(tx, change)?
        }
        CatalogCommand::UpdateInstance(update) => crate::editing::update_instance(tx, update)?,
        CatalogCommand::AddInstance(new) => add_instance_of_work(tx, new)?,
        CatalogCommand::AddWork(record) => work_alone(connection, record)?,
        CatalogCommand::AddExpression(new) => crate::expression::add_expression(tx, new)?,
        CatalogCommand::AddRelatedWork(new) => crate::expression::add_related_work(tx, new)?,
        CatalogCommand::SaveItems(update) => crate::items::save_items(tx, update)?,
        CatalogCommand::MoveItem(movement) => crate::item_move::move_item(tx, movement)?,
        CatalogCommand::MoveInstance(movement) => move_instance(tx, movement)?,
        CatalogCommand::MoveWork(movement) => crate::work_move::move_work(tx, movement)?,
        CatalogCommand::ChangeItems(change) => crate::batch::change_items(tx, change)?,
        CatalogCommand::ChangeItemList(change) => crate::item_list::change_item_list(tx, change)?,
        CatalogCommand::TemporaryPlace(command) => crate::temporary_places::run(tx, command)?,
        CatalogCommand::TemporaryPlacesInSearch => crate::temporary_places::refresh_search(tx)?,
        CatalogCommand::DeleteItems(deletion) => crate::item_deletion::delete_items(tx, deletion)?,
        CatalogCommand::DeleteBlock(deletion) => crate::block_deletion::delete(tx, deletion)?,
        CatalogCommand::Restore(restore) => crate::record_bin::restore(tx, restore)?,
        CatalogCommand::RestoreDeletion(restore) => restore_deletion(tx, *restore)?,
        CatalogCommand::FinishCataloging(instance) => {
            crate::titles_to_catalog::finish(tx, *instance)?
        }
        CatalogCommand::AddDeskRecord(record) => crate::desk_records::add(tx, record)?,
        CatalogCommand::ReviewDeskRecord(review) => crate::desk_records::review(tx, *review)?,
        CatalogCommand::PurgeDeletion(purge) => crate::record_bin::purge_deletion(tx, *purge)?,
        CatalogCommand::UndoSave(undo) => crate::record_bin::undo_save(tx, *undo)?,
        CatalogCommand::MergeInstances(merge) => crate::record_merge::merge_instances(tx, merge)?,
        CatalogCommand::MergeWorks(merge) => crate::record_merge::merge_works(tx, merge)?,
        CatalogCommand::MergeHubs(merge) => crate::record_merge::merge_hubs(tx, merge)?,
        CatalogCommand::UndoMerge(undo) => crate::record_merge::undo_merge(tx, *undo)?,
        CatalogCommand::Batch(command) => crate::record_batches::apply(tx, command)?,
        CatalogCommand::CallNumbers(command) => crate::call_batches::apply(tx, command)?,
        CatalogCommand::KeepNumbers(command) => crate::kept_numbers::apply(tx, command)?,
        CatalogCommand::TellLabels(command) => crate::spine_labels::apply(tx, command)?,
        CatalogCommand::Import(command) => crate::import_register::apply(tx, command)?,
        CatalogCommand::TellApart(told) => crate::record_duplicates::tell_apart(tx, told)?,
        CatalogCommand::ChangeSavedList(change) => {
            crate::saved_lists::change_saved_list(tx, change)?
        }
        CatalogCommand::ChangeSavedSearch(change) => {
            crate::saved_searches::change_saved_search(tx, change)?
        }
        CatalogCommand::ChangeTemplate(edit) => crate::change_templates::change_template(tx, edit)?,
        CatalogCommand::NameCodes(codes) => crate::codes::name_codes(tx, codes, Which::Every)?,
        CatalogCommand::NameKohaPlaces(codes) => {
            crate::codes::name_codes(tx, codes, Which::Unnamed)?
        }
        CatalogCommand::ChangeRegistry(change) => crate::registries::change_registry(tx, change)?,
        CatalogCommand::SetTypeTranslations(translations) => {
            crate::koha_types::set(tx, translations)?
        }
        CatalogCommand::SetStatements(update) => crate::statements::set_statements(tx, update)?,
        CatalogCommand::EditStatements(edit) => crate::statements::edit_statements(tx, edit)?,
        CatalogCommand::UpdateAgent(update) => crate::authorities::update_agent(tx, update)?,
        CatalogCommand::LinkAuthority(link) => crate::authorities::link_authority(tx, link)?,
        CatalogCommand::UnlinkAuthority(unlink) => unlink_authority(tx, unlink)?,
        CatalogCommand::NameInWork(change) => name_in_work(tx, change)?,
        CatalogCommand::MergeAuthorities(merge) => merge_authorities(tx, merge)?,
        CatalogCommand::MarkDistinct(marked) => crate::authority_merge::mark_distinct(tx, marked)?,
        CatalogCommand::DeleteAuthorities(deletion) => delete_authorities(tx, deletion)?,
        CatalogCommand::MakeAuthority(new) => crate::authority_page::make(tx, new)?,
        CatalogCommand::DescribeAuthority(written) => crate::authority_page::describe(tx, written)?,
        CatalogCommand::RelateAuthorities(relating) => {
            crate::authority_own_relations::relate(tx, relating)?
        }
        CatalogCommand::LinkToRecords(linking) => link_to_records(tx, linking)?,
        CatalogCommand::UndoAuthorityMerge(undo) => crate::authority_unmerge::undo(tx, *undo)?,
        CatalogCommand::HubToSeries(change) => crate::hub_series::hub_to_series(tx, change)?,
        CatalogCommand::UpdateSubject(update) => crate::authorities::update_subject(tx, update)?,
        CatalogCommand::Inventory(scan) => crate::inventory::scan(tx, scan)?,
        CatalogCommand::AddItem(new) => add_new_item(tx, new)?,
    };
    crate::record_bin::keep(tx, before)?;
    Ok(WriteOutput::Catalog(output))
}

/// Adds the Work of `record`, without its Instance.
fn work_alone(
    connection: &Connection,
    record: &NewRecord,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let headings = HeadingSource::of(record);
    let titles = source_titles(record);
    Ok(CatalogOutput::WorkAdded {
        work: add_work(connection, record, headings, &titles, None)?,
    })
}

/// Puts the command being written in the history of `entities`.
fn mark_touched(
    tx: &WriteTx<'_>,
    entities: impl IntoIterator<Item = EntityRef>,
) -> Result<(), StoreError> {
    for entity in entities {
        tx.connection().execute_cached(
            "INSERT OR IGNORE INTO audit_entities (entity_kind, entity_id, audit_seq)
             VALUES (?1, ?2, ?3)",
            params![
                crate::statements::kind_number(entity.entity),
                entity.id,
                tx.audit_seq()
            ],
        )?;
    }
    Ok(())
}

/// Stores a new record for another command, such as an order line's
/// (docs/specs/acquisitions/orders.md, item 12): as `catalog.add_record` does, indexed,
/// and with that command in the new Work's and Instance's history.
pub(crate) fn add_record_for(
    tx: &WriteTx<'_>,
    record: &NewRecord,
) -> Result<InstanceId, CommandFailed<WriteRefusal>> {
    crate::cataloging_rules::check_record(tx, None, record)?;
    let (work, instance, _) = add_record_parts(tx.connection(), record)?;
    reindex(tx, instance)?;
    mark_touched(
        tx,
        [
            EntityRef {
                entity: EntityKind::Work,
                id: work.0,
            },
            EntityRef {
                entity: EntityKind::Instance,
                id: instance.0,
            },
        ],
    )?;
    Ok(instance)
}

/// `catalog.replace_record`: a stored Instance's description from an imported record.
fn replace_record(
    tx: &WriteTx<'_>,
    instance: InstanceId,
    record: &NewRecord,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    if !exists(
        tx.connection(),
        "SELECT 1 FROM instances WHERE id = ?1",
        instance.0,
    )? {
        return Err(refused(CatalogRefusal::UnknownInstance(instance)));
    }
    crate::matching::replace_description(tx, instance, record)?;
    Ok(CatalogOutput::Replaced(instance))
}

/// `catalog.add_item`: one Item on a stored Instance.
fn add_new_item(
    tx: &WriteTx<'_>,
    new: &elzevir_app::catalog::NewItem,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    if !exists(
        connection,
        "SELECT 1 FROM instances WHERE id = ?1",
        new.instance.0,
    )? {
        return Err(refused(CatalogRefusal::UnknownInstance(new.instance)));
    }
    let item = add_item(connection, new.instance, &new.item)?;
    record_changed(tx, new.instance)?;
    Ok(CatalogOutput::Item(item))
}

pub(crate) fn refused(refusal: CatalogRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Catalog(refusal))
}

pub(crate) fn is_constraint(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(e, _) if e.code == ErrorCode::ConstraintViolation)
}

/// Imports one record with its matching rule (docs/specs/catalog/record-matching.md).
/// A record changed (its description, or Items it shows): its version moves, so the OPAC
/// renders it again, and the index is told.
pub(crate) fn record_changed(tx: &WriteTx<'_>, instance: InstanceId) -> Result<(), StoreError> {
    tx.connection().execute_cached(
        "UPDATE instances SET row_version = row_version + 1 WHERE id = ?1",
        params![instance.0],
    )?;
    reindex(tx, instance)
}

/// `catalog.add_instance` (docs/specs/catalog/record-creation.md, items 1 to 3).
fn add_instance_of_work(
    tx: &WriteTx<'_>,
    new: &NewInstanceOfWork,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let exists: Option<i64> = connection
        .query_row_cached(
            "SELECT id FROM works WHERE id = ?1",
            params![new.work.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    if exists.is_none() {
        return Err(refused(CatalogRefusal::UnknownWork(new.work)));
    }
    let instance = InstanceId(add_instance(connection, new.work.0, &new.instance, None)?);
    // A copied record is kept, with where it came from, as in a new family.
    let titles = new.source.as_deref().map(SourceTitles::read);
    note_initial_article(
        connection,
        instance,
        &new.instance,
        &titles.unwrap_or_default(),
    )?;
    store_source_and_keys(connection, instance, &new.instance, new.source.as_deref())?;
    reindex(tx, instance)?;
    Ok(CatalogOutput::InstanceAdded {
        work: new.work,
        instance,
    })
}

/// `catalog.add_record`, and `catalog.add_part` with the host entries of the new
/// Instance written after it in the same transaction (docs/specs/catalog/parts-and-host.md,
/// item 23): a refused row leaves no record behind.
pub(crate) fn added(
    tx: &WriteTx<'_>,
    record: &NewRecord,
    hosts: &[elzevir_app::host_editing::HostChoice],
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let output = add_record(tx.connection(), record)?;
    if let CatalogOutput::Record { instance, .. } = &output {
        if !hosts.is_empty() {
            crate::host_editing::set_hosts(tx, *instance, hosts)?;
        }
        reindex(tx, *instance)?;
    }
    Ok(output)
}

fn add_record(
    connection: &Connection,
    record: &NewRecord,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let (work, instance, items) = add_record_parts(connection, record)?;
    Ok(CatalogOutput::Record {
        work,
        instance,
        items,
    })
}

/// Stores a record with its Items: the new Work, Instance and Items.
pub(crate) fn add_record_parts(
    connection: &Connection,
    record: &NewRecord,
) -> Result<(WorkId, InstanceId, Vec<ItemId>), CommandFailed<WriteRefusal>> {
    add_record_parts_from(connection, record, HeadingSource::of(record))
}

/// Stores a record with its Items, its headings read as `source` says.
pub(crate) fn add_record_parts_from(
    connection: &Connection,
    record: &NewRecord,
    source: HeadingSource<'_>,
) -> Result<(WorkId, InstanceId, Vec<ItemId>), CommandFailed<WriteRefusal>> {
    crate::native_items::check_record(record)?;
    let (work, instance) = add_work_and_instance_from(connection, record, source)?;
    let items = record
        .items
        .entries()
        .enumerate()
        .map(|(position, item)| crate::native_items::add(connection, instance, position, item))
        .collect::<Result<Vec<_>, _>>()?;
    let sources = elzevir_app::matching::koha_item_sources(record);
    for (item, source) in items.iter().zip(&sources) {
        remember_item(
            connection,
            *item,
            record.instance.origin.as_deref(),
            Some(source),
        )?;
    }
    Ok((work, instance, items))
}

pub(crate) fn remember_item(
    c: &Connection,
    id: ItemId,
    origin: Option<&str>,
    source: Option<&elzevir_app::matching::KohaItemSource>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if let (Some(origin), Some(key)) = (origin, source.and_then(|s| s.itemnumber.as_deref())) {
        let changed=c.execute_cached("INSERT INTO item_origins(origin,system,external_id,item_id) VALUES(?1,'koha.itemnumber',?2,?3)
            ON CONFLICT(origin,system,external_id) DO UPDATE SET item_id=excluded.item_id WHERE item_origins.item_id=excluded.item_id",params![origin,key,id.0]).map_err(StoreError::from)?;
        if changed == 0 {
            return Err(refused(CatalogRefusal::ImportConflict(
                "external itemnumber belongs to another Item".into(),
            )));
        }
    }
    Ok(())
}

/// The Hub of `title` and of the record's main entry: the oldest stored Hub whose whole
/// title is the same (title-order.md, item 10) and that holds a Work with the same main entry (or, for a record
/// with none, a Work with none), else a new Hub of that title (marc21-mapping.md, §1.2).
fn titled_hub(
    connection: &Connection,
    title: &str,
    record: &NewRecord,
    titles: &SourceTitles,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    let main_entry = record
        .contributions
        .iter()
        .find(|contribution| contribution.primary)
        .map_or("", |contribution| contribution.heading.as_str());
    let key = sort_key(title);
    let found: Option<i64> = connection
        .query_row_cached(
            "SELECT hubs.id FROM hubs WHERE hubs.title_key = ?1 AND EXISTS (
                 SELECT 1 FROM works
                 LEFT JOIN contributions ON contributions.work_id = works.id
                                        AND contributions.is_primary = 1
                 LEFT JOIN agents ON agents.id = contributions.agent_id
                 WHERE works.hub_id = hubs.id AND coalesce(agents.heading, '') = ?2)
             ORDER BY hubs.id LIMIT 1",
            params![key, main_entry],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    if let Some(hub) = found {
        return Ok(hub);
    }
    let nonsort = hub_nonsort(
        title,
        titles.of_hub(title).or(record.instance.nonsort.hub),
        &record.work_title,
        &record.languages,
    );
    Ok(new_hub(connection, title, nonsort)?.0)
}

/// Creates a Hub titled `title`, the first `nonsort` characters of it ignored in order,
/// with a number above every Hub's, deleted ones included
/// (docs/specs/catalog/record-bin.md, item 9).
pub(crate) fn new_hub(
    connection: &Connection,
    title: &str,
    nonsort: Option<u8>,
) -> Result<HubId, StoreError> {
    connection.execute_cached(
        "INSERT INTO hubs (id, title, nonsort, sort_key, title_key)
         VALUES (max(coalesce((SELECT max(id) FROM hubs), 0),
                     coalesce((SELECT max(id) FROM deleted_hubs), 0)) + 1, ?1, ?2, ?3, ?4)",
        params![
            title,
            nonsort,
            filing_key::<&str>(title, nonsort, &[]),
            sort_key(title)
        ],
    )?;
    Ok(HubId(connection.last_insert_rowid()))
}

/// Stores the Work, its Instance, the source record and the match keys, without Items.
pub(crate) fn add_work_and_instance(
    connection: &Connection,
    record: &NewRecord,
) -> Result<(WorkId, InstanceId), CommandFailed<WriteRefusal>> {
    add_work_and_instance_from(connection, record, HeadingSource::of(record))
}

/// [`add_work_and_instance`] with the headings read as `source` says.
fn add_work_and_instance_from(
    connection: &Connection,
    record: &NewRecord,
    source: HeadingSource<'_>,
) -> Result<(WorkId, InstanceId), CommandFailed<WriteRefusal>> {
    let titles = source_titles(record);
    let work = add_work(connection, record, source, &titles, None)?;
    let instance = InstanceId(add_instance(connection, work.0, &record.instance, None)?);
    note_initial_article(connection, instance, &record.instance, &titles)?;
    store_source_and_keys(
        connection,
        instance,
        &record.instance,
        record.source.as_deref(),
    )?;
    Ok((work, instance))
}

/// The numbers of a record that comes back, and the version it starts at.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RecordNumbers {
    pub(crate) work: WorkId,
    pub(crate) instance: InstanceId,
    pub(crate) version: i64,
}

/// Stores the Instance of `record`, and its Work when `with_work`, under the numbers they had
/// (docs/specs/catalog/record-bin.md, items 62 and 66).
pub(crate) fn store_numbered(
    connection: &Connection,
    record: &NewRecord,
    titles: &SourceTitles,
    numbers: RecordNumbers,
    with_work: bool,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let RecordNumbers {
        work,
        instance,
        version,
    } = numbers;
    if with_work {
        add_work(
            connection,
            record,
            HeadingSource::of(record),
            titles,
            Some(work),
        )?;
        connection
            .execute_cached(
                "UPDATE works SET row_version = ?2 WHERE id = ?1",
                params![work.0, version],
            )
            .map_err(StoreError::from)?;
    }
    add_instance(connection, work.0, &record.instance, Some(instance))?;
    note_initial_article(connection, instance, &record.instance, titles)?;
    store_source_and_keys(
        connection,
        instance,
        &record.instance,
        record.source.as_deref(),
    )?;
    connection
        .execute_cached(
            "UPDATE instances SET row_version = ?2 WHERE id = ?1",
            params![instance.0, version],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

/// Stores the initial article of the title of `instance`: the one that `titles`, of the
/// source record, declare, or the one `new` says itself.
fn note_initial_article(
    connection: &Connection,
    instance: InstanceId,
    new: &NewInstance,
    titles: &SourceTitles,
) -> Result<(), StoreError> {
    if let Some(nonsort) = titles.of(&new.title).or(new.nonsort.instance) {
        connection.execute_cached(
            "UPDATE instances SET nonsort = ?2 WHERE id = ?1",
            params![instance.0, nonsort],
        )?;
    }
    Ok(())
}

/// Stores the Work of `record`, under `number` when it comes back.
fn add_work(
    connection: &Connection,
    record: &NewRecord,
    source: HeadingSource<'_>,
    titles: &SourceTitles,
    number: Option<WorkId>,
) -> Result<WorkId, CommandFailed<WriteRefusal>> {
    let hub = match &record.hub {
        Some(HubLink::Stored(hub)) => {
            if !exists(connection, "SELECT 1 FROM hubs WHERE id = ?1", hub.0)? {
                return Err(refused(CatalogRefusal::UnknownHub(*hub)));
            }
            Some(hub.0)
        }
        Some(HubLink::Titled(title)) => Some(titled_hub(connection, title, record, titles)?),
        None => None,
    };
    let scheme = optional_term(
        connection,
        Vocabulary::ClassificationScheme,
        record.classification_scheme.as_deref(),
    )?;
    let nonsort = titles
        .of(&record.work_title)
        .or(record.instance.nonsort.work);
    // The number is above every deleted Work too, and above the Work of every Instance
    // deleted before the bin kept Works: the history keeps it, so it is never given again
    // (record-bin.md, item 9).
    connection
        .execute_cached(
            "INSERT INTO works (id, title, hub_id, classification, classification_scheme,
                                summary, audience, nonsort, sort_key)
             VALUES (coalesce(?9, max(coalesce((SELECT max(id) FROM works), 0),
                         coalesce((SELECT max(id) FROM deleted_works), 0),
                         coalesce((SELECT max(work_id) FROM deleted_instances), 0)) + 1),
                     ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.work_title,
                hub,
                record.classification,
                scheme,
                record.summary,
                record.audience,
                nonsort,
                filing_key(&record.work_title, nonsort, &record.languages),
                number.map(|number| number.0)
            ],
        )
        .map_err(StoreError::from)?;
    let work = connection.last_insert_rowid();
    link_relations(connection, work, &record.relations)?;
    link_languages(connection, work, &record.languages)?;
    link_contributions_at_from(connection, work, 0, &record.contributions, source)?;
    link_subjects_at_from(connection, work, 0, &record.subjects, source)?;
    store_description(
        connection,
        EntityRef {
            entity: EntityKind::Work,
            id: work,
        },
        &record.work_description,
    )?;
    Ok(WorkId(work))
}

/// What the source record of `record` says of its titles; nothing without one.
pub(crate) fn source_titles(record: &NewRecord) -> SourceTitles {
    record
        .source
        .as_deref()
        .map(SourceTitles::read)
        .unwrap_or_default()
}

/// Stores the `source` record and the match keys of the Instance `new` for `instance`.
pub(crate) fn store_source_and_keys(
    connection: &Connection,
    instance: InstanceId,
    new: &NewInstance,
    source: Option<&[u8]>,
) -> Result<(), StoreError> {
    if let Some(origin) = &new.origin {
        connection.execute_cached(
            "INSERT OR IGNORE INTO instance_origins(instance_id,origin) VALUES(?1,?2)",
            params![instance.0, origin],
        )?;
    }
    if let (Some(origin), Some((system, value))) = (&new.origin, control_number_of(new, source)) {
        connection.execute_cached(
            "INSERT OR IGNORE INTO import_identities(origin,entity,system,external_id,instance_id)
             VALUES (?1,'instance',?2,?3,?4)",
            params![origin, system, value, instance.0],
        )?;
    }
    if let Some(raw) = &new.original {
        connection.execute_cached("INSERT INTO original_records(instance_id,original,declared,decoded,family,origin,serialization) VALUES(?1,?2,?3,?4,?5,?6,?7)
        ON CONFLICT(instance_id) DO UPDATE SET original=excluded.original,declared=excluded.declared,decoded=excluded.decoded,family=excluded.family,origin=excluded.origin,serialization=excluded.serialization",params![instance.0,raw.bytes,raw.declared,raw.decoded,raw.family,new.origin,raw.serialization])?;
    }
    if let Some(source) = source {
        connection.execute_cached(
            "INSERT INTO source_records (instance_id, format, record) VALUES (?1, ?2, ?3)",
            params![instance.0, SourceFormat::Marc21Iso2709.code(), source],
        )?;
    }
    for key in keys_of(new, source) {
        if key.rule == elzevir_domain::catalog::MatchRule::KohaBiblionumber
            && let Some(origin) = &new.origin
        {
            connection.execute_cached(
                "INSERT OR IGNORE INTO import_identities(origin,entity,system,external_id,instance_id)
                 VALUES (?1,'instance','koha.biblionumber',?2,?3)",
                params![origin,key.key,instance.0],
            )?;
        }
        connection.execute_cached(
            "INSERT OR IGNORE INTO match_keys (rule, key, instance_id) VALUES (?1, ?2, ?3)",
            params![key.rule.code(), key.key, instance.0],
        )?;
    }
    Ok(())
}

/// Queues the Instance for reindexing once this command commits (docs/specs/catalog/bibliographic-model.md, item 24).
pub(crate) fn reindex(tx: &WriteTx<'_>, instance: InstanceId) -> Result<(), StoreError> {
    tx.emit_effect(
        REINDEX_INSTANCE,
        &serde_json::json!({ "instance": instance.0 }),
    )
}

pub(crate) fn exists(connection: &Connection, sql: &str, id: i64) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(sql, params![id], |_| Ok(()))
        .optional()?
        .is_some())
}

pub(crate) fn link_relations(
    connection: &Connection,
    work: i64,
    relations: &[NewWorkRelation],
) -> Result<(), CommandFailed<WriteRefusal>> {
    for (relation, position) in relations.iter().zip(0_i64..) {
        if !exists(
            connection,
            "SELECT 1 FROM works WHERE id = ?1",
            relation.work.0,
        )? {
            return Err(refused(CatalogRefusal::UnknownWork(relation.work)));
        }
        connection
            .execute_cached(
                "INSERT INTO work_relations (work_id, position, kind, related_work_id)
                 VALUES (?1, ?2, ?3, ?4)",
                params![work, position, relation.kind.code(), relation.work.0],
            )
            .map_err(StoreError::from)?;
    }
    Ok(())
}

pub(crate) fn link_languages(
    connection: &Connection,
    work: i64,
    languages: &[String],
) -> Result<(), CommandFailed<WriteRefusal>> {
    for (code, position) in languages.iter().zip(0_i64..) {
        let language = term(connection, Vocabulary::Language, code)?;
        connection
            .execute_cached(
                "INSERT INTO work_languages (work_id, position, language) VALUES (?1, ?2, ?3)",
                params![work, position, language],
            )
            .map_err(StoreError::from)?;
    }
    Ok(())
}

/// Links `contributions` to `work` from `start` on.
pub(crate) fn link_contributions_at(
    connection: &Connection,
    work: i64,
    start: i64,
    contributions: &[NewContribution],
) -> Result<(), CommandFailed<WriteRefusal>> {
    link_contributions_at_from(
        connection,
        work,
        start,
        contributions,
        HeadingSource::Catalog,
    )
}

/// The agent `contribution` names: the one picked, the one its identifiers or its heading
/// lead to, or a new one.
pub(crate) fn agent_of(
    connection: &Connection,
    contribution: &NewContribution,
    origin: HeadingSource<'_>,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    Ok(
        if let Some(agent) = picked_agent(connection, contribution)? {
            agent
        } else if let Some(agent) = authority_matching::resolve(
            connection,
            origin,
            Usage::Contributor(contribution.kind),
            &contribution.identifiers,
        )? {
            agent
        } else if let Some(agent) = shared_agent(connection, origin, contribution)? {
            agent
        } else if let Some(agent) = crate::rejected_names::agent(connection, origin, contribution)?
        {
            agent
        } else {
            let identity = heading_identity(origin, &contribution.identifiers)?;
            let args = params![contribution.kind.code(), contribution.heading, identity];
            connection
                .execute_cached(
                    concat!(
                        "INSERT INTO agents (id, kind, heading, identity) VALUES (",
                        next_id!(agents),
                        ", ?1, ?2, ?3) ON CONFLICT DO NOTHING"
                    ),
                    args,
                )
                .map_err(StoreError::from)?;
            let agent: i64 = connection
                .query_row_cached(
                    "SELECT id FROM agents WHERE kind=?1 AND heading=?2 AND identity=?3",
                    args,
                    |r| r.get(0),
                )
                .map_err(StoreError::from)?;
            if !contribution.name_parts.is_empty() {
                connection
                    .execute_cached(
                        "UPDATE agents SET name_parts=?2 WHERE id=?1 AND name_parts=''",
                        params![agent, name_parts_column(&contribution.name_parts)],
                    )
                    .map_err(StoreError::from)?;
            }
            agent
        },
    )
}

pub(crate) fn link_contributions_at_from(
    connection: &Connection,
    work: i64,
    start: i64,
    contributions: &[NewContribution],
    origin: HeadingSource<'_>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    for (contribution, position) in contributions.iter().zip(start..) {
        let agent = agent_of(connection, contribution, origin)?;
        let role = optional_term(
            connection,
            Vocabulary::Relator,
            contribution.role.as_deref(),
        )?;
        connection
            .execute_cached(
                "INSERT INTO contributions (work_id, position, agent_id, role, is_primary, role_term)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    work,
                    position,
                    agent,
                    role,
                    contribution.primary,
                    contribution.role_term
                ],
            )
            .map_err(StoreError::from)?;
        insert_contribution_identifiers(connection, work, position, contribution)
            .map_err(StoreError::from)?;
    }
    Ok(())
}

/// Gives the agent of `contribution` its name parts when it has none yet. The parts belong
/// to the heading, which the agent shares with every Work, so a heading typed in the form
/// without parts keeps those the agent has.
pub(crate) fn set_name_parts(
    connection: &Connection,
    contribution: &NewContribution,
) -> rusqlite::Result<()> {
    if contribution.name_parts.is_empty() {
        return Ok(());
    }
    connection.execute_cached(
        "UPDATE agents SET name_parts = ?3 WHERE kind = ?1 AND heading = ?2 AND name_parts = ''",
        params![
            contribution.kind.code(),
            contribution.heading,
            name_parts_column(&contribution.name_parts)
        ],
    )?;
    Ok(())
}

/// Stores the identifiers of the contribution at `position` of `work`.
pub(crate) fn insert_contribution_identifiers(
    connection: &Connection,
    work: i64,
    position: i64,
    contribution: &NewContribution,
) -> rusqlite::Result<()> {
    insert_links(
        connection,
        "INSERT INTO contribution_identifiers (work_id, contribution, position, kind, value)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        work,
        position,
        &contribution.identifiers,
    )
}

/// Stores the links of the subject at `position` of `work`.
pub(crate) fn insert_subject_identifiers(
    connection: &Connection,
    work: i64,
    position: i64,
    subject: &NewSubject,
) -> rusqlite::Result<()> {
    insert_links(
        connection,
        "INSERT INTO subject_identifiers (work_id, subject, position, kind, value)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        work,
        position,
        &subject.identifiers,
    )
}

/// Runs `insert` (a fixed statement) for each link of the heading at `position` of `work`.
pub(crate) fn insert_links(
    connection: &Connection,
    insert: &'static str,
    work: i64,
    position: i64,
    links: &[AuthorityLink],
) -> rusqlite::Result<()> {
    let mut insert = connection.prepare_cached(insert)?;
    for (link, order) in links.iter().zip(0_i64..) {
        insert.execute(params![work, position, order, link.kind.code(), link.value])?;
    }
    Ok(())
}

/// The name parts as `agents.name_parts` and `subjects.name_parts` keep them:
/// `kind@start`, separated by commas.
pub(crate) fn name_parts_column(parts: &[NamePart]) -> String {
    parts
        .iter()
        .map(|part| format!("{}@{}", part.kind.code(), part.start))
        .collect::<Vec<_>>()
        .join(",")
}

/// The name parts `agents.name_parts` or `subjects.name_parts` keeps.
pub(crate) fn name_parts_of_column(column: &str) -> Result<Vec<NamePart>, ReadFailure> {
    column
        .split(',')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (kind, start) = part.split_once('@').unwrap_or((part, ""));
            // A part the store did not write names no kind: 0 is none.
            let code = kind.parse().unwrap_or(0);
            let kind = NamePartKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                what: "name part",
                code,
            })?;
            let start = start.parse().map_err(|_| ReadFailure::UnknownCode {
                what: "name part start",
                code,
            })?;
            Ok(NamePart { kind, start })
        })
        .collect()
}

/// Links `subjects` to `work` from `start` on.
pub(crate) fn link_subjects_at(
    connection: &Connection,
    work: i64,
    start: i64,
    subjects: &[NewSubject],
) -> Result<(), CommandFailed<WriteRefusal>> {
    link_subjects_at_from(connection, work, start, subjects, HeadingSource::Catalog)
}

/// The subject `subject` names, as [`as_stored`] gives it: the one picked, the one its
/// identifiers or its heading lead to, or a new one.
pub(crate) fn subject_of(
    connection: &Connection,
    subject: &NewSubject,
    origin: HeadingSource<'_>,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    Ok(if let Some(id) = picked_subject(connection, subject)? {
        id
    } else if let Some(id) = authority_matching::resolve(
        connection,
        origin,
        Usage::Subject(subject),
        &subject.identifiers,
    )? {
        id
    } else if let Some(id) = shared_subject(connection, origin, subject)? {
        id
    } else if let Some(id) = crate::rejected_names::subject(connection, origin, subject)? {
        id
    } else {
        let thesaurus = optional_term(
            connection,
            Vocabulary::Thesaurus,
            subject.thesaurus.as_deref(),
        )?;
        let identity = heading_identity(origin, &subject.identifiers)?;
        let subdivisions = subdivisions_column(&subject.subdivisions);
        let args = params![
            subject.kind.code(),
            subject.heading,
            thesaurus,
            subdivisions,
            identity,
            subject.uncontrolled
        ];
        connection
            .execute_cached(
                concat!(
                    "INSERT INTO subjects (id, kind, heading, thesaurus, subdivisions,
                                               identity, uncontrolled)
                         VALUES (",
                    next_id!(subjects),
                    ", ?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING"
                ),
                args,
            )
            .map_err(StoreError::from)?;
        let subject_id:i64 = connection.query_row_cached("SELECT id FROM subjects WHERE kind=?1 AND heading=?2 AND thesaurus IS ?3 AND subdivisions=?4 AND identity=?5 AND uncontrolled=?6",args,|r|r.get(0)).map_err(StoreError::from)?;
        if !subject.name_parts.is_empty() {
            connection
                .execute_cached(
                    "UPDATE subjects SET name_parts=?2 WHERE id=?1 AND name_parts=''",
                    params![subject_id, name_parts_column(&subject.name_parts)],
                )
                .map_err(StoreError::from)?;
        }
        subject_id
    })
}

pub(crate) fn link_subjects_at_from(
    connection: &Connection,
    work: i64,
    start: i64,
    subjects: &[NewSubject],
    origin: HeadingSource<'_>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    for (subject, position) in subjects.iter().zip(start..) {
        let subject = as_stored(subject);
        let subject = subject.as_ref();
        let subject_id = subject_of(connection, subject, origin)?;
        connection
            .execute_cached(
                "INSERT INTO work_subjects (work_id, position, subject_id) VALUES (?1, ?2, ?3)",
                params![work, position, subject_id],
            )
            .map_err(StoreError::from)?;
        insert_subject_identifiers(connection, work, position, subject)
            .map_err(StoreError::from)?;
    }
    Ok(())
}

/// The Agent the cataloguer chose from the suggestions, while it still has the row's kind
/// and heading (editing.md, item 43); a row typed over after the choice is a heading.
fn picked_agent(
    connection: &Connection,
    contribution: &NewContribution,
) -> Result<Option<i64>, StoreError> {
    let Some(agent) = contribution.authority else {
        return Ok(None);
    };
    Ok(connection
        .query_row_cached(
            "SELECT id FROM agents WHERE id = ?1 AND kind = ?2 AND heading = ?3",
            params![agent.0, contribution.kind.code(), contribution.heading],
            |row| row.get(0),
        )
        .optional()?)
}

/// The subject with subdivisions of topics only stated as none, as import writes them, so
/// a heading of topics typed with its kinds and the same heading imported are one Subject
/// (editing.md, item 47).
pub(crate) fn as_stored(subject: &NewSubject) -> std::borrow::Cow<'_, NewSubject> {
    if !subject.subdivisions.is_empty()
        && subject
            .subdivisions
            .iter()
            .all(|kind| *kind == SubjectKind::Topic)
    {
        let mut plain = subject.clone();
        plain.subdivisions.clear();
        std::borrow::Cow::Owned(plain)
    } else {
        std::borrow::Cow::Borrowed(subject)
    }
}

/// The Subject the cataloguer chose from the suggestions, while it still has the row's
/// kind, heading and thesaurus (editing.md, item 43).
fn picked_subject(
    connection: &Connection,
    subject: &NewSubject,
) -> Result<Option<i64>, StoreError> {
    let Some(id) = subject.authority else {
        return Ok(None);
    };
    Ok(connection
        .query_row_cached(
            "SELECT subjects.id FROM subjects LEFT JOIN terms ON terms.id = subjects.thesaurus
             WHERE subjects.id = ?1 AND subjects.kind = ?2 AND subjects.heading = ?3
               AND terms.code IS ?4 AND subjects.uncontrolled = ?5",
            params![
                id.0,
                subject.kind.code(),
                subject.heading,
                subject.thesaurus,
                subject.uncontrolled
            ],
            |row| row.get(0),
        )
        .optional()?)
}

/// The agent of the stored Work beside which `contribution` is typed, when one of its
/// contributions names an agent of the same kind and heading (record-creation.md,
/// item 25).
fn shared_agent(
    connection: &Connection,
    origin: HeadingSource<'_>,
    contribution: &NewContribution,
) -> Result<Option<i64>, StoreError> {
    let HeadingSource::Beside(work) = origin else {
        return Ok(None);
    };
    Ok(connection
        .query_row_cached(
            "SELECT agents.id FROM contributions JOIN agents ON agents.id = contributions.agent_id
             WHERE contributions.work_id = ?1 AND agents.kind = ?2 AND agents.heading = ?3
             ORDER BY contributions.position LIMIT 1",
            params![work, contribution.kind.code(), contribution.heading],
            |row| row.get(0),
        )
        .optional()?)
}

/// The subject of the stored Work beside which `subject` is typed, when it has one of the
/// same kind, heading and subdivisions (record-creation.md, item 25).
fn shared_subject(
    connection: &Connection,
    origin: HeadingSource<'_>,
    subject: &NewSubject,
) -> Result<Option<i64>, StoreError> {
    let HeadingSource::Beside(work) = origin else {
        return Ok(None);
    };
    Ok(connection
        .query_row_cached(
            "SELECT subjects.id FROM work_subjects JOIN subjects ON subjects.id = work_subjects.subject_id
             WHERE work_subjects.work_id = ?1 AND subjects.kind = ?2 AND subjects.heading = ?3
               AND subjects.subdivisions = ?4 AND subjects.uncontrolled = ?5
             ORDER BY work_subjects.position LIMIT 1",
            params![
                work,
                subject.kind.code(),
                subject.heading,
                subdivisions_column(&subject.subdivisions),
                subject.uncontrolled
            ],
            |row| row.get(0),
        )
        .optional()?)
}

/// The id of `subject`, which is created when no subject has its kind, heading, thesaurus
/// and subdivisions, and which gets the name parts of `subject` when it has none. Only the
/// backfills of migrations older than local subjects call it, so it never names a term as
/// uncontrolled.
pub(crate) fn subject_id(
    connection: &Connection,
    subject: &NewSubject,
    thesaurus: Option<i64>,
) -> rusqlite::Result<i64> {
    let subdivisions = subdivisions_column(&subject.subdivisions);
    connection.execute_cached(
        "INSERT INTO subjects (kind, heading, thesaurus, subdivisions) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT DO NOTHING",
        params![
            subject.kind.code(),
            subject.heading,
            thesaurus,
            subdivisions
        ],
    )?;
    let id = connection.query_row_cached(
        "SELECT id FROM subjects
         WHERE kind = ?1 AND heading = ?2 AND coalesce(thesaurus, 0) = coalesce(?3, 0)
           AND subdivisions = ?4",
        params![
            subject.kind.code(),
            subject.heading,
            thesaurus,
            subdivisions
        ],
        |row| row.get(0),
    )?;
    // The parts belong to the heading, shared by every Work, like an agent's: a heading
    // typed without them keeps those the subject has.
    if !subject.name_parts.is_empty() {
        connection.execute_cached(
            "UPDATE subjects SET name_parts = ?2 WHERE id = ?1 AND name_parts = ''",
            params![id, name_parts_column(&subject.name_parts)],
        )?;
    }
    Ok(id)
}

/// The kinds of the subdivisions as `subjects.subdivisions` keeps them: their codes,
/// separated by commas.
pub(crate) fn subdivisions_column(kinds: &[SubjectKind]) -> String {
    kinds
        .iter()
        .map(|kind| kind.code().to_string())
        .collect::<Vec<_>>()
        .join(",")
}

/// The kinds `subjects.subdivisions` keeps.
pub(crate) fn subdivisions_of_column(column: &str) -> Result<Vec<SubjectKind>, ReadFailure> {
    column
        .split(',')
        .filter(|code| !code.is_empty())
        .map(|code| {
            // A code that is not a number is no kind either; 0 names no kind.
            let code = code.parse().unwrap_or(0);
            SubjectKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                what: "subject subdivision",
                code,
            })
        })
        .collect()
}

/// Stores an Instance of `work`, under `number` when it comes back.
fn add_instance(
    connection: &Connection,
    work: i64,
    instance: &NewInstance,
    number: Option<InstanceId>,
) -> Result<i64, CommandFailed<WriteRefusal>> {
    // The number is above every Instance's, deleted ones included: the history keeps a
    // deleted Instance's number, so it is never given again (item-batches.md, item 32).
    connection
        .execute_cached(
            "INSERT INTO instances (id, work_id, title, edition, place, publisher, date, extent,
                                    series, opac_hidden)
             VALUES (coalesce(?10, max(coalesce((SELECT max(id) FROM instances), 0),
                         coalesce((SELECT max(id) FROM deleted_instances), 0)) + 1),
                     ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                work,
                instance.title,
                instance.edition,
                instance.place,
                instance.publisher,
                instance.date,
                instance.extent,
                instance.series,
                instance.opac_hidden,
                number.map(|number| number.0)
            ],
        )
        .map_err(StoreError::from)?;
    let instance_id = connection.last_insert_rowid();
    insert_identifiers(connection, instance_id, &instance.identifiers)?;
    insert_notes(connection, instance_id, &instance.notes)?;
    store_description(
        connection,
        EntityRef {
            entity: EntityKind::Instance,
            id: instance_id,
        },
        &crate::statements::without_deposit_pages(connection, &instance.description)?,
    )?;
    Ok(instance_id)
}

pub(crate) fn insert_identifiers(
    connection: &Connection,
    instance: i64,
    identifiers: &[NewIdentifier],
) -> Result<(), StoreError> {
    for (identifier, position) in identifiers.iter().zip(0_i64..) {
        connection.execute_cached(
            "INSERT INTO instance_identifiers (instance_id, position, kind, value, qualifier)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                instance,
                position,
                identifier.kind.code(),
                identifier.value,
                identifier.qualifier
            ],
        )?;
    }
    Ok(())
}

pub(crate) fn insert_notes(
    connection: &Connection,
    instance: i64,
    notes: &[NewNote],
) -> Result<(), StoreError> {
    for (note, position) in notes.iter().zip(0_i64..) {
        connection.execute_cached(
            "INSERT INTO instance_notes (instance_id, position, kind, text)
             VALUES (?1, ?2, ?3, ?4)",
            params![instance, position, note.kind.code(), note.text],
        )?;
        if note.visibility.is_some() {
            connection.execute_cached(
                "INSERT INTO note_visibility(instance_id,position,public) VALUES(?1,?2,?3)",
                params![instance, position, note.is_public()],
            )?;
        }
    }
    Ok(())
}

/// The registry rows an Item points at.
pub(crate) struct Places {
    pub(crate) home: i64,
    pub(crate) holding: i64,
    pub(crate) policy: i64,
    pub(crate) location: Option<i64>,
    pub(crate) collection: Option<i64>,
}

/// Resolves the Koha codes of an imported Item through the edge table (item 23b): an
/// unknown branch or item type refuses it; a shelving location or collection code not
/// seen in its home branch creates the row there.
pub(crate) fn item_codes(
    connection: &Connection,
    item: &ItemData,
) -> Result<Places, CommandFailed<WriteRefusal>> {
    let [home, holding, policy] = required_item_codes(connection, item)?;
    let location = item
        .location
        .as_deref()
        .map(|code| places::place(connection, &places::SUBLOCATIONS, home, code, None))
        .transpose()?;
    let collection = item
        .collection
        .as_deref()
        .map(|code| places::place(connection, &places::COLLECTIONS, home, code, None))
        .transpose()?;
    Ok(Places {
        home,
        holding,
        policy,
        location,
        collection,
    })
}

pub(crate) fn required_item_codes(
    connection: &Connection,
    item: &ItemData,
) -> Result<[i64; 3], CommandFailed<WriteRefusal>> {
    let branch = |code: &str| {
        places::by_code(connection, Coded::Branch, code)?
            .ok_or_else(|| refused(CatalogRefusal::UnknownBranch(code.to_owned())))
    };
    let home = branch(&item.home_branch)?;
    let holding = branch(&item.holding_branch)?;
    let policy = places::by_code(connection, Coded::Policy, &item.item_type)?
        .ok_or_else(|| refused(CatalogRefusal::UnknownItemType(item.item_type.clone())))?;
    Ok([home, holding, policy])
}

/// Recover serial holdings only where a stored barcode still belongs to the source Instance.
pub(crate) fn backfill_item_issues(c: &Connection) -> Result<(), StoreError> {
    let mut sources = c.prepare("SELECT instance_id,record FROM source_records")?;
    let mut rows = sources.query([])?;
    let mut holder = c.prepare("SELECT id FROM items WHERE instance_id=?1 AND barcode=?2")?;
    while let Some(row) = rows.next()? {
        let instance: i64 = row.get(0)?;
        let bytes: Vec<u8> = row.get(1)?;
        let items = elzevir_app::marc_mapping::source_items(&bytes);
        let mut counts = BTreeMap::new();
        for barcode in items.iter().filter_map(|i| i.barcode.as_ref()) {
            *counts.entry(barcode).or_insert(0) += 1;
        }
        for item in &items {
            if (item.issue_statement.is_some()
                || item.enumeration.is_some()
                || item.chronology.is_some())
                && let Some(barcode) = &item.barcode
                && counts.get(barcode) == Some(&1)
                && let Some(id) = holder
                    .query_row(params![instance, barcode], |r| r.get(0))
                    .optional()?
            {
                store_issue(c, ItemId(id), item)?;
            }
        }
    }
    Ok(())
}

/// Gives the Items stored before they had notes the `952$z`, `$x` and `$3` of their source
/// record (item-batches.md, item 20), found by a barcode met once in that record, as
/// [`backfill_item_issues`] finds them. A kind of note the Item already has stays. With
/// `only_parts`, a public or a staff note the library took off since is not brought back.
pub(crate) fn backfill_item_notes(c: &Connection, only_parts: bool) -> Result<(), StoreError> {
    let mut sources = c.prepare("SELECT instance_id,record FROM source_records")?;
    let mut rows = sources.query([])?;
    let mut holder = c.prepare("SELECT id FROM items WHERE instance_id=?1 AND barcode=?2")?;
    while let Some(row) = rows.next()? {
        let instance: i64 = row.get(0)?;
        let bytes: Vec<u8> = row.get(1)?;
        let items = elzevir_app::marc_mapping::source_items(&bytes);
        let mut counts = BTreeMap::new();
        for barcode in items.iter().filter_map(|i| i.barcode.as_ref()) {
            *counts.entry(barcode).or_insert(0) += 1;
        }
        for item in items.iter().filter(|item| !item.notes.is_empty()) {
            if let Some(barcode) = &item.barcode
                && counts.get(barcode) == Some(&1)
                && let Some(id) = holder
                    .query_row(params![instance, barcode], |r| r.get(0))
                    .optional()?
            {
                let subject = EntityRef {
                    entity: EntityKind::Item,
                    id,
                };
                let has = ItemNotes::of(&crate::statements::read_statements(c, subject)?);
                let missing = ItemNotes {
                    public: (item.notes.public.clone())
                        .filter(|_| !only_parts && has.public.is_none()),
                    staff: (item.notes.staff.clone())
                        .filter(|_| !only_parts && has.staff.is_none()),
                    parts: item.notes.parts.clone().filter(|_| has.parts.is_none()),
                };
                store_notes(c, ItemId(id), &missing).map_err(|failed| match failed {
                    CommandFailed::Storage(error) => error,
                    other => StoreError::Sqlite(format!("Item {id} notes: {other}")),
                })?;
            }
        }
    }
    Ok(())
}

pub(crate) fn store_issue(c: &Connection, id: ItemId, item: &ItemData) -> Result<(), StoreError> {
    if item.issue_statement.is_some() || item.enumeration.is_some() || item.chronology.is_some() {
        let before = crate::hold_volumes::of_item(c, id)?;
        c.execute_cached("INSERT INTO item_issues(item_id,enumeration,chronology,statement) VALUES(?1,?2,?3,?4)
        ON CONFLICT(item_id) DO UPDATE SET enumeration=coalesce(excluded.enumeration,enumeration), chronology=coalesce(excluded.chronology,chronology),
         statement=coalesce(excluded.statement,statement)",params![id.0,item.enumeration,item.chronology,item.issue_statement])?;
        crate::hold_volumes::renamed(c, id, before.as_deref())?;
    }
    Ok(())
}

/// Sets the notes an imported Item brings on its statements (item-batches.md, item 20); a
/// note it does not bring stays as it was.
pub(crate) fn store_notes(
    connection: &Connection,
    id: ItemId,
    notes: &ItemNotes,
) -> Result<(), CommandFailed<WriteRefusal>> {
    if notes.is_empty() {
        return Ok(());
    }
    let subject = EntityRef {
        entity: EntityKind::Item,
        id: id.0,
    };
    let current = crate::statements::read_statements(connection, subject)?;
    // The list of pieces that an export told as a note is not a note when it comes back
    // (docs/specs/circulation/kits.md, item 4).
    let mut notes = notes.clone();
    let pieces = elzevir_domain::pieces::told(&elzevir_domain::pieces::pieces_of(&current));
    if notes.parts == pieces {
        notes.parts = None;
    }
    let notes: Vec<Statement> = notes
        .set_on(&current)
        .into_iter()
        .filter(|statement| statement.property == "note")
        .collect();
    crate::statements::replace_property(connection, subject, "note", &notes)
}

/// The notes of the Items of `instance` that have a note statement (item-batches.md,
/// item 19), read by the same rule that writes them.
fn item_notes(
    c: &Connection,
    instance: InstanceId,
) -> Result<BTreeMap<ItemId, ItemNotes>, StoreError> {
    let mut with_notes = c.prepare_cached(
        "SELECT DISTINCT s.subject_id FROM statements s
         JOIN items i ON i.id = s.subject_id
         JOIN ontology_names p ON p.id = s.property AND p.name = 'note'
         WHERE s.subject_kind = 4 AND s.parent IS NULL AND i.instance_id = ?1
         ORDER BY s.subject_id",
    )?;
    let ids = with_notes
        .query_map(params![instance.0], |row| row.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut notes = BTreeMap::new();
    for id in ids {
        let subject = EntityRef {
            entity: EntityKind::Item,
            id,
        };
        let read = ItemNotes::of(&crate::statements::read_statements(c, subject)?);
        if !read.is_empty() {
            notes.insert(ItemId(id), read);
        }
    }
    Ok(notes)
}

/// The content warnings of one Instance, its Work's first. The Work and the Instance are
/// looked up apart: with both in one condition, SQLite walked every note of the catalog.
const CONTENT_WARNINGS: &str = "WITH described (kind, id) AS (
         SELECT 2, work_id FROM instances WHERE id = ?1 UNION ALL SELECT 3, ?1)
     SELECT note.label FROM described
     CROSS JOIN statements note ON note.subject_kind = described.kind
      AND note.subject_id = described.id AND note.parent IS NULL AND note.label IS NOT NULL
     JOIN ontology_names p ON p.id = note.property AND p.name = 'note'
     JOIN statements kind ON kind.parent = note.id
     JOIN ontology_names k ON k.id = kind.property AND k.name = 'noteType'
     WHERE lower(trim(kind.literal)) = ?2
     ORDER BY note.subject_kind, note.position";

/// The content warnings of `instances`, their Works' first (editing.md, item 69).
fn content_warnings(
    c: &Connection,
    instances: &[InstanceId],
) -> Result<BTreeMap<InstanceId, Vec<String>>, StoreError> {
    let mut of_one = c.prepare_cached(CONTENT_WARNINGS)?;
    let mut warnings = BTreeMap::new();
    for instance in instances {
        let found = of_one
            .query_map(params![instance.0, CONTENT_WARNING], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        if !found.is_empty() {
            warnings.insert(*instance, found);
        }
    }
    Ok(warnings)
}

/// Stores an imported Item.
pub(crate) fn add_item(
    connection: &Connection,
    instance: InstanceId,
    item: &ItemData,
) -> Result<ItemId, CommandFailed<WriteRefusal>> {
    let places = item_codes(connection, item)?;
    insert_item(connection, instance, item, &places)
}

/// Stores an Item whose registry rows are known: `item` gives everything but its places.
pub(crate) fn insert_item(
    connection: &Connection,
    instance: InstanceId,
    item: &ItemData,
    places: &Places,
) -> Result<ItemId, CommandFailed<WriteRefusal>> {
    // The number is above every Item's, deleted ones included: the history keeps a
    // deleted Item's number, so it is never given again (item-batches.md, item 27).
    let inserted = connection.execute_cached(
        "INSERT INTO items (id, instance_id, barcode, inventory_number, home_branch,
                            holding_branch, policy_id, call_number, sublocation_id,
                            collection_id, price_cents, replacement_price_cents, copy_number,
                            not_for_loan, damaged, lost, withdrawn, restricted, acquired_on,
                            came_from, replacement_price_on)
         VALUES (max(coalesce((SELECT max(id) FROM items), 0),
                     coalesce((SELECT max(id) FROM deleted_items), 0)) + 1,
                 ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 ?19, ?20)",
        params![
            instance.0,
            item.barcode,
            item.inventory_number,
            places.home,
            places.holding,
            places.policy,
            item.call_number,
            places.location,
            places.collection,
            item.price.map(|m| m.0),
            item.replacement_price.map(|m| m.0),
            item.copy_number,
            item.status.not_for_loan,
            item.status.damaged,
            item.status.lost,
            item.status.withdrawn,
            item.status.restricted,
            item.acquired_on,
            item.origin.came_from,
            item.origin.replacement_price_on
        ],
    );
    match inserted {
        Ok(_) => {
            let id = ItemId(connection.last_insert_rowid());
            store_issue(connection, id, item)?;
            store_notes(connection, id, &item.notes)?;
            crate::item_origin::store_address(connection, id, item.origin.address.as_deref())?;
            Ok(id)
        }
        Err(e) if is_constraint(&e) => Err(refused(CatalogRefusal::BarcodeTaken(
            item.barcode.clone().unwrap_or_default(),
        ))),
        Err(e) => Err(StoreError::from(e).into()),
    }
}

pub(crate) fn lookup(
    connection: &Connection,
    sql: &str,
    code: &str,
) -> Result<Option<i64>, StoreError> {
    Ok(connection
        .query_row(sql, params![code], |row| row.get(0))
        .optional()?)
}

#[derive(Clone, Copy)]
pub(crate) enum HeadingSource<'a> {
    Catalog,
    /// Typed in the catalog beside a stored Work: a heading of that Work's names the same
    /// authority (record-creation.md, item 25).
    Beside(i64),
    Import(Option<&'a str>),
    Retained(&'a str),
}

impl<'a> HeadingSource<'a> {
    pub(crate) fn of(record: &'a NewRecord) -> Self {
        if record.instance.original.is_some()
            || record.instance.origin.is_some()
            || matches!(
                record.items,
                elzevir_app::catalog::RecordItems::Native { .. }
            )
        {
            Self::Import(record.instance.origin.as_deref())
        } else {
            Self::Catalog
        }
    }
}

/// What tells apart Agents or Subjects of the same heading: nothing for an unlinked
/// heading, else its links and the origin of the record.
fn heading_identity(
    source: HeadingSource<'_>,
    links: &[AuthorityLink],
) -> Result<String, StoreError> {
    let origin = match source {
        HeadingSource::Retained(identity) => return Ok(identity.to_owned()),
        // A heading with no authority link is the same Agent or Subject wherever it is
        // written, imported or typed (bibliographic-model.md, items 5 and 6).
        _ if links.is_empty() => return Ok(String::new()),
        HeadingSource::Catalog | HeadingSource::Beside(_) => None,
        HeadingSource::Import(origin) => origin,
    };
    // Linked headings are the same authority when they carry the same links from the
    // same origin, and two authorities when their links differ.
    Ok(serde_json::to_string(&(origin, links))?)
}

/// The term with `code` in `vocabulary`, created with the code as its label if missing.
fn term(connection: &Connection, vocabulary: Vocabulary, code: &str) -> Result<i64, StoreError> {
    connection.execute_cached(
        "INSERT INTO terms (vocabulary, code, label) VALUES (?1, ?2, ?2) ON CONFLICT DO NOTHING",
        params![vocabulary.code(), code],
    )?;
    Ok(connection.query_row_cached(
        "SELECT id FROM terms WHERE vocabulary = ?1 AND code = ?2",
        params![vocabulary.code(), code],
        |row| row.get(0),
    )?)
}

pub(crate) fn optional_term(
    connection: &Connection,
    vocabulary: Vocabulary,
    code: Option<&str>,
) -> Result<Option<i64>, StoreError> {
    code.map(|code| term(connection, vocabulary, code))
        .transpose()
}

impl CatalogReader for ElzevirStore {
    fn instance(&self, id: InstanceId) -> Result<Option<InstanceView>, CatalogReadError> {
        self.readers()
            .read(|c| read_instance(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn withdrawn(&self, id: InstanceId) -> Result<bool, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::withdrawn(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn standing(&self, id: InstanceId) -> Result<InstanceId, CatalogReadError> {
        let named = crate::record_bin::entity(EntityKind::Instance, id.0);
        self.readers()
            .read(|c| crate::record_merge::standing(c, named))
            .map(|stands| InstanceId(stands.id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn items(&self, instance: InstanceId) -> Result<Vec<ItemView>, CatalogReadError> {
        self.readers()
            .read(|c| {
                let mut statement = c.prepare(&format!(
                    "SELECT items.id, barcode, inventory_number, home_branch, policy_id,
                                call_number, sublocation_id, not_for_loan, damaged, lost,
                                withdrawn, restricted, {DUE}, {MOVEMENT}, collection_id,
                                acquired_on,
                                EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = items.id),
                                item_sources.source, items.holding_branch
                         FROM items LEFT JOIN item_sources ON item_sources.item_id = items.id
                         WHERE instance_id = ?1 ORDER BY items.id"
                ))?;
                let mut views = statement
                    .query_map(params![instance.0], |row| {
                        Ok(ItemView {
                            id: ItemId(row.get(0)?),
                            barcode: row.get(1)?,
                            inventory_number: row.get(2)?,
                            home_branch: BranchId(row.get(3)?),
                            holding_branch: BranchId(row.get(18)?),
                            policy: PolicyId(row.get(4)?),
                            call_number: row.get(5)?,
                            location: row.get::<_, Option<i64>>(6)?.map(SublocationId),
                            collection: row.get::<_, Option<i64>>(14)?.map(CollectionId),
                            status: status_at(row, 7)?,
                            due: loaned_until(row, 12)?,
                            movement: movement_at(row, 13)?,
                            acquired_on: row.get(15)?,
                            source: crate::gifts::source_at(row, 17)?,
                            opac_hidden: row.get(16)?,
                            courses: Vec::new(),
                            taken: Vec::new(),
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                crate::course_rules::fill(c, &mut views)?;
                Ok(views)
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn item_notes(
        &self,
        instance: InstanceId,
    ) -> Result<BTreeMap<ItemId, ItemNotes>, CatalogReadError> {
        self.readers()
            .read(|c| item_notes(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn item_addresses(
        &self,
        instance: InstanceId,
    ) -> Result<BTreeMap<ItemId, String>, CatalogReadError> {
        self.readers()
            .read(|c| crate::item_origin::addresses(c, instance))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn content_warnings(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<String>>, CatalogReadError> {
        self.readers()
            .read(|c| content_warnings(c, instances))
            .map_err(|e: StoreError| CatalogReadError(e.to_string()))
    }

    fn work_title(&self, id: WorkId) -> Result<Option<String>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.query_row_cached(
                    "SELECT title FROM works WHERE id = ?1",
                    params![id.0],
                    |row| row.get(0),
                )
                .optional()
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn moving_item(
        &self,
        id: ItemId,
    ) -> Result<Option<elzevir_app::item_move::MovingItem>, CatalogReadError> {
        self.readers()
            .read(|c| crate::item_move::moving_item(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn moving_instance(
        &self,
        id: InstanceId,
    ) -> Result<Option<elzevir_app::instance_move::MovingInstance>, CatalogReadError> {
        self.readers()
            .read(|c| crate::instance_move::moving_instance(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn deletion_preview(
        &self,
        block: EntityRef,
    ) -> Result<Option<elzevir_app::block_deletion::DeletionPreview>, CatalogReadError> {
        self.readers()
            .read(|c| crate::block_deletion::preview(c, block))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn merge_preview(
        &self,
        kept: EntityRef,
        absorbed: EntityRef,
    ) -> Result<Option<elzevir_app::record_merge::MergePreview>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_merge::preview(c, kept, absorbed))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn deletions(
        &self,
        query: &elzevir_app::bin_listing::BinQuery,
    ) -> Result<elzevir_app::bin_listing::BinPage, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::deletions(c, query))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn past_deletions(&self, until: jiff::civil::Date) -> Result<Vec<i64>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::past_deletions(c, until))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn deletion(
        &self,
        deletion: i64,
    ) -> Result<Option<elzevir_app::bin_listing::BinDeletion>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::deletion(c, deletion))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn described(
        &self,
        block: EntityRef,
    ) -> Result<Option<elzevir_app::bin_listing::DescribedBlock>, CatalogReadError> {
        self.readers()
            .read(|c| crate::record_bin::described(c, block))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn series_hub(
        &self,
        id: HubId,
    ) -> Result<Option<elzevir_app::hub_series::SeriesHub>, CatalogReadError> {
        self.readers()
            .read(|c| crate::hub_series::series_hub(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn moving_work(
        &self,
        id: WorkId,
    ) -> Result<Option<elzevir_app::work_move::MovingWork>, CatalogReadError> {
        self.readers()
            .read(|c| crate::work_move::moving_work(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn move_work(
        &self,
        id: WorkId,
    ) -> Result<Option<elzevir_app::instance_move::MoveWork>, CatalogReadError> {
        self.readers()
            .read(|c| crate::instance_move::move_work(c, id))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn public_version(&self, id: InstanceId) -> Result<Option<i64>, CatalogReadError> {
        self.readers()
            .read(|c| {
                c.query_row_cached(
                    "SELECT row_version FROM instances WHERE id = ?1
                        AND NOT EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = ?1)",
                    params![id.0],
                    |row| row.get(0),
                )
                .optional()
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn item_statuses(
        &self,
        instances: &[InstanceId],
        sight: OpacSight,
    ) -> Result<Vec<CopyNow>, CatalogReadError> {
        if instances.is_empty() {
            return Ok(Vec::new());
        }
        // One placeholder per Instance: the values are still bound as parameters.
        let placeholders = vec!["?"; instances.len()].join(", ");
        let seen = match sight {
            OpacSight::Public | OpacSight::Inside => {
                "AND NOT EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = items.id)"
            }
            OpacSight::Exempt | OpacSight::InsideExempt => "",
        };
        let sql = format!(
            "SELECT items.instance_id, not_for_loan, damaged, lost, withdrawn, restricted,
                    {DUE} IS NOT NULL, home_branch, holding_branch, {MOVEMENT}
             FROM items
             WHERE items.instance_id IN ({placeholders}) {seen}
             ORDER BY items.id"
        );
        self.readers()
            .read(|c| {
                let mut statement = c.prepare(&sql)?;
                statement
                    .query_map(
                        rusqlite::params_from_iter(instances.iter().map(|id| id.0)),
                        |row| {
                            Ok(CopyNow {
                                instance: InstanceId(row.get(0)?),
                                home: BranchId(row.get(7)?),
                                holding: BranchId(row.get(8)?),
                                state: ItemState {
                                    status: status_at(row, 1)?,
                                    on_loan: row.get(6)?,
                                    movement: movement_at(row, 9)?,
                                },
                            })
                        },
                    )?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn online_access(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, String>, CatalogReadError> {
        if instances.is_empty() {
            return Ok(BTreeMap::new());
        }
        // One placeholder per Instance: the values are still bound as parameters. Only the
        // top-level `bf:electronicLocator` is the resource itself; one nested in a
        // `bf:supplementaryContent` is a related resource (search-and-record.md, item 22).
        let placeholders = vec!["?"; instances.len()].join(", ");
        let sql = format!(
            "SELECT s.subject_id, s.iri FROM statements s
             JOIN ontology_names p ON p.id = s.property
             WHERE s.parent IS NULL AND s.subject_kind = {} AND s.iri IS NOT NULL
               AND p.name = 'electronicLocator' AND s.subject_id IN ({placeholders})
             ORDER BY s.subject_id, s.position",
            crate::statements::kind_number(EntityKind::Instance)
        );
        let rows = self
            .readers()
            .read(|c| {
                let mut statement = c.prepare(&sql)?;
                statement
                    .query_map(
                        rusqlite::params_from_iter(instances.iter().map(|id| id.0)),
                        |row| Ok((InstanceId(row.get(0)?), row.get::<_, String>(1)?)),
                    )?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))?;
        let mut first = BTreeMap::new();
        for (instance, address) in rows {
            if elzevir_app::description::is_link_address(&address) {
                first.entry(instance).or_insert(address);
            }
        }
        Ok(first)
    }

    /// Nearly every screen asks for these and they seldom change, so they are read once
    /// for each state of the database (docs/performance/2026-12-otimizacao.md, step 5).
    fn codes(&self) -> Result<CodeLists, CatalogReadError> {
        let readers = self.readers();
        // The version first, so a commit after it only makes the next call read again.
        let read = readers.data_version().and_then(|version| {
            self.code_lists
                .get(version, || readers.read(crate::items::code_lists))
        });
        read.map_err(|e| CatalogReadError(e.to_string()))
    }

    fn codes_for_new_items(&self) -> Result<CodeLists, CatalogReadError> {
        let mut codes = self.codes()?;
        codes.not_lent_in_koha = self
            .readers()
            .read(crate::koha_switch_report::not_lent)
            .map_err(|e| CatalogReadError(e.to_string()))?;
        Ok(codes)
    }

    fn koha_instance(&self, biblionumber: u64) -> Result<Option<InstanceId>, CatalogReadError> {
        self.readers()
            .read(|c| crate::koha_addresses::instance(c, biblionumber))
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn koha_places(&self) -> Result<elzevir_app::koha_addresses::KohaPlaces, CatalogReadError> {
        self.readers()
            .read(crate::koha_addresses::places)
            .map_err(|e| CatalogReadError(e.to_string()))
    }

    fn recent_instances(&self, limit: usize) -> Result<Vec<RecentInstance>, CatalogReadError> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.readers()
            .read(|c| {
                // Instance ids grow with creation, so the largest are the newest.
                let mut statement = c.prepare_cached(
                    "SELECT instances.id, instances.title, instances.date,
                            (SELECT agents.heading FROM contributions
                             JOIN agents ON agents.id = contributions.agent_id
                             WHERE contributions.work_id = works.id
                             ORDER BY contributions.position LIMIT 1),
                            COALESCE((SELECT items.call_number FROM items
                                      WHERE items.instance_id = instances.id
                                        AND items.call_number <> ''
                                        AND NOT EXISTS (SELECT 1 FROM opac_hidden_items h
                                                        WHERE h.id = items.id)
                                      ORDER BY items.id LIMIT 1),
                                     works.classification)
                     FROM instances JOIN works ON works.id = instances.work_id
                     WHERE NOT EXISTS (SELECT 1 FROM opac_hidden_instances h
                                       WHERE h.id = instances.id)
                     ORDER BY instances.id DESC LIMIT ?1",
                )?;
                statement
                    .query_map(params![limit], |row| {
                        Ok(RecentInstance {
                            id: InstanceId(row.get(0)?),
                            title: row.get(1)?,
                            date: row.get(2)?,
                            contributor: row.get(3)?,
                            call_number: row.get(4)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }
}

/// The column that says whether an Item of `items` is in transit (1), on the hold shelf
/// (2) or in a kit (3): a hold waiting with it wins over its transfer. Only constants, no outside data.
pub(crate) const MOVEMENT: &str = "CASE
        WHEN EXISTS (SELECT 1 FROM holds WHERE holds.item_id = items.id AND holds.found = 'W')
            THEN 2
        WHEN EXISTS (SELECT 1 FROM transfers
                     WHERE transfers.item_id = items.id AND transfers.arrived_at IS NULL)
            THEN 1
        WHEN EXISTS (SELECT 1 FROM kit_items WHERE kit_items.item_id = items.id) THEN 3
        ELSE 0 END";

/// Until when somebody has the Item of `items`: a patron, or a partner library
/// (docs/specs/circulation/interlibrary-loan.md, item 44).
pub(crate) const DUE: &str = "(SELECT o.due FROM items_out o WHERE o.item_id = items.id)";

/// The [`MOVEMENT`] column at `index`.
pub(crate) fn movement_at(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Movement> {
    Ok(match row.get::<_, i64>(index)? {
        2 => Movement::OnHoldShelf,
        1 => Movement::InTransit,
        3 => Movement::InKit,
        _ => Movement::Shelved,
    })
}

/// The five status columns, starting at `first`.
pub(crate) fn status_at(
    row: &rusqlite::Row<'_>,
    first: usize,
) -> Result<ItemStatus, rusqlite::Error> {
    Ok(ItemStatus {
        not_for_loan: row.get(first)?,
        damaged: row.get(first + 1)?,
        lost: row.get(first + 2)?,
        withdrawn: row.get(first + 3)?,
        restricted: row.get(first + 4)?,
    })
}

/// Until when an Item is on loan, from the due time in column `at`, which is NULL without a
/// loan. A time that cannot be read does not keep the page from opening (listing.md, item 6a).
pub(crate) fn loaned_until(
    row: &rusqlite::Row<'_>,
    at: usize,
) -> Result<Option<LoanedUntil>, rusqlite::Error> {
    Ok(row.get::<_, Option<String>>(at)?.map(|due| {
        elzevir_domain::moment::stored(&due)
            .map_or(LoanedUntil::Unread, |due| LoanedUntil::Day(due.date()))
    }))
}

/// Why reading an Instance failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadFailure {
    #[error(transparent)]
    Sql(#[from] rusqlite::Error),
    #[error("unknown {what} number {code} in the database (newer schema?)")]
    UnknownCode { what: &'static str, code: u8 },
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The Instance's own row and its Work's, if the Instance exists.
fn instance_row(c: &Connection, id: InstanceId) -> Result<Option<InstanceRow>, rusqlite::Error> {
    c.query_row_cached(
        "SELECT works.id, works.title, instances.title, publisher, date, works.hub_id,
                    works.classification, works.summary, works.audience, instances.row_version,
                    works.row_version, instances.opac_hidden, instances.series,
                    instances.place,
                    CASE WHEN EXISTS (SELECT 1 FROM covers WHERE covers.instance_id = instances.id)
                         THEN 'kept'
                         ELSE (SELECT source FROM cover_links
                               WHERE cover_links.instance_id = instances.id) END,
                    works.sort_key,
                    EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = instances.id),
                    instances.edition, instances.extent
             FROM instances JOIN works ON works.id = instances.work_id
             WHERE instances.id = ?1",
        params![id.0],
        |row| {
            Ok(InstanceRow {
                work: row.get(0)?,
                work_title: row.get(1)?,
                title: row.get(2)?,
                publisher: row.get(3)?,
                date: row.get(4)?,
                hub: row.get(5)?,
                classification: row.get(6)?,
                summary: row.get(7)?,
                audience: row.get(8)?,
                version: row.get(9)?,
                work_version: row.get(10)?,
                opac_hidden: row.get(11)?,
                series: row.get(12)?,
                place: row.get(13)?,
                cover: row
                    .get::<_, Option<String>>(14)?
                    .as_deref()
                    .and_then(CoverOrigin::from_code),
                title_key: row.get(15)?,
                hidden: row.get(16)?,
                edition: row.get(17)?,
                extent: row.get(18)?,
            })
        },
    )
    .optional()
}

/// The texts the query gives for `id`, in its order.
fn texts(c: &Connection, sql: &str, id: i64) -> Result<Vec<String>, ReadFailure> {
    let mut statement = c.prepare_cached(sql)?;
    let texts = statement
        .query_map(params![id], |row| row.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(texts)
}

/// The variant forms of the agents of Work `?1`: the headings that merges removed, then the
/// forms of the agent's imported authority record (search-and-record.md, item 26).
const CONTRIBUTOR_FORMS: &str = "SELECT heading FROM (
         SELECT c.position AS place, 0 AS source, v.position AS form, v.heading
         FROM contributions c JOIN agent_variants v ON v.agent_id = c.agent_id
         WHERE c.work_id = ?1
         UNION ALL
         SELECT c.position, 1, v.position, v.heading
         FROM contributions c JOIN authority_nodes n ON n.agent_id = c.agent_id
         JOIN authority_variants v ON v.node_id = n.id
         WHERE c.work_id = ?1)
     ORDER BY place, source, form";

/// The variant forms of the subjects of Work `?1`, as [`CONTRIBUTOR_FORMS`].
const SUBJECT_FORMS: &str = "SELECT heading FROM (
         SELECT s.position AS place, 0 AS source, v.position AS form, v.heading
         FROM work_subjects s JOIN subject_variants v ON v.subject_id = s.subject_id
         WHERE s.work_id = ?1
         UNION ALL
         SELECT s.position, 1, v.position, v.heading
         FROM work_subjects s JOIN authority_nodes n ON n.subject_id = s.subject_id
         JOIN authority_variants v ON v.node_id = n.id
         WHERE s.work_id = ?1)
     ORDER BY place, source, form";

/// The title of `hub` when it is not the Work's own, `work_title`.
fn hub_title(
    c: &Connection,
    hub: Option<i64>,
    work_title: &str,
) -> Result<Option<String>, ReadFailure> {
    let Some(hub) = hub else {
        return Ok(None);
    };
    let title: Option<String> = c
        .prepare_cached("SELECT title FROM hubs WHERE id = ?1")?
        .query_row(params![hub], |row| row.get(0))
        .optional()?;
    Ok(title.filter(|title| title != work_title))
}

fn read_instance(c: &Connection, id: InstanceId) -> Result<Option<InstanceView>, ReadFailure> {
    let Some(row) = instance_row(c, id)? else {
        return Ok(None);
    };
    let work = row.work;
    let contributors = contributors(c, work)?;
    let subjects = coded_list(
        c,
        "SELECT subjects.kind, subjects.heading FROM work_subjects
         JOIN subjects ON subjects.id = work_subjects.subject_id
         WHERE work_id = ?1 ORDER BY position",
        work,
        "subject kind",
        SubjectKind::from_code,
    )?;
    let mut contributor_variants = texts(c, CONTRIBUTOR_FORMS, work)?;
    let mut subject_variants = texts(c, SUBJECT_FORMS, work)?;
    contributor_variants.extend(texts(c, search_terms::OF_CONTRIBUTORS, work)?);
    subject_variants.extend(texts(c, search_terms::OF_SUBJECTS, work)?);
    if relatives::searched(c)? {
        contributor_variants.extend(texts(c, relatives::OF_CONTRIBUTORS, work)?);
        subject_variants.extend(texts(c, relatives::OF_SUBJECTS, work)?);
    }
    let identifiers = coded_list(
        c,
        "SELECT kind, value FROM instance_identifiers WHERE instance_id = ?1 ORDER BY position",
        id.0,
        "identifier kind",
        IdentifierKind::from_code,
    )?;
    let notes = coded_list(
        c,
        "SELECT kind, text FROM instance_notes LEFT JOIN note_visibility USING(instance_id,position) WHERE instance_id = ?1 AND coalesce(public, kind != 3) ORDER BY position",
        id.0,
        "note kind",
        NoteKind::from_code,
    )?;
    let relations = work_relations(c, work)?;
    let mut statement = c.prepare(
        "SELECT terms.code FROM work_languages JOIN terms ON terms.id = work_languages.language
         WHERE work_id = ?1 ORDER BY position",
    )?;
    let languages = statement
        .query_map(params![work], |row| row.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    let described = described_texts(c, work, id.0, row.extent.as_deref())?;
    let mut chain_titles: Vec<String> = hub_title(c, row.hub, &row.work_title)?
        .into_iter()
        .collect();
    chain_titles.extend(described.chain_titles);
    let hosts = crate::host_view::hosts(c, id)?;
    Ok(Some(InstanceView {
        id,
        version: row.version,
        work: WorkId(work),
        work_version: row.work_version,
        work_title: row.work_title,
        title_key: row.title_key,
        hub: row.hub.map(HubId),
        material: described.material,
        relations,
        title: row.title,
        other_titles: described.other_titles,
        chain_titles,
        series: row.series,
        series_titles: described.series_titles,
        edition: row.edition,
        extent: row.extent,
        place: row.place,
        publisher: row.publisher,
        date: row.date,
        classification: row.classification,
        summary: row.summary,
        audience: row.audience,
        genres: described.genres,
        audience_codes: described.audience_codes,
        supplements: described.supplements,
        original_languages: described.original_languages,
        contributors,
        subjects,
        contributor_variants,
        subject_variants,
        identifiers,
        notes,
        cancelled_numbers: described.cancelled_numbers,
        typed_notes: described.typed_notes,
        content_warnings: described.content_warnings,
        other_summaries: described.other_summaries,
        physical: described.physical,
        details: described.details,
        languages,
        hosts: elzevir_app::host_view::indexed_hosts(&hosts.entries),
        electronic_locations: described.electronic_locations,
        opac_hidden: row.opac_hidden,
        hidden_by_rule: row.hidden && !row.opac_hidden,
        cover: row.cover,
    }))
}

/// What a record page reads from the statements of a Work and of its Instance.
struct Described {
    /// The other titles (bibframe-completo.md, item 29, part 5a).
    other_titles: Vec<String>,
    /// The titles before and after the Work (linking-entries.md, item 12), then those of its
    /// original, its other editions and related works (search.md, item 2).
    chain_titles: Vec<String>,
    /// The Instance's cancelled and wrong numbers (cancelled-numbers.md, item 1).
    cancelled_numbers: Vec<(IdentifierKind, String)>,
    /// The typed notes the public reads (item 29, part 5b; opac-visibility.md, item 11b).
    typed_notes: Vec<elzevir_app::description::TypedNote>,
    /// The content warnings (editing.md, item 69).
    content_warnings: Vec<String>,
    /// The Work's summaries after the first.
    other_summaries: Vec<String>,
    /// The physical description.
    physical: Option<String>,
    /// "More details" of the OPAC (search-and-record.md, item 7b).
    details: Vec<elzevir_app::description::PublicDetail>,
    /// The content and carrier (item 15).
    material: Material,
    /// The Work's genres and forms (item 17b).
    genres: Vec<String>,
    /// The titles of the Work's series (advanced-search.md, item 21).
    series_titles: Vec<String>,
    /// The Work's coded audiences (advanced-search.md, item 25).
    audience_codes: Vec<String>,
    /// The Work's supplementary contents (advanced-search.md, item 27).
    supplements: Vec<String>,
    /// The languages of the Work's original (advanced-search.md, item 29).
    original_languages: Vec<String>,
    /// The Instance's electronic locations (search-and-record.md, item 22).
    electronic_locations: Vec<elzevir_app::description::ElectronicLocation>,
}

fn described_texts(
    c: &Connection,
    work: i64,
    instance: i64,
    extent: Option<&str>,
) -> Result<Described, ReadFailure> {
    let described = |entity, id| crate::statements::read_description(c, EntityRef { entity, id });
    let both = [
        &described(EntityKind::Work, work)?,
        &described(EntityKind::Instance, instance)?,
    ];
    Ok(Described {
        other_titles: elzevir_app::description::other_titles(&both),
        chain_titles: elzevir_app::linking::chain_titles(both[0])
            .into_iter()
            .chain(elzevir_app::linking::original_titles(both[0]))
            .collect(),
        cancelled_numbers: elzevir_app::marc_mapping::cancelled_numbers(both[1]),
        typed_notes: elzevir_app::description::public_typed_notes(&both),
        content_warnings: elzevir_app::description::content_warnings(&both),
        other_summaries: elzevir_app::description::other_summaries(both[0]),
        physical: elzevir_app::description::physical_description(extent, both[1]),
        details: elzevir_app::description::public_details(&both),
        material: material_of(both[0], both[1]),
        genres: elzevir_app::description::genres(both[0]),
        series_titles: elzevir_app::description::series_titles(both[0]),
        audience_codes: elzevir_app::description::concept_codes(
            both[0],
            "intendedAudience",
            "maudience",
        ),
        supplements: elzevir_app::description::concept_codes(
            both[0],
            "supplementaryContent",
            "msupplcont",
        ),
        original_languages: elzevir_app::description::original_languages(both[0]),
        electronic_locations: elzevir_app::description::electronic_locations(both[1]),
    })
}

/// The content and carrier that a Work and its Instance describe (item 15).
pub(crate) fn material(c: &Connection, work: i64, instance: i64) -> Result<Material, StoreError> {
    let described = |entity, id| crate::statements::read_description(c, EntityRef { entity, id });
    Ok(material_of(
        &described(EntityKind::Work, work)?,
        &described(EntityKind::Instance, instance)?,
    ))
}

/// The columns of one Instance and its Work.
struct InstanceRow {
    edition: Option<String>,
    extent: Option<String>,
    work: i64,
    work_title: String,
    title_key: String,
    title: String,
    publisher: Option<String>,
    date: Option<String>,
    hub: Option<i64>,
    classification: Option<String>,
    summary: Option<String>,
    audience: Option<String>,
    version: i64,
    work_version: i64,
    opac_hidden: bool,
    series: Option<String>,
    place: Option<String>,
    cover: Option<CoverOrigin>,
    /// Hidden from the public, by the flag or by the rules.
    hidden: bool,
}

pub(crate) fn work_relations(
    c: &Connection,
    work: i64,
) -> Result<Vec<(WorkRelationKind, WorkId)>, ReadFailure> {
    let mut statement = c.prepare(
        "SELECT kind, related_work_id FROM work_relations WHERE work_id = ?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map(params![work], |row| {
            Ok((row.get::<_, u8>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(code, related)| {
            WorkRelationKind::from_code(code)
                .map(|kind| (kind, WorkId(related)))
                .ok_or(ReadFailure::UnknownCode {
                    what: "work relation kind",
                    code,
                })
        })
        .collect()
}

/// The contributors of Work `work`, in order, each with its role as the record gives it.
fn contributors(c: &Connection, work: i64) -> Result<Vec<Contributor>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT agents.kind, agents.heading, terms.code, contributions.role_term
         FROM contributions JOIN agents ON agents.id = contributions.agent_id
         LEFT JOIN terms ON terms.id = contributions.role
         WHERE work_id = ?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map(params![work], |row| {
            Ok((row.get::<_, u8>(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(code, name, role, role_term)| {
            let kind = AgentKind::from_code(code).ok_or(ReadFailure::UnknownCode {
                what: "agent kind",
                code,
            })?;
            Ok(Contributor {
                kind,
                name,
                role,
                role_term,
            })
        })
        .collect()
}

/// Rows of `(stable number, text)` for one parent id, with the number decoded.
fn coded_list<T>(
    c: &Connection,
    sql: &str,
    parent: i64,
    what: &'static str,
    decode: fn(u8) -> Option<T>,
) -> Result<Vec<(T, String)>, ReadFailure> {
    let mut statement = c.prepare(sql)?;
    let rows = statement
        .query_map(params![parent], |row| {
            Ok((row.get::<_, u8>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter()
        .map(|(code, text)| {
            decode(code)
                .map(|value| (value, text))
                .ok_or(ReadFailure::UnknownCode { what, code })
        })
        .collect()
}

#[cfg(test)]
mod content_warning_tests {
    use super::*;
    use crate::{ElzevirHandler, StoreConfig};

    #[test]
    fn warnings_come_from_the_index_of_the_record_the_work_first() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("warnings.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        let c = Connection::open(&path).unwrap();
        // Two Works, each with its Instance: the second has no warning. The notes of the
        // first: a warning on the Instance, two on the Work, and one of another type.
        c.execute_batch(
            "INSERT INTO works (id, title) VALUES (1, 'O farol'), (2, 'A ponte');
             INSERT INTO instances (id, work_id, title) VALUES (7, 1, 'O farol'), (8, 2, 'A ponte');
             INSERT OR IGNORE INTO ontology_names (name) VALUES ('note'), ('noteType'), ('Note');
             CREATE TEMP TABLE of AS SELECT
                 (SELECT id FROM ontology_names WHERE name = 'note') AS note,
                 (SELECT id FROM ontology_names WHERE name = 'noteType') AS type,
                 (SELECT id FROM ontology_names WHERE name = 'Note') AS class;
             INSERT INTO statements (id, subject_kind, subject_id, position, property, class, label)
             SELECT v.column1, v.column2, v.column3, v.column4, note, class, v.column5 FROM of,
                 (VALUES (1, 3, 7, 0, 'of the Instance'), (2, 2, 1, 1, 'second of the Work'),
                         (3, 2, 1, 0, 'first of the Work'), (4, 2, 1, 2, 'a summary'),
                         (5, 2, 7, 0, 'of another Work'), (6, 2, 2, 0, 'no type')) v;
             INSERT INTO statements (parent, position, property, literal)
             SELECT v.column1, 0, type, v.column2 FROM of,
                 (VALUES (1, 'content warning'), (2, ' Content Warning '), (3, 'content warning'),
                         (4, 'summary'), (5, 'content warning')) v;",
        )
        .unwrap();
        let found = content_warnings(&c, &[InstanceId(7), InstanceId(8)]).unwrap();
        let of_the_first = ["first of the Work", "second of the Work", "of the Instance"];
        assert_eq!(
            found,
            [(InstanceId(7), of_the_first.map(str::to_owned).to_vec())].into()
        );

        // Read for each line of the results, so it never walks the notes of the whole catalog.
        let steps: Vec<String> = c
            .prepare(&format!("EXPLAIN QUERY PLAN {CONTENT_WARNINGS}"))
            .unwrap()
            .query_map(params![7, CONTENT_WARNING], |row| row.get(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            steps
                .iter()
                .any(|step| step.contains("SEARCH note USING INDEX statements_of_subject")),
            "{steps:?}"
        );
    }
}
