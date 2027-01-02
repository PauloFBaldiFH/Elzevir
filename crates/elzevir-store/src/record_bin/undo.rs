// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last save of a block (docs/specs/catalog/undo.md): every save keeps the image
//! of its blocks before and after it, and `catalog.undo_save` writes back what it changed.

use std::collections::{BTreeSet, HashSet};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, InstanceChange, WorkChange,
};
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::entity_image::{EntityImage, InstanceImage, ItemImage, WorkImage};
use elzevir_app::listing::FamilyHead;
use elzevir_app::record_bin::Unfit;
use elzevir_app::undo::{
    InstancePart, ItemPart, Left, LeftWhy, Parts, UndoRefusal, UndoSave, Undone, WorkPart, parts,
    renamed_authority, saved_blocks, to_undo,
};
use elzevir_domain::catalog::{BranchId, HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use super::fitting::{self, Unfits};
use super::restore::{
    Checked, Places, hub_again, name_contributors, name_edition_contributors, name_edition_places,
    name_subjects, places, rejoin_saved_lists,
};
use super::{entity, image, renaming, unread};
use crate::cached::CachedStatements;
use crate::catalog::{record_changed, refused};
use crate::editing::{apply_instance_change, apply_work_change, bump, instances_of};
use crate::statements::{current_version, kind_number, kind_of, store_description};
use crate::{CommandFailed, StoreError, WriteTx, title_order};
use crate::{edition_contributions, edition_places};

/// The images of the blocks a command is about to save.
pub(crate) struct Before {
    blocks: Vec<EntityImage>,
    names: renaming::Names,
}

/// Takes the images of the blocks `command` saves, before it runs: none when it is not a
/// save. A block that does not exist is the command's to refuse.
pub(crate) fn before(tx: &WriteTx<'_>, command: &CatalogCommand) -> Result<Before, StoreError> {
    let connection = tx.connection();
    let blocks = match command {
        CatalogCommand::UndoSave(undo) => rows_of(connection, undo.save)?
            .into_iter()
            .map(|row| row.block)
            .collect(),
        command => saved_blocks(command).unwrap_or_default(),
    };
    let mut images = Vec::with_capacity(blocks.len());
    for block in blocks {
        images.extend(taken(connection, block)?);
    }
    Ok(Before {
        blocks: images,
        names: renaming::before(connection, command)?,
    })
}

/// Keeps what the save changed (item 3).
pub(crate) fn keep(tx: &WriteTx<'_>, before: Before) -> Result<(), StoreError> {
    let connection = tx.connection();
    renaming::keep(tx, before.names)?;
    for before in before.blocks {
        let block = before.entity();
        let Some(after) = taken(connection, block)? else {
            continue;
        };
        if parts(&before, &after).is_none_or(|parts| parts.is_empty()) {
            continue;
        }
        connection.execute_cached(
            "INSERT INTO last_saves (entity_kind, entity_id, audit_seq, before, after)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (entity_kind, entity_id) DO UPDATE SET
                 audit_seq = excluded.audit_seq, before = excluded.before,
                 after = excluded.after",
            params![
                kind_number(block.entity),
                block.id,
                tx.audit_seq(),
                before.encode()?,
                after.encode()?
            ],
        )?;
    }
    Ok(())
}

/// The image of `block` now, or `None` when it is not in the catalog.
fn taken(connection: &Connection, block: EntityRef) -> Result<Option<EntityImage>, StoreError> {
    if current_version(connection, block)?.is_none() {
        return Ok(None);
    }
    Ok(Some(match block.entity {
        EntityKind::Hub => EntityImage::Hub(image::hub(connection, HubId(block.id))?),
        EntityKind::Work => EntityImage::Work(Box::new(
            image::work(connection, WorkId(block.id)).map_err(unread)?,
        )),
        EntityKind::Instance => EntityImage::Instance(Box::new(
            image::instance(connection, InstanceId(block.id)).map_err(unread)?,
        )),
        EntityKind::Item => EntityImage::Item(Box::new(image::item(connection, ItemId(block.id))?)),
    }))
}

/// A row of `last_saves`.
struct Row {
    block: EntityRef,
    save: i64,
    before: String,
    after: String,
}

fn row(row: &rusqlite::Row<'_>) -> rusqlite::Result<(i64, i64, i64, String, String)> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

fn named(
    (kind, id, save, before, after): (i64, i64, i64, String, String),
) -> Result<Row, StoreError> {
    Ok(Row {
        block: entity(kind_of(kind)?, id),
        save,
        before,
        after,
    })
}

/// The blocks whose last save is `save`.
fn rows_of(connection: &Connection, save: i64) -> Result<Vec<Row>, StoreError> {
    let mut rows = connection.prepare_cached(
        "SELECT entity_kind, entity_id, audit_seq, before, after FROM last_saves
         WHERE audit_seq = ?1 ORDER BY entity_kind, entity_id",
    )?;
    let rows = rows
        .query_map(params![save], row)?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter().map(named).collect()
}

/// The last save of `block`.
fn row_of(connection: &Connection, block: EntityRef) -> Result<Option<Row>, StoreError> {
    connection
        .query_row_cached(
            "SELECT entity_kind, entity_id, audit_seq, before, after FROM last_saves
             WHERE entity_kind = ?1 AND entity_id = ?2",
            params![kind_number(block.entity), block.id],
            row,
        )
        .optional()?
        .map(named)
        .transpose()
}

fn decoded(block: EntityRef, text: &str) -> Result<EntityImage, StoreError> {
    EntityImage::decode(text).map_err(|error| {
        StoreError::Sqlite(format!(
            "the last save of {:?} {} cannot be read: {error}",
            block.entity, block.id
        ))
    })
}

/// The command of `save` in the log: for an undoing, that of the save it undid, which wrote
/// the same.
pub(super) fn saving(
    connection: &Connection,
    save: i64,
) -> Result<Option<CatalogCommand>, StoreError> {
    let mut save = save;
    loop {
        let command: Option<String> = connection
            .query_row_cached(
                "SELECT command FROM audit_log WHERE seq = ?1",
                params![save],
                |row| row.get(0),
            )
            .optional()?;
        // A command this version cannot read is not one of its saves.
        let Some(WriteCommand::Catalog(command)) =
            command.and_then(|text| serde_json::from_str(&text).ok())
        else {
            return Ok(None);
        };
        match command {
            // An undoing names an earlier entry, so this ends.
            CatalogCommand::UndoSave(undo) if undo.save < save => save = undo.save,
            command => return Ok(Some(command)),
        }
    }
}

/// The command that changed `block` after `save`, one of the catalog before any other.
fn changed_by(
    connection: &Connection,
    block: EntityRef,
    save: i64,
) -> Result<Option<i64>, StoreError> {
    let newest = |block: EntityRef| {
        connection
            .query_row_cached(
                "SELECT l.seq FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
                 WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND e.audit_seq > ?3
                 ORDER BY l.kind LIKE 'catalog.%' DESC, l.seq DESC LIMIT 1",
                params![kind_number(block.entity), block.id, save],
                |row| row.get(0),
            )
            .optional()
    };
    let found = newest(block)?;
    if found.is_some() || block.entity != EntityKind::Item {
        return Ok(found);
    }
    // A batch over whole records is only in the history of the records.
    let instance: Option<i64> = connection
        .query_row_cached(
            "SELECT instance_id FROM items WHERE id = ?1",
            params![block.id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match instance {
        Some(instance) => newest(entity(EntityKind::Instance, instance))?,
        None => None,
    })
}

/// A block that goes back: as it is, as it was, and the parts to write.
struct Back {
    now: EntityImage,
    before: EntityImage,
    parts: Parts,
}

/// What a save's blocks can do.
#[derive(Default)]
struct Plan {
    back: Vec<Back>,
    left: Vec<Left>,
}

fn plan(connection: &Connection, save: i64, blocks: Vec<EntityRef>) -> Result<Plan, StoreError> {
    let mut plan = Plan::default();
    for block in blocks {
        let Some(now) = taken(connection, block)? else {
            let why = LeftWhy::Gone;
            plan.left.push(Left { block, why });
            continue;
        };
        let Some(row) = row_of(connection, block)? else {
            continue;
        };
        // An earlier save is the last one that changed this block: this one left it alone.
        if row.save < save {
            continue;
        }
        if row.save > save {
            let why = LeftWhy::Changed(Some(row.save));
            plan.left.push(Left { block, why });
            continue;
        }
        let before = decoded(block, &row.before)?;
        let after = decoded(block, &row.after)?;
        if let Some(parts) = to_undo(&before, &after, &now) {
            plan.back.push(Back { now, before, parts });
        } else {
            let why = LeftWhy::Changed(changed_by(connection, block, save)?);
            plan.left.push(Left { block, why });
        }
    }
    Ok(plan)
}

/// `catalog.undo_save`.
pub(crate) fn undo_save(tx: &WriteTx<'_>, command: UndoSave) -> Checked<CatalogOutput> {
    let connection = tx.connection();
    let save = command.save;
    let nothing = || refused(CatalogRefusal::Undo(UndoRefusal::NothingKept(save)));
    let saving = saving(connection, save)?.ok_or_else(nothing)?;
    if let Some(authority) = renamed_authority(&saving) {
        return Ok(CatalogOutput::Undone(renaming::undo(tx, save, authority)?));
    }
    let blocks = saved_blocks(&saving).ok_or_else(nothing)?;
    let known: HashSet<EntityRef> = blocks.iter().copied().collect();
    let Plan { back, mut left } = plan(connection, save, blocks)?;
    let mut unfits = Unfits::default();
    let mut done = Vec::with_capacity(back.len());
    let mut items = Vec::new();
    // The records to raise and reindex, each once.
    let mut records = BTreeSet::new();
    let mut titled = Vec::new();
    let mut moved = Vec::new();
    for Back { now, before, parts } in back {
        let block = now.entity();
        match (before, parts) {
            (EntityImage::Hub(before), Parts::Hub(_)) => {
                describe(connection, block, &before.description, &mut unfits)?;
                bump(
                    connection,
                    "UPDATE hubs SET row_version = row_version + 1 WHERE id = ?1
                     RETURNING row_version",
                    block.id,
                )?;
            }
            (EntityImage::Work(before), Parts::Work(parts)) => {
                undo_work(connection, &before, &parts, save, &mut unfits)?;
                if let EntityImage::Work(now) = &now
                    && parts.contains(&WorkPart::Hub)
                {
                    moved.push((before.id, now.hub));
                    done.push(block);
                    continue;
                }
                bump(
                    connection,
                    "UPDATE works SET row_version = row_version + 1 WHERE id = ?1
                     RETURNING row_version",
                    block.id,
                )?;
                records.extend(instances_of(connection, before.id)?);
            }
            (EntityImage::Instance(before), Parts::Instance(parts)) => {
                undo_instance(connection, &before, &parts, save, &mut unfits)?;
                records.insert(before.id);
                if parts.contains(&InstancePart::Title) {
                    titled.push(before.id);
                }
            }
            (EntityImage::Item(before), Parts::Item(parts)) => {
                if let EntityImage::Item(now) = now {
                    items.push(ItemBack {
                        target: target(*now, &before, &parts),
                        parts,
                    });
                }
                continue;
            }
            // `to_undo` pairs an image with the parts of its own kind.
            _ => continue,
        }
        done.push(block);
    }
    let mut of_items = Vec::new();
    for item in undo_items(connection, items, save, &mut unfits, &mut left)? {
        done.push(entity(EntityKind::Item, item.id.0));
        of_items.push(item.instance);
        records.insert(item.instance);
    }
    if done.is_empty() {
        return Err(if left.is_empty() {
            nothing()
        } else {
            refused(CatalogRefusal::Undo(UndoRefusal::AllLeft(left)))
        });
    }
    for record in records {
        record_changed(tx, record)?;
    }
    let mut hubs = Vec::new();
    for (work, left) in moved {
        hubs.extend(crate::work_move::show_moved(tx, work, left)?);
    }
    for instance in titled {
        // A part's document holds its host's title (parts-and-host.md, item 25).
        crate::host_links::reindex_parts(tx, instance)?;
    }
    of_items.sort_unstable();
    of_items.dedup();
    Ok(CatalogOutput::Undone(Undone {
        save,
        blocks: done,
        authority: None,
        records: of_items,
        hubs,
        left,
        created: created(connection, save, &known)?,
        unfit: unfits.into_vec(),
    }))
}

/// The Items in the history of `save` that were not there before it and still are.
fn created(
    connection: &Connection,
    save: i64,
    known: &HashSet<EntityRef>,
) -> Result<Vec<ItemId>, StoreError> {
    let mut statement = connection.prepare_cached(
        "SELECT i.id FROM audit_entities e JOIN items i ON i.id = e.entity_id
         JOIN audit_log l ON l.seq = e.audit_seq
         WHERE e.audit_seq = ?1 AND e.entity_kind = 4 AND l.kind = 'catalog.save_items'
         ORDER BY i.id",
    )?;
    let items = statement
        .query_map(params![save], |row| row.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;
    Ok(items
        .into_iter()
        .filter(|id| !known.contains(&entity(EntityKind::Item, *id)))
        .map(ItemId)
        .collect())
}

fn describe(
    connection: &Connection,
    block: EntityRef,
    was: &Description,
    unfits: &mut Unfits,
) -> Checked<()> {
    let description = fitting::description(connection, block.entity, was, unfits)?;
    store_description(connection, block, &description)
}

fn storage(error: impl Into<StoreError>) -> CommandFailed<WriteRefusal> {
    error.into().into()
}

fn undo_work(
    connection: &Connection,
    before: &WorkImage,
    parts: &[WorkPart],
    save: i64,
    unfits: &mut Unfits,
) -> Checked<()> {
    let id = before.id;
    for part in parts {
        let change = match part {
            WorkPart::Title => WorkChange::Title(before.title.clone()),
            WorkPart::Classification => WorkChange::Classification {
                number: before.classification.clone(),
                scheme: before.classification_scheme.clone(),
            },
            WorkPart::Summary => WorkChange::Summary(before.summary.clone()),
            WorkPart::Audience => WorkChange::Audience(before.audience.clone()),
            WorkPart::Languages => WorkChange::Languages(before.languages.clone()),
            WorkPart::Relations => WorkChange::Relations(fitting::relations(
                connection,
                before.id,
                &before.relations,
                unfits,
            )?),
            WorkPart::Contributions => {
                connection
                    .execute_cached(
                        "DELETE FROM contributions WHERE work_id = ?1",
                        params![id.0],
                    )
                    .map_err(storage)?;
                name_contributors(connection, before, save, unfits)?;
                continue;
            }
            WorkPart::Subjects => {
                connection
                    .execute_cached(
                        "DELETE FROM work_subjects WHERE work_id = ?1",
                        params![id.0],
                    )
                    .map_err(storage)?;
                name_subjects(connection, before, save, unfits)?;
                continue;
            }
            WorkPart::Description => {
                let block = entity(EntityKind::Work, id.0);
                describe(connection, block, &before.description, unfits)?;
                continue;
            }
            WorkPart::Hub => {
                back_to_hub(connection, before, unfits)?;
                continue;
            }
        };
        apply_work_change(connection, id, &change)?;
        if *part == WorkPart::Title {
            // Writing a title forgets its initial article (title-order.md).
            title_order::count_work(connection, id, before.nonsort)?;
        }
    }
    Ok(())
}

/// Puts a Work back in the Hub it had, which comes back from the bin with it, or in none, with
/// its own places in saved lists (moving.md, item 38).
fn back_to_hub(connection: &Connection, before: &WorkImage, unfits: &mut Unfits) -> Checked<()> {
    let hub = match before.hub {
        Some(hub) => hub_again(connection, hub, unfits)?,
        None => None,
    };
    crate::work_move::set_hub(connection, before.id, hub)?;
    let head = FamilyHead::Work(before.id).name();
    if let Some(hub) = hub {
        // The lists it was in by itself keep it; the ones it entered since are of its Hub now.
        let mut own = Vec::new();
        for place in &before.saved_lists {
            let taken = connection
                .execute_cached(
                    "DELETE FROM saved_list_families
                     WHERE head = ?1 AND list_id IN (SELECT id FROM saved_lists WHERE name = ?2)",
                    params![head, place.list],
                )
                .map_err(storage)?;
            own.extend((taken > 0).then(|| place.clone()));
        }
        crate::work_move::leave_places(
            connection,
            FamilyHead::Work(before.id),
            FamilyHead::Hub(hub),
        )?;
        rejoin_saved_lists(connection, &head, &own, unfits)?;
    } else if before.hub.is_none() {
        rejoin_saved_lists(connection, &head, &before.saved_lists, unfits)?;
    }
    Ok(())
}

/// Writes `parts` of `image` to its Work, without touching its version; what no longer fits.
/// `since` is the audit entry of the image: an authority number given to another later is
/// not the one it names.
pub(crate) fn write_work(
    connection: &Connection,
    image: &WorkImage,
    parts: &[WorkPart],
    since: i64,
) -> Checked<Vec<Unfit>> {
    let mut unfits = Unfits::default();
    undo_work(connection, image, parts, since, &mut unfits)?;
    Ok(unfits.into_vec())
}

/// Writes `parts` of `image` to its Instance, without touching its version; what no longer
/// fits. `since` is as in [`write_work`].
pub(crate) fn write_instance(
    connection: &Connection,
    image: &InstanceImage,
    parts: &[InstancePart],
    since: i64,
) -> Checked<Vec<Unfit>> {
    let mut unfits = Unfits::default();
    undo_instance(connection, image, parts, since, &mut unfits)?;
    Ok(unfits.into_vec())
}

fn undo_instance(
    connection: &Connection,
    before: &InstanceImage,
    parts: &[InstancePart],
    since: i64,
    unfits: &mut Unfits,
) -> Checked<()> {
    for part in parts {
        let change = match part {
            InstancePart::Title => InstanceChange::Title(before.title.clone()),
            InstancePart::Edition => InstanceChange::Edition(before.edition.clone()),
            InstancePart::Place => InstanceChange::Place(before.place.clone()),
            InstancePart::Publisher => InstanceChange::Publisher(before.publisher.clone()),
            InstancePart::Date => InstanceChange::Date(before.date.clone()),
            InstancePart::Extent => InstanceChange::Extent(before.extent.clone()),
            InstancePart::Series => InstanceChange::Series(before.series.clone()),
            InstancePart::OpacHidden => InstanceChange::OpacHidden(before.opac_hidden),
            InstancePart::Identifiers => InstanceChange::Identifiers(before.identifiers.clone()),
            InstancePart::Notes => InstanceChange::Notes(before.notes.clone()),
            InstancePart::Contributions => {
                edition_contributions::clear(connection, before.id)?;
                name_edition_contributors(connection, before, since, unfits)?;
                continue;
            }
            InstancePart::Places => {
                edition_places::clear(connection, before.id)?;
                name_edition_places(connection, before, since, unfits)?;
                continue;
            }
            InstancePart::Description => {
                let block = entity(EntityKind::Instance, before.id.0);
                describe(connection, block, &before.description, unfits)?;
                continue;
            }
        };
        apply_instance_change(connection, before.id, &change)?;
        if *part == InstancePart::Title {
            title_order::count_instance(connection, before.id, before.nonsort)?;
        }
    }
    Ok(())
}

/// An Item that goes back, as it will be.
struct ItemBack {
    target: ItemImage,
    parts: Vec<ItemPart>,
}

/// `now` with `parts` as they were.
fn target(mut now: ItemImage, before: &ItemImage, parts: &[ItemPart]) -> ItemImage {
    for part in parts {
        match part {
            ItemPart::Barcode => now.barcode.clone_from(&before.barcode),
            ItemPart::InventoryNumber => now.inventory_number.clone_from(&before.inventory_number),
            ItemPart::Shelf => {
                now.home_branch.clone_from(&before.home_branch);
                now.sublocation.clone_from(&before.sublocation);
                now.collection.clone_from(&before.collection);
            }
            ItemPart::HoldingBranch => now.holding_branch.clone_from(&before.holding_branch),
            ItemPart::Policy => now.policy.clone_from(&before.policy),
            ItemPart::CallNumber => now.call_number.clone_from(&before.call_number),
            ItemPart::CopyNumber => now.copy_number.clone_from(&before.copy_number),
            ItemPart::Price => now.price = before.price,
            ItemPart::ReplacementPrice => now.replacement_price = before.replacement_price,
            ItemPart::Description => now.description.clone_from(&before.description),
        }
    }
    now
}

/// Items an import wrote over, as they go back (undoing-an-import.md, item 19).
#[derive(Default)]
pub(crate) struct ItemsBack {
    items: Vec<ItemBack>,
    /// The first entry of the log that wrote one of them.
    since: Option<i64>,
}

impl ItemsBack {
    /// Adds the Item that is `now`, of which `parts` go back to what `before` says; `since` is
    /// the entry that wrote it.
    pub(crate) fn add(
        &mut self,
        now: ItemImage,
        before: &ItemImage,
        parts: Vec<ItemPart>,
        since: i64,
    ) {
        self.items.push(ItemBack {
            target: target(now, before, &parts),
            parts,
        });
        self.since = Some(self.since.map_or(since, |first| first.min(since)));
    }

    /// Why one of them cannot go back, if one cannot.
    pub(crate) fn first_left(self, connection: &Connection) -> Result<Option<LeftWhy>, StoreError> {
        let mut left = Vec::new();
        fitting_items(connection, self.items, self.since.unwrap_or(0), &mut left)?;
        Ok(left.into_iter().next().map(|left| left.why))
    }

    /// Writes them; whether all of all of them went back.
    pub(crate) fn write(self, connection: &Connection) -> Checked<bool> {
        let (mut unfits, mut left) = (Unfits::default(), Vec::new());
        let since = self.since.unwrap_or(0);
        undo_items(connection, self.items, since, &mut unfits, &mut left)?;
        Ok(left.is_empty() && unfits.into_vec().is_empty())
    }
}

/// An Item that fits where it was, with what it loses on the way.
type Fitting = (ItemBack, Places, Unfits);

/// The Items that can go back; the others are added to `left` (items 10 and 12).
fn fitting_items(
    connection: &Connection,
    mut items: Vec<ItemBack>,
    save: i64,
    left: &mut Vec<Left>,
) -> Result<Vec<Fitting>, StoreError> {
    let mut ready = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        // What would be lost on the way is said only of an Item that goes back.
        let mut lost = Unfits::default();
        match places(connection, &item.target, save, &mut lost)? {
            Ok(places) => {
                let stays = crate::course_rules::keep_home(
                    connection,
                    item.target.id,
                    BranchId(places.home),
                )?;
                if let Some(kept) = stays {
                    left.push(Left {
                        block: entity(EntityKind::Item, item.target.id.0),
                        why: kept.why(),
                    });
                } else {
                    ready.push((item, places, lost));
                }
            }
            Err(missing) => left.push(Left {
                block: entity(EntityKind::Item, item.target.id.0),
                why: LeftWhy::PlaceMissing(missing),
            }),
        }
    }
    // One left keeps the barcode it has, which another may be waiting for: look again until
    // nothing changes.
    loop {
        let freed: HashSet<i64> = ready
            .iter()
            .filter(|(item, ..)| item.parts.contains(&ItemPart::Barcode))
            .map(|(item, ..)| item.target.id.0)
            .collect();
        let mut fits = Vec::with_capacity(ready.len());
        let before = ready.len();
        for (item, places, lost) in ready {
            match taken_barcode(connection, &item, &freed)? {
                Some(barcode) => left.push(Left {
                    block: entity(EntityKind::Item, item.target.id.0),
                    why: LeftWhy::BarcodeTaken(barcode),
                }),
                None => fits.push((item, places, lost)),
            }
        }
        ready = fits;
        if ready.len() == before {
            return Ok(ready);
        }
    }
}

/// Writes the Items that can go back and lists the others (items 10 and 12). Returns those
/// written.
fn undo_items(
    connection: &Connection,
    items: Vec<ItemBack>,
    save: i64,
    unfits: &mut Unfits,
    left: &mut Vec<Left>,
) -> Checked<Vec<ItemImage>> {
    let ready = fitting_items(connection, items, save, left)?;
    // Two Items may give each other their barcodes back.
    for (item, ..) in &ready {
        if item.parts.contains(&ItemPart::Barcode) {
            connection
                .execute_cached(
                    "UPDATE items SET barcode = NULL WHERE id = ?1",
                    params![item.target.id.0],
                )
                .map_err(storage)?;
        }
    }
    let mut done = Vec::with_capacity(ready.len());
    for (item, places, lost) in ready {
        write_item(connection, &item.target, &places)?;
        if item.parts.contains(&ItemPart::Description) {
            let block = entity(EntityKind::Item, item.target.id.0);
            describe(connection, block, &item.target.description, unfits)?;
        }
        for unfit in lost.into_vec() {
            unfits.add(unfit);
        }
        done.push(item.target);
    }
    Ok(done)
}

/// The earlier barcode of `item`, when an Item that will not give it up has it.
fn taken_barcode(
    connection: &Connection,
    item: &ItemBack,
    freed: &HashSet<i64>,
) -> Result<Option<String>, StoreError> {
    if !item.parts.contains(&ItemPart::Barcode) {
        return Ok(None);
    }
    let Some(barcode) = &item.target.barcode else {
        return Ok(None);
    };
    let holder: Option<i64> = connection
        .query_row_cached(
            "SELECT id FROM items WHERE barcode = ?1",
            params![barcode],
            |row| row.get(0),
        )
        .optional()?;
    Ok(holder
        .filter(|holder| !freed.contains(holder))
        .map(|_| barcode.clone()))
}

fn write_item(
    connection: &Connection,
    item: &ItemImage,
    places: &Places,
) -> Result<(), StoreError> {
    connection.execute_cached(
        "UPDATE items SET barcode = ?2, inventory_number = ?3, home_branch = ?4,
                          holding_branch = ?5, policy_id = ?6, call_number = ?7,
                          sublocation_id = ?8, collection_id = ?9, copy_number = ?10,
                          price_cents = ?11, replacement_price_cents = ?12,
                          row_version = row_version + 1
         WHERE id = ?1",
        params![
            item.id.0,
            item.barcode,
            item.inventory_number,
            places.home,
            places.holding,
            places.policy,
            item.call_number,
            places.sublocation,
            places.collection,
            item.copy_number,
            item.price.map(|price| price.0),
            item.replacement_price.map(|price| price.0)
        ],
    )?;
    Ok(())
}
