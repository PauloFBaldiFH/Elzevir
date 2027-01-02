// SPDX-License-Identifier: GPL-3.0-or-later
//! Restoring a deleted Hub, Work, Instance or Item from the bin, or deleting it for good
//! (docs/specs/catalog/record-bin.md, items 11 to 18 and 42 to 46; ADR 0026, decisions 6
//! and 13).

use elzevir_domain::catalog::{BatchId, HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use serde::{Deserialize, Serialize};

use crate::staff::Permission;

/// `catalog.restore`: an entity comes back from the bin (item 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Restore {
    /// The entity.
    pub entity: EntityRef,
    /// Which Items come with an Instance; nothing for another entity.
    #[serde(default)]
    pub items: RestoredItems,
}

impl Restore {
    /// The permission it needs: whoever may delete may restore, whoever deleted it
    /// (item 17). Koha: `editcatalogue.records_restore`.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self.entity.entity {
            EntityKind::Item => Permission::DeleteItems,
            EntityKind::Hub | EntityKind::Work | EntityKind::Instance => Permission::DeleteRecords,
        }
    }
}

/// `catalog.restore_deletion`: everything one command deleted comes back, with the links its
/// blocks had to each other (item 36).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreDeletion {
    /// The audit entry of the deletion (item 7).
    pub deletion: i64,
    /// Whether it took a Hub, a Work or an Instance, or only Items: the permission differs.
    pub records: bool,
}

impl RestoreDeletion {
    /// The permission it needs, as [`Restore::permission`].
    #[must_use]
    pub const fn permission(&self) -> Permission {
        if self.records {
            Permission::DeleteRecords
        } else {
            Permission::DeleteItems
        }
    }
}

/// `catalog.purge_deletion`: what a deletion still has in the bin goes for good (item 42).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgeDeletion {
    /// The audit entry of the deletion (item 7).
    pub deletion: i64,
}

/// A block of a deletion without which something of another one could not come back (item
/// 43).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Needed {
    /// The block.
    pub block: EntityRef,
    /// What needs it: a Work of the Hub, an Instance of the Work or an Item of the Instance.
    pub by: EntityRef,
    /// How that is known: its title, or the code of an Item.
    pub known_as: String,
    /// The deletion it is in; `None` for one from before images were kept (item 10).
    pub deletion: Option<i64>,
}

/// Why nothing was deleted for good (item 43).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PurgeRefusal {
    /// Nothing of this deletion is in the bin: it came back, or went for good already.
    #[error("nothing of deletion {0} is in the bin")]
    DeletionGone(i64),
    /// Other deletions need blocks of this one.
    #[error("{} blocks in the bin need this deletion", .0.len())]
    Needed(Vec<Needed>),
}

/// What went for good.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Purged {
    /// The blocks, from the Hubs to the Items.
    pub blocks: Vec<EntityRef>,
    /// The records, in the catalog, that the Items were of.
    pub records: Vec<InstanceId>,
}

/// Which Items of the bin come back with their Instance (item 11). Koha: the `restore_all`
/// and `item_ids` of `Koha::Old::Biblio::restore`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoredItems {
    /// The ones that went in the same deletion.
    #[default]
    SameDeletion,
    /// None.
    None,
    /// These, whenever they were deleted.
    These(Vec<ItemId>),
}

/// Why nothing was restored (item 16).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RestoreRefusal {
    /// It is not in the bin: it was never deleted, it is back, or it was purged.
    #[error("{:?} {} is not in the bin", .0.entity, .0.id)]
    NotInBin(EntityRef),
    /// Nothing of this deletion is in the bin: it came back, or was purged.
    #[error("nothing of deletion {0} is in the bin")]
    DeletionGone(i64),
    /// This deletion took records, and the command was for one of Items only.
    #[error("deletion {0} took records")]
    DeletionOfRecords(i64),
    /// It was deleted before images were kept, and the MARC kept of it cannot be read (item
    /// 62).
    #[error("the record kept of {:?} {} cannot be read", .0.entity, .0.id)]
    Unreadable(EntityRef),
    /// A newer version of the program wrote its image.
    #[error("the image of {:?} {} has the newer format {format}", .entity.entity, .entity.id)]
    NewerImage {
        /// The entity.
        entity: EntityRef,
        /// The format of its image.
        format: u32,
    },
    /// The Instance of the Item is not in the catalog: it comes back first.
    #[error("instance {} is not in the catalog", .0.0)]
    InstanceMissing(InstanceId),
    /// The Work of the Instance is neither in the catalog nor in the bin.
    #[error("work {} is neither in the catalog nor in the bin", .0.0)]
    WorkMissing(WorkId),
    /// The branch or the policy of the Item was deleted since.
    #[error("the item's {} is gone", .0.name())]
    PlaceMissing(MissingPlace),
    /// It was merged into this record, and only undoing that merge brings it back
    /// (docs/specs/catalog/record-merge.md, item 13).
    #[error("it was merged into {:?} {} by batch {}", .into.entity, .into.id, .batch.0)]
    Merged {
        /// The record that stayed.
        into: EntityRef,
        /// The batch of the merge.
        batch: BatchId,
    },
}

