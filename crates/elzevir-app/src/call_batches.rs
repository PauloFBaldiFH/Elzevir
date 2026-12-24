// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying reviewed call numbers to many Items, by a numbered batch that is undone as a whole
//! (docs/specs/catalog/call-number.md, section 43; CN-17; ADR 0026, decisions 10 and 11).
//!
//! The numbers are the ones a person reviewed: the writer composes none. It leaves an Item as
//! it is when anything that was read for the review has changed since.

use std::collections::{BTreeSet, HashMap};

use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::call_number::ShelfArea;
use crate::catalog::{CatalogOutput, CatalogReadError, CatalogRefusal};
use crate::editing::{CatalogEditor, Edit, EditFailed};
use crate::staff::StaffId;

/// Most Items of one batch.
pub const MAX_ITEMS: usize = 20_000;

/// Most Items of one slice, which is one transaction of the writer.
pub const SLICE: usize = 50;

/// How many batches, or Items of a batch, a page shows.
pub const PAGE: usize = crate::patron_batches::BATCH_PAGE;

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

    /// The one stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Gone, Self::Kept, Self::ChangedMeanwhile, Self::Taken]
            .into_iter()
            .find(|obstacle| obstacle.name() == name)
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

/// The Items whose call number `output` changed, marked or told a label of, with their records.
pub(crate) fn items_of(output: &CatalogOutput) -> &[(ItemId, InstanceId)] {
    match output {
        CatalogOutput::CallNumbers(slice) => &slice.changed,
        CatalogOutput::NumbersKept(kept) => &kept.changed,
        CatalogOutput::LabelsTold(told) => &told.changed,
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
    let mut seen = BTreeSet::new();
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

/// Checks a list a person sent: between 1 and `max` Items, each once.
pub(crate) fn check_list(
    items: impl ExactSizeIterator<Item = ItemId>,
    max: usize,
) -> Result<(), CallBatchRefusal> {
    let asked = items.len();
    if asked == 0 || asked > max {
        return Err(CallBatchRefusal::Size { asked, max });
    }
    let mut seen = BTreeSet::new();
    for item in items {
        if !seen.insert(item) {
            return Err(CallBatchRefusal::Repeated(item));
        }
    }
    Ok(())
}

/// The mark of a review: the rules, and each Item with the number it has and the one it gets.
/// A person confirms this mark, so what is written is what was shown, or nothing is.
#[must_use]
pub fn review_mark(rules: &str, changes: &[(ItemId, &str, &str)]) -> String {
    let mut digest = Sha256::new();
    digest.update(rules.as_bytes());
    for (item, before, after) in changes {
        digest.update([0]);
        digest.update(item.0.to_be_bytes());
        digest.update(before.as_bytes());
        digest.update([0]);
        digest.update(after.as_bytes());
    }
    format!("{:x}", digest.finalize())
}

/// Why a batch did not reach its end.
#[derive(Debug, thiserror::Error)]
#[error("{failed}")]
pub struct Stopped {
    /// The batch, when it was opened: what its slices wrote stays, and is undone by its number.
    pub batch: Option<BatchId>,
    /// What stopped it.
    pub failed: EditFailed,
}

/// Writes the numbers of a review as one batch, slice by slice. Each comes with its record.
///
/// # Errors
/// [`Stopped`] when a slice is refused or not written; the ones before it stay.
pub fn apply_all<E: CatalogEditor + ?Sized>(
    editor: &E,
    actor: StaffId,
    rules: &str,
    numbers: &[(InstanceId, NewNumber)],
    at: Timestamp,
) -> Result<BatchId, Stopped> {
    let open = CallBatchCommand::Open {
        asked: u32::try_from(numbers.len()).unwrap_or(u32::MAX),
        rules: rules.to_owned(),
        at,
    };
    let opened = one_slice(editor, actor, open);
    let batch = opened
        .map_err(|failed| Stopped {
            batch: None,
            failed,
        })?
        .batch;
    // Each slice raises once the version of the records it writes in. Their Items in the next
    // slices were read before that, and only this batch may be the reason of the difference.
    let mut raised: HashMap<InstanceId, i64> = HashMap::new();
    let slices = numbers.len().div_ceil(SLICE);
    for (slice, count) in numbers.chunks(SLICE).zip(1..) {
        let command = CallBatchCommand::Apply {
            batch,
            rules: rules.to_owned(),
            numbers: slice
                .iter()
                .map(|(record, new)| NewNumber {
                    record_version: new.record_version + raised.get(record).unwrap_or(&0),
                    ..new.clone()
                })
                .collect(),
            last: count == slices,
            at,
        };
        let done = one_slice(editor, actor, command).map_err(|failed| Stopped {
            batch: Some(batch),
            failed,
        })?;
        let records: BTreeSet<InstanceId> =
            done.changed.iter().map(|(_, record)| *record).collect();
        for record in records {
            *raised.entry(record).or_default() += 1;
        }
    }
    Ok(batch)
}

/// Undoes a batch, slice by slice.
///
/// # Errors
/// [`EditFailed`] when a slice is refused or not written; the ones before it stay, and asking
/// again goes on from there.
pub fn undo_all<E: CatalogEditor + ?Sized>(
    editor: &E,
    actor: StaffId,
    batch: BatchId,
    at: Timestamp,
) -> Result<(), EditFailed> {
    while !one_slice(editor, actor, CallBatchCommand::Undo { batch, at })?.finished {}
    Ok(())
}

fn one_slice<E: CatalogEditor + ?Sized>(
    editor: &E,
    actor: StaffId,
    command: CallBatchCommand,
) -> Result<CallSlice, EditFailed> {
    match editor.apply(actor, Edit::CallNumbers(Box::new(command)))? {
        CatalogOutput::CallNumbers(slice) => Ok(slice),
        _ => Err(EditFailed::Unavailable(
            "the writer answered with another result".to_owned(),
        )),
    }
}

/// The versions a number is proposed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Versions {
    /// Of the Item.
    pub item: i64,
    /// Of its record.
    pub record: i64,
}

/// One batch, as the register keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallBatchRow {
    /// Its number.
    pub id: BatchId,
    /// The login of who asked, while the account exists.
    pub author: Option<String>,
    /// When it began.
    pub started_at: Timestamp,
    /// Whether every slice was written.
    pub finished: bool,
    /// How many Items it was asked for.
    pub asked: usize,
    /// How many it changed.
    pub changed: usize,
    /// When it was undone, and the login of who did it.
    pub undone: Option<(Timestamp, Option<String>)>,
    /// The mark of the profiles and author tables reviewed.
    pub rules: String,
}

