// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.delete_block`: a Hub, a Work or an Instance goes to the bin with everything under
//! it, whole or not at all, and the preview the screen shows before
//! (docs/specs/catalog/record-bin.md, section 5; ADR 0026, decision 5).

use std::collections::HashSet;

use elzevir_app::block_deletion::{
    BlockDeletion, BlockVersion, DeletedBlock, DeletionPreview, DeletionRefusal, Emptied,
    EmptiedAbove, KeptFor, MAX_DELETION, Neighbor, Obstacle,
};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_deletion::{DeleteRefusal, KeepRecord};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::refused;
use crate::instance_deletion::{Keeper, keeper, named_by, take_instance};
use crate::instance_move::{relating, take_hub, take_works};
use crate::item_deletion::{applies, move_to_deleted};
use crate::record_bin::entity;
use crate::{CommandFailed, StoreError, WriteTx};

/// A block of the deletion, as it is now.
struct Block {
    at: EntityRef,
    version: i64,
    title: String,
}

/// An Item of the deletion.
struct GoingItem {
    id: ItemId,
    label: String,
}

/// Everything a deletion takes.
struct Contents {
    /// The block and what is under it but the Items: the Hub, then the Works, then the
    /// Instances, each kind by number.
    blocks: Vec<Block>,
    /// The Items of each Instance, in the order of the Instances.
    items: Vec<(InstanceId, Vec<GoingItem>)>,
    /// Every entity of the two, to tell a link inside the deletion from one outside.
    all: HashSet<EntityRef>,
}

impl Contents {
    fn versions(&self) -> Vec<BlockVersion> {
        self.blocks
            .iter()
            .map(|block| BlockVersion {
                block: block.at,
                version: block.version,
            })
            .collect()
    }

    fn of(&self, kind: EntityKind) -> impl Iterator<Item = &Block> {
        self.blocks
            .iter()
            .filter(move |block| block.at.entity == kind)
    }

    fn item_count(&self) -> usize {
        self.items.iter().map(|(_, items)| items.len()).sum()
    }

    /// How many blocks and Items (item 28).
    fn size(&self) -> usize {
        self.blocks.len() + self.item_count()
    }

    fn goes(&self, other: EntityRef) -> bool {
        self.all.contains(&other)
    }
}

/// `catalog.delete_block` (item 23). Koha: `Koha::BackgroundJob::BatchDeleteBiblio::process`
/// for one record.
pub(crate) fn delete(
    tx: &WriteTx<'_>,
    deletion: &BlockDeletion,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let block = deletion.block;
    let refuse = |refusal| Err(refused(CatalogRefusal::Deletion(refusal)));
    if block.entity == EntityKind::Item {
        return refuse(DeletionRefusal::NotABlock);
    }
    let Some(contents) = contents(connection, block)? else {
        return refuse(DeletionRefusal::Gone(block));
    };
    if !as_read(&contents, deletion) {
        return refuse(DeletionRefusal::Changed(block));
    }
    if contents.size() > MAX_DELETION {
        return refuse(DeletionRefusal::TooMany {
            count: contents.size(),
            max: MAX_DELETION,
        });
    }
    let reach = crate::items_apart::items_kept_to(tx)?;
    let obstacles = obstacles(connection, &reach, &contents)?;
    if !obstacles.is_empty() {
        return refuse(DeletionRefusal::Kept(obstacles));
    }
    let above = above(connection, block)?;
    let emptied = emptied(connection, &contents, &above)?;
    let answer = match deletion.emptied {
        None if !emptied.is_empty() => return refuse(DeletionRefusal::Changed(block)),
        answer => answer.unwrap_or(EmptiedAbove::Stay),
    };
    let mut leaving = Vec::new();
    for empty in emptied {
        let asked = match empty.block.entity {
            EntityKind::Hub => answer.takes_hub(),
            _ => answer.takes_work(),
        };
        // A Hub is empty only when the Work under it went.
        if !asked {
            break;
        }
        if empty.kept_by.is_some() {
            return refuse(DeletionRefusal::EmptiedKept(empty));
        }
        leaving.push(empty.block);
    }
    Ok(CatalogOutput::BlockDeleted(take(
        tx, &contents, &above, &leaving,
    )?))
}