/// What an Item cannot do without, deleted since; with its name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingPlace {
    /// Its branch, or the one it was at.
    Branch(String),
    /// Its circulation policy.
    Policy(String),
    /// Its record, which another deletion took; with its title.
    Record(String),
}

impl MissingPlace {
    /// What it is.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Branch(_) => "branch",
            Self::Policy(_) => "policy",
            Self::Record(_) => "record",
        }
    }
}

/// Something that was so before the deletion and no longer fits (item 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unfit {
    /// The barcode is another Item's now: the Item came back without one.
    BarcodeTaken {
        /// The Item.
        item: ItemId,
        /// The barcode it had.
        barcode: String,
        /// The Item that has it.
        holder: ItemId,
    },
    /// The authority was merged into another, which is linked.
    AuthorityMerged {
        /// The heading it had.
        was: String,
        /// The heading of the one that stayed.
        now: String,
    },
    /// The authority was deleted; one with the same heading is linked.
    AuthorityDeleted(String),
    /// It was deleted before images were kept, and came back from its description: what is
    /// not in it did not come (item 65).
    FromDescription(EntityRef),
    /// The Work's Hub is gone for good.
    HubMissing(HubId),
    /// A Work it related to is gone.
    RelatedWorkMissing(WorkId),
    /// A statement of this property named an entity that is gone, or is no longer in the
    /// ontology of this version.
    StatementDropped(String),
    /// This class is no longer in the ontology of this version.
    ClassDropped(String),
    /// The Item's shelving place was deleted.
    SublocationMissing {
        /// The Item.
        item: ItemId,
        /// The name of the place.
        name: String,
    },
    /// The Item's collection was deleted.
    CollectionMissing {
        /// The Item.
        item: ItemId,
        /// The name of the collection.
        name: String,
    },
    /// The Item stays in the bin.
    ItemKept {
        /// The Item.
        item: ItemId,
        /// Its barcode, else its accession number, else its number.
        label: String,
        /// What it cannot do without.
        missing: MissingPlace,
    },
    /// A list, a label batch, a suggestion, an issue, an order line or an external number
    /// no longer takes it.
    LinkMissing(MissingLink),
}

/// What an Instance or Item was linked to and no longer can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingLink {
    /// A list of the library or of a patron, or a saved list.
    List,
    /// A batch of labels.
    LabelBatch,
    /// A purchase suggestion.
    Suggestion,
    /// A serial issue.
    Issue,
    /// An order line.
    OrderLine,
    /// A course it was set aside for.
    Course,
    /// A place it was taken to for some days.
    TemporaryPlace,
    /// A title of an entry without a purchase.
    GiftTitle,
    /// Its number in the system it came from, which another entity has now.
    ExternalNumber,
}

/// What a restoration brought back.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Restored {
    /// The Hubs that came back.
    pub hubs: Vec<HubId>,
    /// The Works that came back.
    pub works: Vec<WorkId>,
    /// The Instances that came back.
    pub instances: Vec<InstanceId>,
    /// The Instances, already in the catalog, of the Items that came back without them.
    pub records: Vec<InstanceId>,
    /// The Items that came back, by number.
    pub items: Vec<ItemId>,
    /// What no longer fits, in the order it was found.
    pub unfit: Vec<Unfit>,
}

impl Restored {
    /// Every entity that came back, from the most abstract to the copies.
    #[must_use]
    pub fn entities(&self) -> Vec<EntityRef> {
        let one = |entity, id| EntityRef { entity, id };
        self.hubs
            .iter()
            .map(|hub| one(EntityKind::Hub, hub.0))
            .chain(self.works.iter().map(|work| one(EntityKind::Work, work.0)))
            .chain(
                self.instances
                    .iter()
                    .map(|instance| one(EntityKind::Instance, instance.0)),
            )
            .chain(self.items.iter().map(|item| one(EntityKind::Item, item.0)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_without_items_brings_the_ones_of_the_same_deletion() {
        let restore: Restore =
            serde_json::from_str(r#"{"entity":{"entity":"Instance","id":3}}"#).unwrap();
        assert_eq!(restore.items, RestoredItems::SameDeletion);
    }

    #[test]
    fn the_entities_restored_go_from_the_hub_to_the_items() {
        let restored = Restored {
            works: vec![WorkId(2)],
            instances: vec![InstanceId(3)],
            items: vec![ItemId(4), ItemId(5)],
            ..Restored::default()
        };
        assert_eq!(
            restored
                .entities()
                .iter()
                .map(|entity| (entity.entity, entity.id))
                .collect::<Vec<_>>(),
            vec![
                (EntityKind::Work, 2),
                (EntityKind::Instance, 3),
                (EntityKind::Item, 4),
                (EntityKind::Item, 5),
            ]
        );
    }
}
