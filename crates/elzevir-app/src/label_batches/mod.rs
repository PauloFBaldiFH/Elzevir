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

use elzevir_domain::catalog::ItemId;
use serde::{Deserialize, Serialize};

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
    let trimmed = description.map(str::trim).filter(|text| !text.is_empty());
    match trimmed {
        Some(text) if text.chars().count() > MAX_DESCRIPTION => {
            Err(LabelBatchRefusal::DescriptionTooLong)
        }
        _ => Ok(trimmed.map(str::to_owned)),
    }
}

/// The entries "Remove duplicates" takes: every entry of an Item after its first, in batch
/// order (item 57; Koha: `C4::Creators::Batch::remove_duplicates`).
#[must_use]
pub fn duplicates(entries: &[(EntryId, ItemId)]) -> Vec<EntryId> {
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
pub fn moved(order: &[EntryId], chosen: &BTreeSet<EntryId>, direction: Direction) -> Vec<EntryId> {
    let forward: Vec<EntryId> = match direction {
        Direction::Up => order.to_vec(),
        Direction::Down => order.iter().rev().copied().collect(),
    };
    // Walking towards the end, an unchosen entry waits while the chosen ones after it pass
    // it, then takes its place behind them.
    let mut result = Vec::with_capacity(forward.len());
    let mut waiting: Option<EntryId> = None;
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
