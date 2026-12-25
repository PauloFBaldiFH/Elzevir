// SPDX-License-Identifier: GPL-3.0-or-later
//! Card batches (docs/specs/circulation/patron-cards.md, items 32 to 37): numbered lists of
//! patrons kept for printing their cards, and the commands that change them.
//!
//! They follow label batches ([`crate::label_batches`]) and share their pure rules (the
//! description, "Remove duplicates", "Move up" and "Move down", the short list and the
//! pages); the store checks what needs the database (the batch exists, the patrons still
//! do) in the command's transaction.

mod print;
#[cfg(test)]
mod tests;

use elzevir_domain::patron::PatronId;
use serde::{Deserialize, Serialize};

use crate::label_batches::trimmed_description;
pub use crate::label_batches::{Direction, PAGE_SIZE, RECENT, pages};
use crate::print_settings::{CardDesignId, SheetId};
use crate::staff::StaffId;
pub use print::{MAX_PRINT, PatronCardData, PrintedValue};

/// The most entries a card batch holds (item 32).
pub const MAX_ENTRIES: usize = 1_000;

/// A card batch's number, counted apart from label batches' (item 32).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CardBatchId(pub i64);

/// One entry of a card batch: one patron at one place (Koha's `label_id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CardEntryId(pub i64);

/// A change to the card batches (items 32 to 36).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardBatchCommand {
    /// Creates a batch with `patrons` in order (none for an empty one).
    Create {
        /// The description, if any.
        description: Option<String>,
        /// The patrons, in order; one may come more than once.
        patrons: Vec<PatronId>,
    },
    /// Appends `patrons` to a batch, in order.
    Add {
        /// The batch.
        batch: CardBatchId,
        /// The patrons, in order.
        patrons: Vec<PatronId>,
    },
    /// Removes the chosen entries.
    Remove {
        /// The batch.
        batch: CardBatchId,
        /// The entries.
        entries: Vec<CardEntryId>,
    },
    /// Keeps the first entry of each patron and removes the rest (Koha:
    /// `remove_duplicates`).
    RemoveDuplicates {
        /// The batch.
        batch: CardBatchId,
    },
    /// Moves the chosen entries one place.
    Move {
        /// The batch.
        batch: CardBatchId,
        /// The entries.
        entries: Vec<CardEntryId>,
        /// Which way.
        direction: Direction,
    },
    /// Saves the description; `None` clears it.
    Describe {
        /// The batch.
        batch: CardBatchId,
        /// The description.
        description: Option<String>,
    },
    /// Deletes the batch and its entries.
    Delete {
        /// The batch.
        batch: CardBatchId,
    },
    /// Records a print of cards (item 44): who printed is the actor; the patrons are not
    /// named, since a card holds a name and a card number.
    Print {
        /// The batch printed, or `None` for an ad-hoc list.
        batch: Option<CardBatchId>,
        /// How many cards.
        cards: usize,
        /// The front design.
        design: CardDesignId,
    },
}

impl CardBatchCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Create { .. } => "cards.create_batch",
            Self::Add { .. } => "cards.add_to_batch",
            Self::Remove { .. } => "cards.remove_from_batch",
            Self::RemoveDuplicates { .. } => "cards.remove_batch_duplicates",
            Self::Move { .. } => "cards.move_in_batch",
            Self::Describe { .. } => "cards.describe_batch",
            Self::Delete { .. } => "cards.delete_batch",
            Self::Print { .. } => "cards.print",
        }
    }

    /// The command with its description trimmed (empty text is none), after the rules that
    /// need no database.
    ///
    /// # Errors
    ///
    /// [`CardBatchRefusal::DescriptionTooLong`], [`CardBatchRefusal::TooMany`] for a new
    /// batch or an addition past [`MAX_ENTRIES`] by itself, and
    /// [`CardBatchRefusal::NothingChosen`] for an addition, removal or move of nothing.
    pub fn checked(&self) -> Result<Self, CardBatchRefusal> {
        let described = |description: &Option<String>| {
            trimmed_description(description.as_deref()).ok_or(CardBatchRefusal::DescriptionTooLong)
        };
        match self {
            Self::Create {
                description,
                patrons,
            } => Ok(Self::Create {
                description: described(description)?,
                patrons: within_limit(0, patrons)?,
            }),
            Self::Describe { batch, description } => Ok(Self::Describe {
                batch: *batch,
                description: described(description)?,
            }),
            Self::Add { patrons, .. } if patrons.is_empty() => Err(CardBatchRefusal::NothingChosen),
            Self::Add { batch, patrons } => Ok(Self::Add {
                batch: *batch,
                patrons: within_limit(0, patrons)?,
            }),
            Self::Remove { entries, .. } | Self::Move { entries, .. } if entries.is_empty() => {
                Err(CardBatchRefusal::NothingChosen)
            }
            Self::Print { cards: 0, .. } => Err(CardBatchRefusal::NothingChosen),
            Self::Print { cards, .. } if *cards > MAX_PRINT => {
                Err(CardBatchRefusal::TooManyCards(*cards))
            }
            _ => Ok(self.clone()),
        }
    }
}

