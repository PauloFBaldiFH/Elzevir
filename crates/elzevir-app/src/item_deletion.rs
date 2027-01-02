// SPDX-License-Identifier: GPL-3.0-or-later
//! The deletion of the Items of a list, each Item checked alone, and of the Instances it
//! leaves without Items (docs/specs/catalog/item-batches.md, items 23 to 32).
//!
//! Koha: `Koha::BackgroundJob::BatchDeleteItem` runs `Koha::Item::safe_delete` for each
//! Item, which refuses for the first reason `safe_to_delete` finds.

use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
use serde::{Deserialize, Serialize};

use crate::item_list::{ListRefusal, MAX_LIST};

/// A deletion of the Items of a list (item 26).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDeletion {
    /// The Items the report read, each once, by Item number (item 25).
    pub items: Vec<ItemId>,
    /// Whether the Instances this deletion leaves without Items go too (item 31). Koha:
    /// `delete_biblios`. A command logged before part b2 has none, which keeps them.
    #[serde(default)]
    pub delete_empty: bool,
}

impl ItemDeletion {
    /// A deletion of `items`, each once, by Item number: some, at most [`MAX_LIST`].
    /// The order decides which of a record's Items is its last one (item 25).
    /// Koha: `Koha::BackgroundJob::BatchDeleteItem::process` sorts the numbers.
    ///
    /// # Errors
    /// [`ListRefusal::Empty`] or [`ListRefusal::TooMany`].
    pub fn new(items: Vec<ItemId>) -> Result<Self, ListRefusal> {
        let mut distinct = items;
        distinct.sort_unstable_by_key(|item| item.0);
        distinct.dedup();
        if distinct.is_empty() {
            return Err(ListRefusal::Empty);
        }
        if distinct.len() > MAX_LIST {
            return Err(ListRefusal::TooMany {
                count: distinct.len(),
                max: MAX_LIST,
            });
        }
        Ok(Self {
            items: distinct,
            delete_empty: false,
        })
    }

    /// This deletion, also deleting the Instances it leaves without Items (item 31).
    #[must_use]
    pub const fn deleting_empty(mut self) -> Self {
        self.delete_empty = true;
        self
    }

    /// This deletion with its rules checked again, as the writer does for a command that
    /// may come from anywhere that serializes one.
    ///
    /// # Errors
    /// As [`ItemDeletion::new`].
    pub fn rechecked(&self) -> Result<Self, ListRefusal> {
        Ok(Self {
            delete_empty: self.delete_empty,
            ..Self::new(self.items.clone())?
        })
    }
}

/// Why an Item is not deleted: the first that applies, in this order (items 23 and 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteRefusal {
    /// It is of a branch where the account does not work, and the library keeps the Items of
    /// each branch to who works there (staff-profiles.md, item 42e). Koha:
    /// `not_same_branch`.
    OtherBranch,
    /// It is on loan. Koha: `book_on_loan`.
    OnLoan,
    /// It fills a hold: set aside, waiting or in transit to the pickup branch. Koha:
    /// `book_reserved`.
    FillsHold,
    /// A hold asks for this Item. Koha: `item_has_holds`.
    HasHolds,
    /// Another description links to it. Koha: `linked_analytics`, the records whose
    /// `773$9` names the Item; here, a statement whose value is the Item.
    Linked,
    /// It is the last Item of an Instance with holds on the record, counting the Items
    /// this list already deleted (item 25). Koha: `last_item_for_hold`.
    LastItemForHold,
    /// It is in transit between branches; Koha deletes it with its transfer, Elzevir
    /// does not (item 24, a deviation).
    InTransit,
    /// It is kept for a patron between two days, or its title is and no copy is left for the
    /// booking (docs/specs/circulation/bookings.md, item 9a). Elzevir only.
    Booked,
    /// A partner library lent it, and it leaves by its request (docs/specs/circulation/
    /// interlibrary-loan.md, item 33). Elzevir only.
    OfPartner,
    /// It is in a kit, or has others in it (docs/specs/circulation/kits.md, item 20).
    InKit,
}

impl DeleteRefusal {
    /// Every reason, in the order the writer checks them.
    pub const ALL: [Self; 10] = [
        Self::InKit,
        Self::OnLoan,
        Self::OtherBranch,
        Self::FillsHold,
        Self::HasHolds,
        Self::Linked,
        Self::LastItemForHold,
        Self::InTransit,
        Self::Booked,
        Self::OfPartner,
    ];

    /// The reason's name, as Fluent keys and the audit log use it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OnLoan => "on-loan",
            Self::OtherBranch => "other-branch",
            Self::FillsHold => "fills-hold",
            Self::HasHolds => "has-holds",
            Self::Linked => "linked",
            Self::LastItemForHold => "last-item-for-hold",
            Self::InTransit => "in-transit",
            Self::Booked => "booked",
            Self::OfPartner => "of-partner",
            Self::InKit => "in-kit",
        }
    }
}

