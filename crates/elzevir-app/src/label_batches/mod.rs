// SPDX-License-Identifier: GPL-3.0-or-later
//! Label batches (docs/specs/catalog/labels.md, items 54 to 58): numbered lists of Items
//! kept for printing, and the commands that change them.
//!
//! The rules that need no database live here as pure functions: the limit of entries, the
//! description, which entries "Remove duplicates" takes and the order "Move up" and "Move
//! down" give. The store checks what needs the database (the batch exists, the Items still
//! do) in the command's transaction.

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashSet};
use std::hash::Hash;

use elzevir_domain::catalog::ItemId;
use serde::{Deserialize, Serialize};

use crate::catalog::CatalogReadError;
use crate::listing::{CatalogListing, FamilyHead};

/// The most entries a batch holds, as one print takes today (item 54).
pub const MAX_ENTRIES: usize = 5_000;

/// The longest description, in characters (item 54).
pub const MAX_DESCRIPTION: usize = 500;

/// A label batch's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LabelBatchId(pub i64);

/// One entry of a batch: one Item at one place (Koha's `label_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntryId(pub i64);

/// Which way "Move up" and "Move down" take the checked entries (item 57).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    /// One place towards the start.
    Up,
    /// One place towards the end.
    Down,
}

/// A change to the label batches (items 54 to 57).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelBatchCommand {
    /// Creates a batch with `items` in order (none for an empty one).
    Create {
        /// The description, if any.
        description: Option<String>,
        /// The Items, in order; one may come more than once.
        items: Vec<ItemId>,
    },
    /// Appends `items` to a batch, in order.
    Add {
        /// The batch.
        batch: LabelBatchId,
        /// The Items, in order.
        items: Vec<ItemId>,
    },
    /// Removes the chosen entries.
    Remove {
        /// The batch.
        batch: LabelBatchId,
        /// The entries.
        entries: Vec<EntryId>,
    },
    /// Keeps the first entry of each Item and removes the rest (Koha: `remove_duplicates`).
    RemoveDuplicates {
        /// The batch.
        batch: LabelBatchId,
    },
    /// Moves the chosen entries one place.
    Move {
        /// The batch.
        batch: LabelBatchId,
        /// The entries.
        entries: Vec<EntryId>,
        /// Which way.
        direction: Direction,
    },
    /// Saves the description; `None` clears it.
    Describe {
        /// The batch.
        batch: LabelBatchId,
        /// The description.
        description: Option<String>,
    },
    /// Deletes the batch and its entries.
    Delete {
        /// The batch.
        batch: LabelBatchId,
    },
}

impl LabelBatchCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "labels.create_batch",
            Self::Add { .. } => "labels.add_to_batch",
            Self::Remove { .. } => "labels.remove_from_batch",
            Self::RemoveDuplicates { .. } => "labels.remove_batch_duplicates",
            Self::Move { .. } => "labels.move_in_batch",
            Self::Describe { .. } => "labels.describe_batch",
            Self::Delete { .. } => "labels.delete_batch",
        }
    }

    /// The command with its description trimmed (empty text is none), after the rules that
    /// need no database.
    ///
    /// # Errors
    ///
    /// [`LabelBatchRefusal::DescriptionTooLong`], [`LabelBatchRefusal::TooMany`] for a new
    /// batch or an addition past [`MAX_ENTRIES`] by itself, and
    /// [`LabelBatchRefusal::NothingChosen`] for an addition, removal or move of nothing.
    pub fn checked(&self) -> Result<Self, LabelBatchRefusal> {
        match self {
            Self::Create { description, items } => Ok(Self::Create {
                description: description_checked(description.as_deref())?,
                items: within_limit(0, items)?,
            }),
            Self::Describe { batch, description } => Ok(Self::Describe {
                batch: *batch,
                description: description_checked(description.as_deref())?,
            }),
            Self::Add { items, .. } if items.is_empty() => Err(LabelBatchRefusal::NothingChosen),
            Self::Add { batch, items } => Ok(Self::Add {
                batch: *batch,
                items: within_limit(0, items)?,
            }),
            Self::Remove { entries, .. } | Self::Move { entries, .. } if entries.is_empty() => {
                Err(LabelBatchRefusal::NothingChosen)
            }
            _ => Ok(self.clone()),
        }
    }
}