/// `patrons` when a batch holding `has` entries can take them all (item 35).
///
/// # Errors
///
/// [`CardBatchRefusal::TooMany`] when the batch would pass [`MAX_ENTRIES`].
pub fn within_limit(has: usize, patrons: &[PatronId]) -> Result<Vec<PatronId>, CardBatchRefusal> {
    if has.saturating_add(patrons.len()) > MAX_ENTRIES {
        Err(CardBatchRefusal::TooMany {
            has,
            adding: patrons.len(),
        })
    } else {
        Ok(patrons.to_vec())
    }
}

/// What a card batch command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardBatchChanged {
    /// The batch.
    pub batch: CardBatchId,
    /// Entries added.
    pub added: usize,
    /// Entries removed.
    pub removed: usize,
    /// Patrons or entries the command named that were gone, deleted or anonymized, by the
    /// time it ran (item 36).
    pub gone: usize,
}

/// What a card batch command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardBatchOutput {
    /// The batch was created or changed.
    Changed(CardBatchChanged),
    /// The batch is gone.
    Deleted(CardBatchId),
    /// A print was recorded in the audit log (item 44).
    Printed,
}

/// A card batch as the Card batches list shows it (item 37).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBatchSummary {
    /// The batch.
    pub id: CardBatchId,
    /// The description, if any.
    pub description: Option<String>,
    /// How many entries it holds.
    pub entries: usize,
    /// When it last changed, in UTC (`2026-12-12T10:00:00Z`).
    pub changed_at: String,
    /// The login of who changed it last, while the account exists.
    pub changed_by: Option<String>,
}

/// The batches as the short list of a way in offers them: the ten most recently changed,
/// then the rest by number, newest first (item 35).
#[must_use]
pub fn offered(mut batches: Vec<CardBatchSummary>) -> Vec<CardBatchSummary> {
    batches.sort_by(|a, b| b.changed_at.cmp(&a.changed_at).then(b.id.cmp(&a.id)));
    let mut rest = batches.split_off(batches.len().min(RECENT));
    rest.sort_by_key(|batch| std::cmp::Reverse(batch.id));
    batches.extend(rest);
    batches
}

/// One entry as the batch screen shows it: the data of section 1, item 2 (item 36).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBatchEntry {
    /// The entry.
    pub entry: CardEntryId,
    /// Its place in the batch, from 1, counted in order (gaps left by removals closed).
    pub position: usize,
    /// The patron.
    pub patron: PatronId,
    /// The patron's name, given name first.
    pub name: String,
    /// The card number.
    pub card_number: String,
    /// The category's name.
    pub category: Option<String>,
    /// The home branch's name.
    pub branch: Option<String>,
    /// The enrolment's expiry date (`2027-03-12`).
    pub expires_on: Option<String>,
}

/// One page of a card batch (item 36).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardBatchPage {
    /// The batch.
    pub batch: CardBatchSummary,
    /// When it was created, in UTC.
    pub created_at: String,
    /// The login of who created it, while the account exists.
    pub created_by: Option<String>,
    /// The page shown, from 1, at most the last page.
    pub page: usize,
    /// The entries of the page, in order.
    pub entries: Vec<CardBatchEntry>,
}

impl CardBatchPage {
    /// How many pages the batch takes (one when it is empty).
    #[must_use]
    pub const fn pages(&self) -> usize {
        pages(self.batch.entries)
    }
}

/// The most card numbers one addition reads (item 34).
pub const MAX_LINES: usize = 1_000;

/// Card numbers pasted on the batch screen (item 34): split on spaces, tabs and line
/// breaks, each kept once in the order first met.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardList {
    /// The distinct card numbers, as typed.
    pub numbers: Vec<String>,
    /// How many lines repeated a card number met before.
    pub repeated: usize,
}

