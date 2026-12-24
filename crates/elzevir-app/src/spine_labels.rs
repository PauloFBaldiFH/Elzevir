// SPDX-License-Identifier: GPL-3.0-or-later
//! The spine labels that no longer say the call number of their Item
//! (docs/specs/catalog/call-number.md, section 46; CN-18).
//!
//! A batch of call numbers changes records, and the labels stay on the books. The queue holds
//! those labels until a person says that the new one is on the book: a printed sheet proves
//! nothing, since a print may fail.

use elzevir_domain::catalog::{BatchId, BranchId, InstanceId, ItemId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::call_batches::CallBatchRefusal;
use crate::item_list::MAX_LIST;

/// How many labels a page of the queue shows.
pub const PAGE: usize = 100;

/// What a person says of some labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LabelNews {
    /// The label on the book says the number seen, or was taken off when there is none.
    OnTheBook,
    /// It is left for later.
    SetAside,
    /// It waits again: it was left for later, or is not on the book after all.
    Waits,
}

impl LabelNews {
    /// Every one.
    pub const ALL: [Self; 3] = [Self::OnTheBook, Self::SetAside, Self::Waits];

    /// Its stable name, in forms.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OnTheBook => "on_the_book",
            Self::SetAside => "set_aside",
            Self::Waits => "waits",
        }
    }

    /// Short, stable name of its command for the audit log.
    pub(crate) const fn kind(self) -> &'static str {
        match self {
            Self::OnTheBook => "catalog.spine_labels_replaced",
            Self::SetAside => "catalog.spine_labels_set_aside",
            Self::Waits => "catalog.spine_labels_wait",
        }
    }

    /// The one named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|news| news.name() == name)
    }
}

/// Records what a person says of the labels of some Items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TellLabels {
    /// The Items, each once, with the number the person saw, `None` for an Item without one.
    pub items: Vec<(ItemId, Option<String>)>,
    /// What is said of them.
    pub news: LabelNews,
    /// When.
    pub at: Timestamp,
}

impl TellLabels {
    /// Checks the list before anything is written.
    ///
    /// # Errors
    /// [`CallBatchRefusal::Size`] for no Item or more than [`MAX_LIST`], and
    /// [`CallBatchRefusal::Repeated`] for one that comes twice.
    pub fn check(&self) -> Result<(), CallBatchRefusal> {
        crate::call_batches::check_list(self.items.iter().map(|(item, _)| *item), MAX_LIST)
    }
}

/// What a [`TellLabels`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LabelsTold {
    /// The Items whose label changed its state, with their records.
    pub changed: Vec<(ItemId, InstanceId)>,
    /// How many already stood as told.
    pub right: usize,
    /// The Items that are not in the queue, were deleted, or have another number than the one
    /// the person saw: a label printed with that number would be wrong.
    pub other: Vec<ItemId>,
}

/// Where the label of an Item stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LabelStanding {
    /// The label on the book says another number.
    Waiting,
    /// The same, and a person left it for later.
    SetAside,
    /// A person said that the new label is on the book.
    Replaced,
    /// The number came back before the label was replaced, so the old label is right.
    CameBack,
}

impl LabelStanding {
    /// Every one, in the order a page offers them.
    pub const ALL: [Self; 4] = [
        Self::Waiting,
        Self::SetAside,
        Self::Replaced,
        Self::CameBack,
    ];

    /// Its stable name, in addresses.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::SetAside => "set_aside",
            Self::Replaced => "replaced",
            Self::CameBack => "came_back",
        }
    }

    /// The one named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|stands| stands.name() == name)
    }
}

/// Which labels a page asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LabelQuery {
    /// Where they stand.
    pub standing: LabelStanding,
    /// Only the Items of this home branch.
    pub branch: Option<BranchId>,
    /// Only the Items whose number this batch was the last to change.
    pub batch: Option<BatchId>,
    /// The page, from 1.
    pub page: usize,
}

/// One label of the queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpineLabel {
    /// The Item.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: Option<String>,
    /// The title of its record.
    pub title: String,
    /// The name of its home branch.
    pub branch: String,
    /// The number on the label the book had when it entered the queue.
    pub on_book: Option<String>,
    /// The number of the Item now.
    pub number: Option<String>,
    /// The last batch that changed the number.
    pub batch: BatchId,
    /// When, and the login of who said it, for a label a person told something of.
    pub told: Option<(Timestamp, Option<String>)>,
}

/// A page of the queue.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpineLabelPage {
    /// The labels of the page. Those that wait come in the order of the old numbers, which is
    /// where the books still stand.
    pub labels: Vec<SpineLabel>,
    /// How many labels stand in each way, in the branch and batch asked for, in the order of
    /// [`LabelStanding::ALL`].
    pub counts: [usize; 4],
    /// The home branches of the labels in the queue, by name.
    pub branches: Vec<(BranchId, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_told_names_each_item_once() {
        let tell = |items: Vec<i64>| {
            TellLabels {
                items: items.into_iter().map(|item| (ItemId(item), None)).collect(),
                news: LabelNews::OnTheBook,
                at: Timestamp::UNIX_EPOCH,
            }
            .check()
        };
        assert_eq!(tell(vec![1, 2]), Ok(()));
        assert!(matches!(tell(vec![]), Err(CallBatchRefusal::Size { .. })));
        assert_eq!(tell(vec![1, 1]), Err(CallBatchRefusal::Repeated(ItemId(1))));
    }

    #[test]
    fn the_names_are_read_back() {
        for news in LabelNews::ALL {
            assert_eq!(LabelNews::from_name(news.name()), Some(news));
        }
        for stands in LabelStanding::ALL {
            assert_eq!(LabelStanding::from_name(stands.name()), Some(stands));
        }
        assert_eq!(LabelNews::from_name(""), None);
        assert_eq!(LabelStanding::from_name(""), None);
    }
}