/// What became of an Item of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemFate {
    /// It has the number the batch wrote.
    Changed,
    /// It has the number the batch wrote, and the library keeps it now (section 44).
    KeptSince,
    /// Somebody gave it this other number since, or took the number away.
    ChangedSince(Option<String>),
    /// It is in the bin, or gone.
    DeletedSince,
    /// The undoing gave it back the number it had.
    GivenBack,
    /// The undoing left it alone: it had another number, was deleted, or its number is kept.
    LeftAtUndoing,
    /// The batch left it as it was.
    Left(CallObstacle),
}

/// An Item of a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallBatchItem {
    /// The Item.
    pub item: ItemId,
    /// Its barcode and the title of its record, while it is not deleted.
    pub book: Option<(Option<String>, String)>,
    /// The number before the batch.
    pub before: Option<String>,
    /// The number reviewed.
    pub after: String,
    /// What became of it.
    pub fate: ItemFate,
}

/// One batch with a page of its Items.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallBatchPage {
    /// The batch.
    pub batch: CallBatchRow,
    /// The Items of the page: the ones the batch left first.
    pub items: Vec<CallBatchItem>,
    /// How many Items the batch still names. One that was already right is not named.
    pub total: usize,
    /// How many the batch left as they were.
    pub left: usize,
    /// How many get their number back when it is undone.
    pub to_undo: usize,
    /// How many it changed and stay as they are when it is undone.
    pub stay: usize,
}

/// Port: the batches of call numbers, as the pages read them.
pub trait CallBatches: Send + Sync {
    /// The version of each Item and of its record; an Item that was deleted is not in the
    /// answer. Read before the numbers are proposed, they tell every change after it.
    ///
    /// # Errors
    /// When storage fails.
    fn versions(&self, items: &[ItemId]) -> Result<HashMap<ItemId, Versions>, CatalogReadError>;

    /// Page `page`, from 1, of the batches, the latest first, and how many there are.
    ///
    /// # Errors
    /// When storage fails.
    fn call_batches(&self, page: usize) -> Result<(Vec<CallBatchRow>, usize), CatalogReadError>;

    /// The batch with page `page`, from 1, of its Items, or `None` when there is none.
    ///
    /// # Errors
    /// When storage fails.
    fn call_batch(
        &self,
        batch: BatchId,
        page: usize,
    ) -> Result<Option<CallBatchPage>, CatalogReadError>;

    /// The labels the batches left to replace, as `asked` (section 46).
    ///
    /// # Errors
    /// When storage fails.
    fn spine_labels(
        &self,
        asked: &crate::spine_labels::LabelQuery,
    ) -> Result<crate::spine_labels::SpineLabelPage, CatalogReadError>;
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
    fn the_mark_of_a_review_is_of_the_rules_the_items_and_both_numbers() {
        let of = |rules, item, before, after| review_mark(rules, &[(ItemId(item), before, after)]);
        let mark = of("r", 1, "340", "341");
        assert_eq!(mark, of("r", 1, "340", "341"));
        for other in [
            of("s", 1, "340", "341"),
            of("r", 2, "340", "341"),
            of("r", 1, "", "341"),
            of("r", 1, "340", "342"),
            of("r", 1, "3403", "41"),
        ] {
            assert_ne!(mark, other);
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