/// What the deletion did to one Item (item 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result", content = "reason")]
pub enum DeletedResult {
    /// It was deleted, and kept in `deleted_items`.
    Deleted,
    /// It was kept, for this reason.
    Refused(DeleteRefusal),
    /// It no longer existed.
    Gone,
}

/// One Item of a deletion, with what happened to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedOutcome {
    /// The Item.
    pub item: ItemId,
    /// Its Instance; `None` when it was gone.
    pub instance: Option<InstanceId>,
    /// How a person finds it: its barcode, else its accession number, else its number.
    pub label: String,
    /// What happened.
    pub result: DeletedResult,
}

/// Why an Instance left without Items is kept: the first that applies, in this order
/// (item 31).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeepRecord {
    /// It has a subscription, as Koha's record page refuses to delete it.
    Subscription,
    /// It hosts parts or is a part of another record.
    HostOrPart,
    /// It has a deposit in the digital repository.
    Deposit,
    /// A statement of another entity has it as its value.
    Linked,
    /// An order line that is not cancelled buys it (orders.md, item 10).
    Order,
    /// Somebody waits for a copy of an article in it
    /// (docs/specs/circulation/article-copies.md, item 24).
    CopyAsked,
}

impl KeepRecord {
    /// Every reason, in the order the writer checks them.
    pub const ALL: [Self; 6] = [
        Self::Subscription,
        Self::HostOrPart,
        Self::Deposit,
        Self::Linked,
        Self::Order,
        Self::CopyAsked,
    ];

    /// The reason's name, as Fluent keys use it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Subscription => "subscription",
            Self::HostOrPart => "host-or-part",
            Self::Deposit => "deposit",
            Self::Linked => "linked",
            Self::Order => "order",
            Self::CopyAsked => "copy-asked",
        }
    }
}

/// What the deletion did to an Instance it left without Items (items 31 and 32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "result")]
pub enum RecordResult {
    /// It was deleted, and kept in `deleted_instances`.
    Deleted {
        /// Its Work, when no other Instance was left and it went too.
        work: Option<WorkId>,
    },
    /// It was kept, for this reason.
    Kept {
        /// The first reason that applied.
        reason: KeepRecord,
    },
}

/// One Instance left without Items, with what happened to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordOutcome {
    /// The Instance.
    pub instance: InstanceId,
    /// Its title, as it was.
    pub title: String,
    /// What happened.
    pub result: RecordResult,
}

/// What a deletion did: to each Item of its list, and to each Instance it left without
/// Items when it was asked to delete them (items 26 and 31).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeletedList {
    /// Each Item, by Item number.
    pub items: Vec<DeletedOutcome>,
    /// Each Instance left without Items, in the order of its first deleted Item; none
    /// without `delete_empty`.
    pub records: Vec<RecordOutcome>,
}

impl DeletedList {
    /// The Instances that lost an Item, each once, in the order of their first deleted
    /// Item: the ones whose version moved, or that went (items 28 and 31).
    #[must_use]
    pub fn instances_losing_items(&self) -> Vec<InstanceId> {
        let mut instances: Vec<InstanceId> = Vec::new();
        for outcome in &self.items {
            if let (DeletedResult::Deleted, Some(instance)) = (outcome.result, outcome.instance)
                && !instances.contains(&instance)
            {
                instances.push(instance);
            }
        }
        instances
    }

    /// The Instances deleted.
    #[must_use]
    pub fn records_deleted(&self) -> usize {
        self.records
            .iter()
            .filter(|record| matches!(record.result, RecordResult::Deleted { .. }))
            .count()
    }
}

/// How many Items a deletion deleted, refused for each reason, and found gone, for the
/// result's summary (item 26).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeletionCounts {
    /// Items deleted.
    pub deleted: usize,
    /// Items refused, for each reason that refused some, in [`DeleteRefusal::ALL`] order.
    pub refused: Vec<(DeleteRefusal, usize)>,
    /// Items that no longer existed.
    pub gone: usize,
}

impl DeletionCounts {
    /// The counts of `outcomes`.
    #[must_use]
    pub fn of(outcomes: &[DeletedOutcome]) -> Self {
        let count = |wanted: DeletedResult| {
            outcomes
                .iter()
                .filter(|outcome| outcome.result == wanted)
                .count()
        };
        Self {
            deleted: count(DeletedResult::Deleted),
            refused: DeleteRefusal::ALL
                .into_iter()
                .map(|reason| (reason, count(DeletedResult::Refused(reason))))
                .filter(|(_, count)| *count > 0)
                .collect(),
            gone: count(DeletedResult::Gone),
        }
    }

