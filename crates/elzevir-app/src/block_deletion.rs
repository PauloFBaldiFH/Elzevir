// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a Hub, a Work or an Instance with everything under it, after a preview of what
//! stands in the way and of what goes along (docs/specs/catalog/record-bin.md, section 5;
//! ADR 0026, decision 5).

use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use serde::{Deserialize, Serialize};

use crate::item_deletion::{DeleteRefusal, KeepRecord};

/// The most blocks and Items one deletion takes (item 28).
pub const MAX_DELETION: usize = 1_000;

/// `catalog.delete_block`: a block, with everything under it, goes to the bin (item 23).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockDeletion {
    /// The Hub, Work or Instance.
    pub block: EntityRef,
    /// The block and every Work and Instance under it, as the preview read them (item 27).
    pub read: Vec<BlockVersion>,
    /// Whether the preview showed Items, which go too.
    pub with_items: bool,
    /// What becomes of the blocks left empty above; `None` when the preview did not ask
    /// (item 26).
    #[serde(default)]
    pub emptied: Option<EmptiedAbove>,
}

/// A block and the version it was read at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlockVersion {
    /// The Hub, Work or Instance.
    pub block: EntityRef,
    /// Its `row_version`.
    pub version: i64,
}

/// The answer about the blocks the deletion leaves empty above the deleted one (item 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmptiedAbove {
    /// They stay, empty.
    Stay,
    /// The Work goes; its Hub stays.
    Work,
    /// The Hub goes too, with the Work that emptied it.
    Hub,
}

impl EmptiedAbove {
    /// Whether an emptied Work goes.
    #[must_use]
    pub const fn takes_work(self) -> bool {
        matches!(self, Self::Work | Self::Hub)
    }

    /// Whether an emptied Hub goes.
    #[must_use]
    pub const fn takes_hub(self) -> bool {
        matches!(self, Self::Hub)
    }
}

/// Something that keeps a block, and what it keeps (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Obstacle {
    /// The block kept, or the Instance of the Item kept.
    pub block: EntityRef,
    /// The title of that block.
    pub title: String,
    /// What keeps it.
    pub why: KeptFor,
}

/// Why a block, or an Item under it, is kept, with what the person opens to solve it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptFor {
    /// An Item is kept for this reason.
    Item {
        /// The Item.
        item: ItemId,
        /// Its barcode, else its accession number, else its number.
        label: String,
        /// The reason.
        reason: DeleteRefusal,
        /// The block that names it, when the reason is a link.
        by: Option<Neighbor>,
    },
    /// The Instance has this subscription.
    Subscription(i64),
    /// The Instance is the host or a part of this record.
    HostOrPart(Neighbor),
    /// The Instance has a deposit in the digital repository.
    Deposit,
    /// This order line buys the Instance.
    Order(i64),
    /// This request waits for a copy of an article in it.
    CopyAsked(i64),
    /// This block names it.
    Linked(Neighbor),
}

impl KeptFor {
    /// The reason's name, as Fluent keys use it: the one the deletion of Items uses.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Item { reason, .. } => reason.name(),
            Self::Subscription(_) => KeepRecord::Subscription.name(),
            Self::HostOrPart(_) => KeepRecord::HostOrPart.name(),
            Self::Deposit => KeepRecord::Deposit.name(),
            Self::Order(_) => KeepRecord::Order.name(),
            Self::CopyAsked(_) => KeepRecord::CopyAsked.name(),
            Self::Linked(_) => KeepRecord::Linked.name(),
        }
    }
}

/// Another block, named so that a person recognizes it and opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Neighbor {
    /// The block; for an Item that names something, its Instance.
    pub block: EntityRef,
    /// Its title.
    pub title: String,
}

/// A block above the deleted one that the deletion leaves empty (item 26).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Emptied {
    /// The Work or Hub.
    pub block: EntityRef,
    /// Its title.
    pub title: String,
    /// The block that names it, which keeps it.
    pub kept_by: Option<Neighbor>,
}

/// What the dialog shows before a deletion (items 24 to 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionPreview {
    /// The block.
    pub block: EntityRef,
    /// Its title.
    pub title: String,
    /// The block and everything under it but the Items, sent back with the command.
    pub read: Vec<BlockVersion>,
    /// How many Items go.
    pub items: usize,
    /// How many holds are cancelled.
    pub holds: usize,
    /// How many places in lists they have.
    pub lists: usize,
    /// What stands in the way; empty when it can be deleted.
    pub obstacles: Vec<Obstacle>,
    /// The Work and the Hub it leaves empty, from the nearest.
    pub emptied: Vec<Emptied>,
}

impl DeletionPreview {
    /// How many blocks of `kind` go.
    #[must_use]
    pub fn count(&self, kind: EntityKind) -> usize {
        if kind == EntityKind::Item {
            return self.items;
        }
        self.read
            .iter()
            .filter(|read| read.block.entity == kind)
            .count()
    }