/// Whether the block is what the preview read: the same Works and Instances under it, at the
/// same versions, with or without Items (item 27).
fn as_read(contents: &Contents, deletion: &BlockDeletion) -> bool {
    let read: HashSet<BlockVersion> = deletion.read.iter().copied().collect();
    contents.versions().into_iter().collect::<HashSet<_>>() == read
        && deletion.with_items == (contents.item_count() > 0)
}

/// Takes everything to the bin, from the Items up, then the blocks above left empty that the
/// person said go too; `above` are the blocks above, from the nearest.
fn take(
    tx: &WriteTx<'_>,
    contents: &Contents,
    above: &[EntityRef],
    leaving: &[EntityRef],
) -> Result<DeletedBlock, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let mut deleted = DeletedBlock {
        holds: holds(connection, contents)?,
        ..DeletedBlock::default()
    };
    for item in contents.items.iter().flat_map(|(_, items)| items) {
        move_to_deleted(tx, item.id)?;
        deleted.items.push(item.id);
    }
    deleted.items.sort_unstable_by_key(|item| item.0);
    for block in contents.of(EntityKind::Instance) {
        take_instance(tx, InstanceId(block.at.id))?;
        deleted.instances.push(InstanceId(block.at.id));
    }
    let emptied = leaving.iter().copied();
    let own = |kind| contents.of(kind).map(|block| block.at);
    deleted.works = own(EntityKind::Work)
        .chain(emptied.clone())
        .filter(|at| at.entity == EntityKind::Work)
        .map(|at| WorkId(at.id))
        .collect();
    take_works(tx, &deleted.works)?;
    for hub in own(EntityKind::Hub)
        .chain(emptied)
        .filter(|at| at.entity == EntityKind::Hub)
    {
        take_hub(tx, HubId(hub.id))?;
        deleted.hub = Some(HubId(hub.id));
    }
    deleted.above = above.iter().copied().find(|at| !leaving.contains(at));
    Ok(deleted)
}

/// What deleting `block` would take and what stands in the way; `None` when it is not in the
/// catalog (items 24 to 28).
pub(crate) fn preview(
    connection: &Connection,
    block: EntityRef,
) -> Result<Option<DeletionPreview>, StoreError> {
    let Some(contents) = contents(connection, block)? else {
        return Ok(None);
    };
    let Some(first) = contents.blocks.first() else {
        return Ok(None);
    };
    let obstacles = if contents.size() > MAX_DELETION {
        Vec::new()
    } else {
        // Whose Items may go is told by the deletion itself, which knows who asks.
        obstacles(connection, &Reach::Everywhere, &contents)?
    };
    let above = above(connection, block)?;
    Ok(Some(DeletionPreview {
        block,
        title: first.title.clone(),
        read: contents.versions(),
        items: contents.item_count(),
        holds: holds(connection, &contents)?,
        lists: lists(connection, &contents)?,
        obstacles,
        emptied: emptied(connection, &contents, &above)?,
    }))
}