/// `items` when a batch holding `has` entries can take them all (item 56).
///
/// # Errors
///
/// [`LabelBatchRefusal::TooMany`] when the batch would pass [`MAX_ENTRIES`].
pub fn within_limit(has: usize, items: &[ItemId]) -> Result<Vec<ItemId>, LabelBatchRefusal> {
    if has.saturating_add(items.len()) > MAX_ENTRIES {
        Err(LabelBatchRefusal::TooMany {
            has,
            adding: items.len(),
        })
    } else {
        Ok(items.to_vec())
    }
}

/// The description trimmed, none when empty.
fn description_checked(description: Option<&str>) -> Result<Option<String>, LabelBatchRefusal> {
    trimmed_description(description).ok_or(LabelBatchRefusal::DescriptionTooLong)
}

/// A batch's description trimmed (`Some(None)` when empty), or `None` when it is longer
/// than [`MAX_DESCRIPTION`]; card batches share the rule (patron-cards.md, item 32).
#[must_use]
pub fn trimmed_description(description: Option<&str>) -> Option<Option<String>> {
    let trimmed = description.map(str::trim).filter(|text| !text.is_empty());
    match trimmed {
        Some(text) if text.chars().count() > MAX_DESCRIPTION => None,
        _ => Some(trimmed.map(str::to_owned)),
    }
}

/// The entries "Remove duplicates" takes: every entry of an Item (or a patron, for card
/// batches) after its first, in batch order (item 57; Koha:
/// `C4::Creators::Batch::remove_duplicates`).
#[must_use]
pub fn duplicates<E: Copy, K: Eq + Hash + Copy>(entries: &[(E, K)]) -> Vec<E> {
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter(|(_, item)| !seen.insert(*item))
        .map(|(entry, _)| *entry)
        .collect()
}

/// The batch's order after the `chosen` entries move one place `direction` (item 57).
/// Chosen entries side by side move together; one already at the end it moves to stays,
/// and so do the chosen entries against it.
#[must_use]
pub fn moved<E: Copy + Ord>(order: &[E], chosen: &BTreeSet<E>, direction: Direction) -> Vec<E> {
    let forward: Vec<E> = match direction {
        Direction::Up => order.to_vec(),
        Direction::Down => order.iter().rev().copied().collect(),
    };
    // Walking towards the end, an unchosen entry waits while the chosen ones after it pass
    // it, then takes its place behind them.
    let mut result = Vec::with_capacity(forward.len());
    let mut waiting: Option<E> = None;
    for entry in forward {
        if chosen.contains(&entry) {
            result.push(entry);
        } else {
            result.extend(waiting.replace(entry));
        }
    }
    result.extend(waiting);
    if direction == Direction::Down {
        result.reverse();
    }
    result
}

/// What a batch command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchChanged {
    /// The batch.
    pub batch: LabelBatchId,
    /// Entries added.
    pub added: usize,
    /// Entries removed.
    pub removed: usize,
    /// Items or entries the command named that were gone by the time it ran (item 57).
    pub gone: usize,
}

/// What a label batch command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelBatchOutput {
    /// The batch was created or changed.
    Changed(BatchChanged),
    /// The batch is gone.
    Deleted(LabelBatchId),
}

/// The Items of the selected families, families in selection order and Items in listing
/// order, with or without a call number (item 56).
///
/// # Errors
/// When storage fails.
pub fn selected_items<L: CatalogListing + ?Sized>(
    listing: &L,
    heads: &[FamilyHead],
) -> Result<Vec<ItemId>, CatalogReadError> {
    Ok(listing
        .families(heads)?
        .iter()
        .flat_map(|family| &family.works)
        .flat_map(|work| &work.instances)
        .flat_map(|instance| &instance.items)
        .map(|item| item.id)
        .collect())
}

/// The batches as the short list of a way in offers them: the ten most recently changed,
/// then the rest by number, newest first (item 56).
#[must_use]
pub fn offered(mut batches: Vec<BatchSummary>) -> Vec<BatchSummary> {
    batches.sort_by(|a, b| b.changed_at.cmp(&a.changed_at).then(b.id.cmp(&a.id)));
    let mut rest = batches.split_off(batches.len().min(RECENT));
    rest.sort_by_key(|batch| std::cmp::Reverse(batch.id));
    batches.extend(rest);
    batches
}

/// How many recently changed batches a way in offers first (item 56).
pub const RECENT: usize = 10;