    /// How many blocks and Items go: over [`MAX_DELETION`], the deletion is not offered.
    #[must_use]
    pub fn size(&self) -> usize {
        self.read.len() + self.items
    }
}

/// Why nothing was deleted (items 24, 27 and 28).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeletionRefusal {
    /// The block is not in the catalog: it was deleted since, or never was.
    #[error("{:?} {} is not in the catalog", .0.entity, .0.id)]
    Gone(EntityRef),
    /// What is under the block, or left empty above it, is not what was read.
    #[error("{:?} {} is not as it was read", .0.entity, .0.id)]
    Changed(EntityRef),
    /// The command names an Item, which has a deletion of its own.
    #[error("items are deleted by catalog.delete_items")]
    NotABlock,
    /// These stand in the way.
    #[error("{} obstacles keep the block", .0.len())]
    Kept(Vec<Obstacle>),
    /// The block it leaves empty cannot go, because this one names it.
    #[error("{:?} {} is named by another block", .0.block.entity, .0.block.id)]
    EmptiedKept(Emptied),
    /// More than [`MAX_DELETION`] blocks and Items.
    #[error("the deletion takes {count} blocks and items, more than {max}")]
    TooMany {
        /// How many.
        count: usize,
        /// The limit.
        max: usize,
    },
}

/// What a deletion took to the bin.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeletedBlock {
    /// The Hub.
    pub hub: Option<HubId>,
    /// The Works, by number.
    pub works: Vec<WorkId>,
    /// The Instances, by number.
    pub instances: Vec<InstanceId>,
    /// The Items, by number.
    pub items: Vec<ItemId>,
    /// How many holds were cancelled.
    pub holds: usize,
    /// The Work or Hub above that stayed.
    pub above: Option<EntityRef>,
}

impl DeletedBlock {
    /// Every entity that went, from the most abstract to the Items.
    #[must_use]
    pub fn entities(&self) -> Vec<EntityRef> {
        let each = |entity, id| EntityRef { entity, id };
        self.hub
            .map(|hub| each(EntityKind::Hub, hub.0))
            .into_iter()
            .chain(self.works.iter().map(|id| each(EntityKind::Work, id.0)))
            .chain(
                self.instances
                    .iter()
                    .map(|id| each(EntityKind::Instance, id.0)),
            )
            .chain(self.items.iter().map(|id| each(EntityKind::Item, id.0)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(entity: EntityKind, id: i64) -> EntityRef {
        EntityRef { entity, id }
    }

    #[test]
    fn the_preview_counts_what_goes() {
        let read = |entity, id| BlockVersion {
            block: block(entity, id),
            version: 1,
        };
        let preview = DeletionPreview {
            block: block(EntityKind::Work, 2),
            title: "Dom Casmurro".to_owned(),
            read: vec![
                read(EntityKind::Work, 2),
                read(EntityKind::Instance, 3),
                read(EntityKind::Instance, 4),
            ],
            items: 5,
            holds: 0,
            lists: 0,
            obstacles: Vec::new(),
            emptied: Vec::new(),
        };
        assert_eq!(preview.count(EntityKind::Hub), 0);
        assert_eq!(preview.count(EntityKind::Work), 1);
        assert_eq!(preview.count(EntityKind::Instance), 2);
        assert_eq!(preview.count(EntityKind::Item), 5);
        assert_eq!(preview.size(), 8);
    }

    #[test]
    fn a_hub_goes_only_with_the_work_that_emptied_it() {
        let answers = [EmptiedAbove::Stay, EmptiedAbove::Work, EmptiedAbove::Hub];
        assert_eq!(answers.map(EmptiedAbove::takes_work), [false, true, true]);
        assert_eq!(answers.map(EmptiedAbove::takes_hub), [false, false, true]);
    }

    #[test]
    fn a_command_without_the_answer_did_not_ask() {
        let deletion: BlockDeletion = serde_json::from_str(
            r#"{"block":{"entity":"Instance","id":3},"read":[],"with_items":false}"#,
        )
        .unwrap();
        assert_eq!(deletion.emptied, None);
    }

    #[test]
    fn what_went_is_named_from_the_hub_to_the_items() {
        let deleted = DeletedBlock {
            hub: Some(HubId(1)),
            works: vec![WorkId(2)],
            instances: vec![InstanceId(3)],
            items: vec![ItemId(4), ItemId(5)],
            ..DeletedBlock::default()
        };
        assert_eq!(
            deleted.entities(),
            vec![
                block(EntityKind::Hub, 1),
                block(EntityKind::Work, 2),
                block(EntityKind::Instance, 3),
                block(EntityKind::Item, 4),
                block(EntityKind::Item, 5),
            ]
        );
    }
}