impl CardList {
    /// Reads the pasted text.
    ///
    /// # Errors
    ///
    /// [`CardListRefusal::Empty`] when it holds no card number, and
    /// [`CardListRefusal::TooManyLines`] past [`MAX_LINES`].
    pub fn read(text: &str) -> Result<Self, CardListRefusal> {
        let lines: Vec<&str> = text.split_whitespace().collect();
        if lines.is_empty() {
            return Err(CardListRefusal::Empty);
        }
        if lines.len() > MAX_LINES {
            return Err(CardListRefusal::TooManyLines(lines.len()));
        }
        let mut seen = std::collections::HashSet::new();
        let numbers: Vec<String> = lines
            .iter()
            .filter(|line| seen.insert(**line))
            .map(|line| (*line).to_owned())
            .collect();
        Ok(Self {
            repeated: lines.len() - numbers.len(),
            numbers,
        })
    }
}

/// Why a pasted list is refused whole (item 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CardListRefusal {
    /// The box holds no card number.
    #[error("the list holds no card number")]
    Empty,
    /// The box holds more lines than [`MAX_LINES`].
    #[error("the list holds {0} lines")]
    TooManyLines(usize),
}

/// The card design and cards sheet the quick prints use (item 45). Either is `None` only
/// in a database the migration did not set them in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardPrintDefaults {
    /// The default card design.
    pub design: Option<CardDesignId>,
    /// The default cards sheet.
    pub sheet: Option<SheetId>,
}

/// Why the card batches could not be read or changed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CardBatchError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] CardBatchRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("card batches unavailable: {0}")]
    Unavailable(String),
}

/// The card batches, read and changed (items 32 to 37).
pub trait CardBatches: Send + Sync {
    /// Every batch, newest first.
    ///
    /// # Errors
    /// [`CardBatchError::Unavailable`] when storage fails.
    fn card_batches(&self) -> Result<Vec<CardBatchSummary>, CardBatchError>;

    /// Page `page` (from 1; past the end gives the last) of a batch, or `None` when there
    /// is no such batch.
    ///
    /// # Errors
    /// [`CardBatchError::Unavailable`] when storage fails.
    fn card_batch(
        &self,
        id: CardBatchId,
        page: usize,
    ) -> Result<Option<CardBatchPage>, CardBatchError>;

    /// Every patron of a batch in entry order, a patron named twice coming twice, or
    /// `None` when there is no such batch (item 43).
    ///
    /// # Errors
    /// [`CardBatchError::Unavailable`] when storage fails.
    fn card_batch_patrons(&self, id: CardBatchId) -> Result<Option<Vec<PatronId>>, CardBatchError>;

    /// For each card number, the patron it finds as the staff search by card number does
    /// (item 34): whose card it is, else whose card it was before a replacement; never an
    /// anonymized patron, nor one `actor` does not see (staff-profiles.md, item 42c).
    ///
    /// # Errors
    /// [`CardBatchError::Unavailable`] when storage fails.
    fn patrons_by_card(
        &self,
        actor: StaffId,
        numbers: &[String],
    ) -> Result<Vec<Option<PatronId>>, CardBatchError>;

    /// For each patron, what a card prints of them, or `None` for a patron deleted or
    /// anonymized (item 39) or that `actor` does not see; one pass for the whole print.
    ///
    /// # Errors
    /// [`CardBatchError::Unavailable`] when storage fails.
    fn card_data(
        &self,
        actor: StaffId,
        patrons: &[PatronId],
    ) -> Result<Vec<Option<PatronCardData>>, CardBatchError>;

    /// The library's card printing defaults (item 45).
    ///
    /// # Errors
    /// [`CardBatchError::Unavailable`] when storage fails.
    fn card_print_defaults(&self) -> Result<CardPrintDefaults, CardBatchError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`CardBatchError`] when it is refused or storage fails.
    fn change_card_batch(
        &self,
        actor: StaffId,
        command: CardBatchCommand,
    ) -> Result<CardBatchOutput, CardBatchError>;
}

/// Why a card batch command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CardBatchRefusal {
    /// No batch has this number.
    #[error("there is no card batch {}", .0.0)]
    UnknownBatch(CardBatchId),
    /// The batch would pass [`MAX_ENTRIES`] (item 35).
    #[error("the batch has {has} entries and {adding} more would pass the limit")]
    TooMany {
        /// Entries it has.
        has: usize,
        /// Entries that would be added.
        adding: usize,
    },
    /// The description is longer than [`crate::label_batches::MAX_DESCRIPTION`].
    #[error("the description is too long")]
    DescriptionTooLong,
    /// Nothing to add, remove, move or print.
    #[error("nothing was chosen")]
    NothingChosen,
    /// A print of more than [`MAX_PRINT`] cards (item 43).
    #[error("{0} cards are more than one print takes")]
    TooManyCards(usize),
}
