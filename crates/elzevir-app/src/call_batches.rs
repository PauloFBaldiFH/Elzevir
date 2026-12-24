// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying reviewed call numbers to many Items, by a numbered batch that is undone as a whole
//! (docs/specs/catalog/call-number.md, section 43; CN-17; ADR 0026, decisions 10 and 11).
//!
//! The numbers are the ones a person reviewed: the writer composes none. It leaves an Item as
//! it is when anything that was read for the review has changed since.

use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::call_number::ShelfArea;
use crate::catalog::{CatalogOutput, CatalogRefusal};

/// Most Items of one batch.
pub const MAX_ITEMS: usize = 20_000;

/// Most Items of one slice, which is one transaction of the writer.
pub const SLICE: usize = 50;

/// Longest call number, in characters.
pub const MAX_NUMBER: usize = 200;

/// A reviewed number for one Item, with what the review had read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewNumber {
    /// The Item.
    pub item: ItemId,
    /// The version of the Item when its number was proposed.
    pub item_version: i64,
    /// The version of its record then: the class, the author and the title come from it.
    pub record_version: i64,
    /// The number the person reviewed.
    pub number: String,
    /// Where another book may not have the same number, as its profile says.
    pub shelf: ShelfArea,
}

/// A write of a batch of call numbers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallBatchCommand {
    /// Opens a batch in the register, which gives its number.
    Open {
        /// How many Items the whole batch is for.
        asked: u32,
        /// The mark of the profiles and author tables the person reviewed (section 41,
        /// item 8).
        rules: String,
        /// When.
        at: Timestamp,
    },
    /// Writes the numbers of one slice.
    Apply {
        /// The batch.
        batch: BatchId,
        /// The mark of the rules the numbers of this slice were proposed by.
        rules: String,
        /// The Items, at most [`SLICE`], each once.
        numbers: Vec<NewNumber>,
        /// Whether it is the last slice.
        last: bool,
        /// When.
        at: Timestamp,
    },
    /// Gives the next Items of the batch the number they had, at most [`SLICE`] of them.
    Undo {
        /// The batch.
        batch: BatchId,
        /// When.
        at: Timestamp,
    },
}

impl CallBatchCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open { .. } => "catalog.open_call_batch",
            Self::Apply { .. } => "catalog.apply_call_batch",
            Self::Undo { .. } => "catalog.undo_call_batch",
        }
    }

    /// The batch whose numbers it writes, and whether it gives the old ones back.
    #[must_use]
    pub const fn batch(&self) -> Option<(BatchId, bool)> {
        match self {
            Self::Open { .. } => None,
            Self::Apply { batch, .. } => Some((*batch, false)),
            Self::Undo { batch, .. } => Some((*batch, true)),
        }
    }
}

/// Why an Item was left as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CallObstacle {
    /// The Item was deleted.
    Gone,
    /// The library chose to keep the number it has (section 44).
    Kept,
    /// The Item or its record changed after the review.
    ChangedMeanwhile,
    /// Another book has the number.
    Taken,
}

impl CallObstacle {
    /// Its stable name, stored with the batch.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Kept => "kept",
            Self::ChangedMeanwhile => "changed_meanwhile",
            Self::Taken => "taken",
        }
    }
}

/// What one command of a batch did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSlice {
    /// The batch.
    pub batch: BatchId,
    /// The Items whose number was written, or given back, with their records.
    pub changed: Vec<(ItemId, InstanceId)>,
    /// The Items an application left as they were, and why.
    pub left: Vec<(ItemId, CallObstacle)>,
    /// How many already had the number.
    pub right: usize,
    /// How many an earlier slice of the batch had already dealt with, or, when undoing, have
    /// another number now and keep it.
    pub kept: usize,
    /// Whether the batch, or its undoing, has ended.
    pub finished: bool,
}

/// The Items whose call number `output` changed, or marked, with their records.
pub(crate) fn items_of(output: &CatalogOutput) -> &[(ItemId, InstanceId)] {
    match output {
        CatalogOutput::CallNumbers(slice) => &slice.changed,
        CatalogOutput::NumbersKept(kept) => &kept.changed,
        _ => &[],
    }
}

/// Why a command of a batch was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CallBatchRefusal {
    /// No Item, or more than one batch or one slice takes.
    #[error("{asked} items, and between 1 and {max} are taken")]
    Size {
        /// How many were given.
        asked: usize,
        /// The most taken.
        max: usize,
    },
    /// A slice names an Item twice.
    #[error("item {} is twice in the slice", .0.0)]
    Repeated(ItemId),
    /// A number that is empty, too long, or holds a line break or another control character.
    #[error("item {} has a call number that cannot be written", .0.0)]
    Number(ItemId),
    /// The profiles or the author tables are not the ones the person reviewed.
    #[error("the rules of batch {} changed after the review", .0.0)]
    Rules(BatchId),
    /// No batch of call numbers has this number.
    #[error("there is no batch of call numbers {}", .0.0)]
    Unknown(BatchId),
    /// The batch has ended, or began to be undone.
    #[error("batch {} has ended", .0.0)]
    Ended(BatchId),
    /// The batch was already undone.
    #[error("batch {} was undone", .0.0)]
    Undone(BatchId),
}

impl From<CallBatchRefusal> for CatalogRefusal {
    fn from(refusal: CallBatchRefusal) -> Self {
        Self::CallNumbers(refusal)
    }
}

/// Checks what a slice says before anything is written.
///
/// # Errors
/// The first of [`CallBatchRefusal::Size`], [`CallBatchRefusal::Repeated`] and
/// [`CallBatchRefusal::Number`] that applies.
pub fn check_slice(numbers: &[NewNumber]) -> Result<(), CallBatchRefusal> {
    if numbers.is_empty() || numbers.len() > SLICE {
        return Err(CallBatchRefusal::Size {
            asked: numbers.len(),
            max: SLICE,
        });
    }
    let mut seen = std::collections::BTreeSet::new();
    for new in numbers {
        if !seen.insert(new.item) {
            return Err(CallBatchRefusal::Repeated(new.item));
        }
        let number = &new.number;
        if number.trim().is_empty()
            || number.chars().count() > MAX_NUMBER
            || number.contains(char::is_control)
        {
            return Err(CallBatchRefusal::Number(new.item));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(item: i64, number: &str) -> NewNumber {
        NewNumber {
            item: ItemId(item),
            item_version: 1,
            record_version: 1,
            number: number.to_owned(),
            shelf: ShelfArea::Library,
        }
    }

    #[test]
    fn a_slice_is_refused_by_its_size_a_repeated_item_or_a_number_no_label_takes() {
        assert_eq!(check_slice(&[new(1, "340 A"), new(2, "340 B")]), Ok(()));
        let size = |asked| Err(CallBatchRefusal::Size { asked, max: SLICE });
        assert_eq!(check_slice(&[]), size(0));
        let many: Vec<NewNumber> = (0..51).map(|item| new(item, "340")).collect();
        assert_eq!(check_slice(&many), size(51));
        assert_eq!(
            check_slice(&[new(1, "340"), new(1, "341")]),
            Err(CallBatchRefusal::Repeated(ItemId(1)))
        );
        let long = "9".repeat(MAX_NUMBER + 1);
        for number in ["", "  ", "340\nA", long.as_str()] {
            assert_eq!(
                check_slice(&[new(7, number)]),
                Err(CallBatchRefusal::Number(ItemId(7))),
                "{number:?}"
            );
        }
        assert_eq!(check_slice(&[new(7, &"9".repeat(MAX_NUMBER))]), Ok(()));
    }
}