    /// Items refused, whatever the reason.
    #[must_use]
    pub fn refused_total(&self) -> usize {
        self.refused.iter().map(|(_, count)| count).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deletion_keeps_each_item_once_and_has_limits() {
        let deletion = ItemDeletion::new(vec![ItemId(3), ItemId(1), ItemId(3)]).unwrap();
        assert_eq!(deletion.items, vec![ItemId(1), ItemId(3)]);
        assert_eq!(deletion.rechecked(), Ok(deletion));
        assert_eq!(ItemDeletion::new(Vec::new()), Err(ListRefusal::Empty));
        let many: Vec<ItemId> = (1..=1_001).map(ItemId).collect();
        assert_eq!(
            ItemDeletion::new(many),
            Err(ListRefusal::TooMany {
                count: 1_001,
                max: MAX_LIST
            })
        );
        // A command made by hand is checked again by the writer.
        let by_hand = ItemDeletion {
            items: Vec::new(),
            delete_empty: true,
        };
        assert_eq!(by_hand.rechecked(), Err(ListRefusal::Empty));
    }

    #[test]
    fn deleting_the_empty_records_is_asked_and_kept_when_checked_again() {
        let deletion = ItemDeletion::new(vec![ItemId(2)]).unwrap();
        assert!(!deletion.delete_empty);
        let deleting = deletion.deleting_empty();
        assert!(deleting.delete_empty);
        assert_eq!(deleting.rechecked(), Ok(deleting.clone()));
        // A command logged before part b2 has no box, which keeps the records.
        let logged: ItemDeletion = serde_json::from_str(r#"{"items":[2]}"#).unwrap();
        assert!(!logged.delete_empty);
    }

    #[test]
    fn the_instances_losing_items_are_named_once_each() {
        let outcome = |item: i64, instance: Option<i64>, result| DeletedOutcome {
            item: ItemId(item),
            instance: instance.map(InstanceId),
            label: item.to_string(),
            result,
        };
        let deleted = DeletedList {
            items: vec![
                outcome(1, Some(7), DeletedResult::Refused(DeleteRefusal::OnLoan)),
                outcome(2, Some(5), DeletedResult::Deleted),
                outcome(3, Some(7), DeletedResult::Deleted),
                outcome(4, Some(5), DeletedResult::Deleted),
                outcome(5, None, DeletedResult::Gone),
                outcome(6, Some(9), DeletedResult::Refused(DeleteRefusal::OnLoan)),
            ],
            records: vec![
                RecordOutcome {
                    instance: InstanceId(5),
                    title: "A".to_owned(),
                    result: RecordResult::Deleted { work: None },
                },
                RecordOutcome {
                    instance: InstanceId(7),
                    title: "B".to_owned(),
                    result: RecordResult::Kept {
                        reason: KeepRecord::Subscription,
                    },
                },
            ],
        };
        assert_eq!(
            deleted.instances_losing_items(),
            vec![InstanceId(5), InstanceId(7)]
        );
        assert_eq!(deleted.records_deleted(), 1);
        let json = serde_json::to_string(&deleted.records[1].result).unwrap();
        assert_eq!(json, r#"{"result":"kept","reason":"subscription"}"#);
    }

    #[test]
    fn the_counts_name_each_reason_that_refused_in_kohas_order() {
        let outcome = |item: i64, result| DeletedOutcome {
            item: ItemId(item),
            instance: Some(InstanceId(1)),
            label: item.to_string(),
            result,
        };
        let outcomes = [
            outcome(1, DeletedResult::Deleted),
            outcome(2, DeletedResult::Refused(DeleteRefusal::LastItemForHold)),
            outcome(3, DeletedResult::Refused(DeleteRefusal::OnLoan)),
            outcome(4, DeletedResult::Deleted),
            outcome(5, DeletedResult::Gone),
        ];
        let counts = DeletionCounts::of(&outcomes);
        assert_eq!(counts.deleted, 2);
        assert_eq!(
            counts.refused,
            vec![
                (DeleteRefusal::OnLoan, 1),
                (DeleteRefusal::LastItemForHold, 1)
            ]
        );
        assert_eq!(counts.refused_total(), 2);
        assert_eq!(counts.gone, 1);
    }

    #[test]
    fn a_result_reads_back_from_its_json() {
        let refused = DeletedResult::Refused(DeleteRefusal::FillsHold);
        let json = serde_json::to_string(&refused).unwrap();
        assert_eq!(json, r#"{"result":"refused","reason":"fills_hold"}"#);
        assert_eq!(
            serde_json::from_str::<DeletedResult>(&json).unwrap(),
            refused
        );
    }
}