/// The block with everything under it, or `None` when it is not in the catalog.
fn contents(connection: &Connection, block: EntityRef) -> Result<Option<Contents>, StoreError> {
    let (hubs, works, instances) = match block.entity {
        EntityKind::Hub => (
            Some("SELECT id, row_version, title FROM hubs WHERE id = ?1"),
            Some("SELECT id, row_version, title FROM works WHERE hub_id = ?1 ORDER BY id"),
            "SELECT n.id, n.row_version, n.title FROM instances n
             JOIN works w ON w.id = n.work_id WHERE w.hub_id = ?1 ORDER BY n.id",
        ),
        EntityKind::Work => (
            None,
            Some("SELECT id, row_version, title FROM works WHERE id = ?1"),
            "SELECT id, row_version, title FROM instances WHERE work_id = ?1 ORDER BY id",
        ),
        EntityKind::Instance => (
            None,
            None,
            "SELECT id, row_version, title FROM instances WHERE id = ?1",
        ),
        EntityKind::Item => return Ok(None),
    };
    let mut blocks = Vec::new();
    for (kind, sql) in [
        (EntityKind::Hub, hubs),
        (EntityKind::Work, works),
        (EntityKind::Instance, Some(instances)),
    ] {
        let Some(sql) = sql else { continue };
        let mut query = connection.prepare_cached(sql)?;
        let mut rows = query.query(params![block.id])?;
        while let Some(row) = rows.next()? {
            blocks.push(Block {
                at: entity(kind, row.get(0)?),
                version: row.get(1)?,
                title: row.get(2)?,
            });
        }
    }
    if blocks.first().is_none_or(|first| first.at != block) {
        return Ok(None);
    }
    let mut items = Vec::new();
    let mut query = connection.prepare_cached(
        "SELECT id, coalesce(barcode, inventory_number, CAST(id AS TEXT))
         FROM items WHERE instance_id = ?1 ORDER BY id",
    )?;
    for block in blocks
        .iter()
        .filter(|block| block.at.entity == EntityKind::Instance)
    {
        let own = query
            .query_map(params![block.at.id], |row| {
                Ok(GoingItem {
                    id: ItemId(row.get(0)?),
                    label: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        items.push((InstanceId(block.at.id), own));
    }
    let all = blocks
        .iter()
        .map(|block| block.at)
        .chain(
            items
                .iter()
                .flat_map(|(_, own)| own)
                .map(|item| entity(EntityKind::Item, item.id.0)),
        )
        .collect();
    Ok(Some(Contents { blocks, items, all }))
}

/// Everything that stands in the way (item 24).
fn obstacles(
    connection: &Connection,
    reach: &Reach,
    contents: &Contents,
) -> Result<Vec<Obstacle>, StoreError> {
    let goes = |other: EntityRef| contents.goes(other);
    let mut found = Vec::new();
    for block in &contents.blocks {
        let mut add = |why| {
            found.push(Obstacle {
                block: block.at,
                title: block.title.clone(),
                why,
            });
        };
        let named = match block.at.entity {
            EntityKind::Hub => named_by(connection, block.at, &goes)?,
            EntityKind::Work => relating(connection, WorkId(block.at.id), &goes)?,
            EntityKind::Instance | EntityKind::Item => {
                let instance = InstanceId(block.at.id);
                for why in item_reasons(connection, reach, instance, contents)? {
                    add(why);
                }
                for why in record_reasons(connection, instance, contents)? {
                    add(why);
                }
                None
            }
        };
        if let Some(by) = named {
            add(KeptFor::Linked(neighbor(connection, by)?));
        }
    }
    Ok(found)
}

/// The first reason to keep each Item of `instance`, in the order the deletion of Items has.
fn item_reasons(
    connection: &Connection,
    reach: &Reach,
    instance: InstanceId,
    contents: &Contents,
) -> Result<Vec<KeptFor>, StoreError> {
    let goes = |other: EntityRef| contents.goes(other);
    let own = contents
        .items
        .iter()
        .find(|(of, _)| *of == instance)
        .map_or(&[][..], |(_, own)| own.as_slice());
    let mut found = Vec::new();
    for item in own {
        let mut kept = None;
        for reason in DeleteRefusal::ALL {
            let by = match reason {
                DeleteRefusal::Linked => {
                    named_by(connection, entity(EntityKind::Item, item.id.0), &goes)?
                }
                // Asked once for the record, below.
                DeleteRefusal::LastItemForHold => continue,
                _ if applies(connection, reach, reason, item.id, instance)? => None,
                _ => continue,
            };
            if reason == DeleteRefusal::Linked && by.is_none() {
                continue;
            }
            kept = Some((reason, by));
            break;
        }
        if let Some((reason, by)) = kept {
            found.push(KeptFor::Item {
                item: item.id,
                label: item.label.clone(),
                reason,
                by: by.map(|by| neighbor(connection, by)).transpose()?,
            });
        }
    }
    // Every Item goes, so the last one is among them: a hold that asks for any Item of the
    // record could still be filled. The last by number stands for the record.
    if let Some(last) = own.last()
        && open_holds(connection, instance)? > 0
    {
        found.push(KeptFor::Item {
            item: last.id,
            label: last.label.clone(),
            reason: DeleteRefusal::LastItemForHold,
            by: None,
        });
    }
    Ok(found)
}

/// Every reason to keep `instance` itself, in the order of [`KeepRecord::ALL`].
fn record_reasons(
    connection: &Connection,
    instance: InstanceId,
    contents: &Contents,
) -> Result<Vec<KeptFor>, StoreError> {
    let goes = |other: EntityRef| contents.goes(other);
    let mut found = Vec::new();
    for reason in KeepRecord::ALL {
        let Some(keeper) = keeper(connection, reason, instance, &goes)? else {
            continue;
        };
        found.push(match (reason, keeper) {
            (KeepRecord::Subscription, Keeper::Row(id)) => KeptFor::Subscription(id),
            (KeepRecord::Order, Keeper::Row(id)) => KeptFor::Order(id),
            (KeepRecord::CopyAsked, Keeper::Row(id)) => KeptFor::CopyAsked(id),
            (_, Keeper::Row(_)) => KeptFor::Deposit,
            (KeepRecord::HostOrPart, Keeper::Block(other)) => {
                KeptFor::HostOrPart(neighbor(connection, other)?)
            }
            (_, Keeper::Block(other)) => KeptFor::Linked(neighbor(connection, other)?),
        });
    }
    Ok(found)
}

/// The block as the screen names it: an Item by its Instance.
pub(crate) fn neighbor(connection: &Connection, other: EntityRef) -> Result<Neighbor, StoreError> {
    let sql = match other.entity {
        EntityKind::Hub => "SELECT id, title FROM hubs WHERE id = ?1",
        EntityKind::Work => "SELECT id, title FROM works WHERE id = ?1",
        EntityKind::Instance => "SELECT id, title FROM instances WHERE id = ?1",
        EntityKind::Item => {
            "SELECT n.id, n.title FROM items i JOIN instances n ON n.id = i.instance_id
             WHERE i.id = ?1"
        }
    };
    let kind = match other.entity {
        EntityKind::Item => EntityKind::Instance,
        kind => kind,
    };
    let found = connection
        .prepare_cached(sql)?
        .query_row(params![other.id], |row| {
            Ok(Neighbor {
                block: entity(kind, row.get(0)?),
                title: row.get(1)?,
            })
        })
        .optional()?;
    // A statement whose subject is gone still names it: its number says which.
    Ok(found.unwrap_or(Neighbor {
        block: other,
        title: String::new(),
    }))
}

/// The holds on `instance` that name no Item.
fn open_holds(connection: &Connection, instance: InstanceId) -> Result<usize, StoreError> {
    let count: i64 = connection
        .prepare_cached("SELECT count(*) FROM holds WHERE instance_id = ?1 AND item_id IS NULL")?
        .query_row(params![instance.0], |row| row.get(0))?;
    // A count is never negative.
    Ok(usize::try_from(count).unwrap_or_default())
}

/// The holds the deletion cancels: those of the records without Items, since any other keeps
/// its record (item 25).
fn holds(connection: &Connection, contents: &Contents) -> Result<usize, StoreError> {
    let mut total = 0;
    for (instance, items) in &contents.items {
        if items.is_empty() {
            total += open_holds(connection, *instance)?;
        }
    }
    Ok(total)
}

/// The places in lists the deletion takes: of the library and of patrons for an Instance, of
/// the catalog for a Hub or a Work.
fn lists(connection: &Connection, contents: &Contents) -> Result<usize, StoreError> {
    let mut total = 0;
    for block in &contents.blocks {
        let count: i64 = match block.at.entity {
            EntityKind::Hub | EntityKind::Work => {
                let prefix = if block.at.entity == EntityKind::Hub {
                    'h'
                } else {
                    'w'
                };
                connection
                    .prepare_cached("SELECT count(*) FROM saved_list_families WHERE head = ?1")?
                    .query_row(params![format!("{prefix}{}", block.at.id)], |row| {
                        row.get(0)
                    })?
            }
            EntityKind::Instance | EntityKind::Item => connection
                .prepare_cached("SELECT count(*) FROM record_list_entries WHERE instance_id = ?1")?
                .query_row(params![block.at.id], |row| row.get(0))?,
        };
        total += usize::try_from(count).unwrap_or_default();
        // The titles that reading lists of courses ask for by this record
        // (docs/specs/circulation/course-reserves.md, item 25e).
        let asked = match block.at.entity {
            EntityKind::Work => "SELECT count(*) FROM course_entries WHERE work_id = ?1",
            EntityKind::Instance => "SELECT count(*) FROM course_entries WHERE instance_id = ?1",
            EntityKind::Hub | EntityKind::Item => continue,
        };
        let asked: i64 = connection
            .prepare_cached(asked)?
            .query_row(params![block.at.id], |row| row.get(0))?;
        total += usize::try_from(asked).unwrap_or_default();
    }
    Ok(total)
}

/// The blocks above `block`, from the nearest: the Work of an Instance, and the Hub.
fn above(connection: &Connection, block: EntityRef) -> Result<Vec<EntityRef>, StoreError> {
    let mut found = Vec::new();
    let mut at = block;
    loop {
        let (sql, kind) = match at.entity {
            EntityKind::Instance => (
                "SELECT work_id FROM instances WHERE id = ?1",
                EntityKind::Work,
            ),
            EntityKind::Work => ("SELECT hub_id FROM works WHERE id = ?1", EntityKind::Hub),
            EntityKind::Hub | EntityKind::Item => return Ok(found),
        };
        let id: Option<i64> = connection
            .prepare_cached(sql)?
            .query_row(params![at.id], |row| row.get(0))
            .optional()?
            .flatten();
        let Some(id) = id else { return Ok(found) };
        at = entity(kind, id);
        found.push(at);
    }
}

/// The blocks above that the absence of `block` leaves empty, whatever is under it.
pub(crate) fn emptied_by(
    connection: &Connection,
    block: EntityRef,
) -> Result<Vec<Emptied>, StoreError> {
    match contents(connection, block)? {
        Some(contents) => emptied(connection, &contents, &above(connection, block)?),
        None => Ok(Vec::new()),
    }
}

/// The blocks above that the deletion leaves empty, from the nearest: the Work, then its Hub
/// when that Work can go and is the Hub's last (item 26).
fn emptied(
    connection: &Connection,
    contents: &Contents,
    above: &[EntityRef],
) -> Result<Vec<Emptied>, StoreError> {
    let mut left: Vec<Emptied> = Vec::new();
    let Some(mut child) = contents.blocks.first().map(|block| block.at) else {
        return Ok(left);
    };
    for &block in above {
        let sql = match block.entity {
            EntityKind::Hub => "SELECT EXISTS (SELECT 1 FROM works WHERE hub_id = ?1 AND id <> ?2)",
            _ => "SELECT EXISTS (SELECT 1 FROM instances WHERE work_id = ?1 AND id <> ?2)",
        };
        let others: bool = connection
            .prepare_cached(sql)?
            .query_row(params![block.id, child.id], |row| row.get(0))?;
        if others {
            break;
        }
        let goes = |other: EntityRef| other == block || other == child || contents.goes(other);
        let named = if block.entity == EntityKind::Work {
            relating(connection, WorkId(block.id), &goes)?
        } else {
            named_by(connection, block, &goes)?
        };
        let kept_by = named.map(|by| neighbor(connection, by)).transpose()?;
        let stays = kept_by.is_some();
        left.push(Emptied {
            block,
            title: neighbor(connection, block)?.title,
            kept_by,
        });
        if stays {
            break;
        }
        child = block;
    }
    Ok(left)
}