/// Entries on one page of the batch screen (item 57).
pub const PAGE_SIZE: usize = 100;

/// A batch as the Batches tab lists it (item 58).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchSummary {
    /// The batch.
    pub id: LabelBatchId,
    /// The description, if any.
    pub description: Option<String>,
    /// How many entries it holds.
    pub entries: usize,
    /// When it last changed, in UTC (`2026-12-12T10:00:00Z`).
    pub changed_at: String,
    /// The login of who changed it last, while the account exists.
    pub changed_by: Option<String>,
}

/// One entry as the batch screen shows it (item 57).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchEntry {
    /// The entry.
    pub entry: EntryId,
    /// Its place in the batch, from 1, counted in order (gaps left by removals closed).
    pub position: usize,
    /// The Item.
    pub item: ItemId,
    /// The Instance's title.
    pub title: String,
    /// The Item's call number.
    pub call_number: Option<String>,
    /// The Item's barcode.
    pub barcode: Option<String>,
    /// The Item type's name.
    pub item_type: Option<String>,
    /// The home branch's name.
    pub branch: Option<String>,
}

/// One page of a batch (item 57).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPage {
    /// The batch.
    pub batch: BatchSummary,
    /// When it was created, in UTC.
    pub created_at: String,
    /// The login of who created it, while the account exists.
    pub created_by: Option<String>,
    /// The page shown, from 1, at most the last page.
    pub page: usize,
    /// The entries of the page, in order.
    pub entries: Vec<BatchEntry>,
}

impl BatchPage {
    /// How many pages the batch takes (one when it is empty).
    #[must_use]
    pub const fn pages(&self) -> usize {
        pages(self.batch.entries)
    }
}

/// How many pages of [`PAGE_SIZE`] entries `entries` take (one when there are none).
#[must_use]
pub const fn pages(entries: usize) -> usize {
    if entries == 0 {
        1
    } else {
        entries.div_ceil(PAGE_SIZE)
    }
}

/// Why the label batches could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LabelBatchError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] LabelBatchRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("label batches unavailable: {0}")]
    Unavailable(String),
}

/// The label batches, read and changed (items 54 to 58).
pub trait LabelBatches: Send + Sync {
    /// Every batch, newest first.
    ///
    /// # Errors
    /// [`LabelBatchError::Unavailable`] when storage fails.
    fn label_batches(&self) -> Result<Vec<BatchSummary>, LabelBatchError>;

    /// Page `page` (from 1; past the end gives the last) of a batch, or `None` when there
    /// is no such batch.
    ///
    /// # Errors
    /// [`LabelBatchError::Unavailable`] when storage fails.
    fn label_batch(
        &self,
        id: LabelBatchId,
        page: usize,
    ) -> Result<Option<BatchPage>, LabelBatchError>;

    /// Every Item of a batch in entry order, an Item named twice coming twice, or `None`
    /// when there is no such batch (item 63).
    ///
    /// # Errors
    /// [`LabelBatchError::Unavailable`] when storage fails.
    fn label_batch_items(&self, id: LabelBatchId) -> Result<Option<Vec<ItemId>>, LabelBatchError>;

    /// The library's printing defaults (item 65).
    ///
    /// # Errors
    /// [`LabelBatchError::Unavailable`] when storage fails.
    fn label_print_defaults(&self)
    -> Result<crate::label_printing::PrintDefaults, LabelBatchError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`LabelBatchError`] when it is refused or storage fails.
    fn change_label_batch(
        &self,
        actor: crate::staff::StaffId,
        command: LabelBatchCommand,
    ) -> Result<LabelBatchOutput, LabelBatchError>;
}

/// Why a label batch command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LabelBatchRefusal {
    /// No batch has this number.
    #[error("there is no label batch {}", .0.0)]
    UnknownBatch(LabelBatchId),
    /// The batch would pass [`MAX_ENTRIES`] (item 56).
    #[error("the batch has {has} entries and {adding} more would pass the limit")]
    TooMany {
        /// Entries it has.
        has: usize,
        /// Entries that would be added.
        adding: usize,
    },
    /// The description is longer than [`MAX_DESCRIPTION`].
    #[error("the description is too long")]
    DescriptionTooLong,
    /// Nothing to add, remove or move.
    #[error("nothing was chosen")]
    NothingChosen,
}
