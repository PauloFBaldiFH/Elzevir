// SPDX-License-Identifier: GPL-3.0-or-later
//! The deletion of the Items of a list, each Item checked alone
//! (docs/specs/catalog/item-batches.md, items 23 to 29).
//!
//! Koha: `Koha::BackgroundJob::BatchDeleteItem` runs `Koha::Item::safe_delete` for each
//! Item, which refuses for the first reason `safe_to_delete` finds.

use elzevir_domain::catalog::{InstanceId, ItemId};
use serde::{Deserialize, Serialize};

use crate::item_list::{ListRefusal, MAX_LIST};

/// A deletion of the Items of a list (item 26).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDeletion {
    /// The Items the report read, each once, by Item number (item 25).
    pub items: Vec<ItemId>,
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
        Ok(Self { items: distinct })
    }

    /// This deletion with its rules checked again, as the writer does for a command that
    /// may come from anywhere that serializes one.
    ///
    /// # Errors
    /// As [`ItemDeletion::new`].
    pub fn rechecked(&self) -> Result<Self, ListRefusal> {
        Self::new(self.items.clone())
    }
}

/// Why an Item is not deleted: the first that applies, in this order (items 23 and 24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeleteRefusal {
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
}

impl DeleteRefusal {
    /// Every reason, in the order the writer checks them.
    pub const ALL: [Self; 6] = [
        Self::OnLoan,
        Self::FillsHold,
        Self::HasHolds,
        Self::Linked,
        Self::LastItemForHold,
        Self::InTransit,
    ];

    /// The reason's name, as Fluent keys and the audit log use it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OnLoan => "on-loan",
            Self::FillsHold => "fills-hold",
            Self::HasHolds => "has-holds",
            Self::Linked => "linked",
            Self::LastItemForHold => "last-item-for-hold",
            Self::InTransit => "in-transit",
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
        let by_hand = ItemDeletion { items: Vec::new() };
        assert_eq!(by_hand.rechecked(), Err(ListRefusal::Empty));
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
