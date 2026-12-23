// SPDX-License-Identifier: GPL-3.0-or-later
//! The notes patrons write about their loans, such as a torn page they found
//! (docs/specs/circulation/loan-notes.md).

use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::patron::PatronId;
use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use crate::circulation_rules::CirculationDeskError;
use crate::loans::LoanId;
use crate::staff::StaffId;

/// Most characters of a note (item 2).
pub const MAX_NOTE: usize = 500;

/// Lines on one page of the staff's list (item 4).
pub const PAGE: usize = 50;

/// Most notes marked at once (item 5).
pub const MOST_MARKED: usize = 100;

/// A note, as the patron wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanNote {
    /// The text, with its line breaks.
    pub text: String,
    /// When it was written, or changed for the last time.
    pub at: Timestamp,
}

/// One of the patron's own loans, on the page where its note is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotedLoan {
    /// The title of the Item's Instance.
    pub title: String,
    /// The Item's barcode.
    pub barcode: String,
    /// The note, when there is one.
    pub note: Option<LoanNote>,
}

/// A line of the staff's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaffNote {
    /// The loan it is about.
    pub loan: LoanId,
    /// The Item.
    pub item: ItemId,
    /// Its barcode.
    pub barcode: String,
    /// The title of its Instance.
    pub title: String,
    /// The branch the loan was made at.
    pub branch: String,
    /// Who has the Item, by name; `None` once it came back (item 8).
    pub patron: Option<(PatronId, String)>,
    /// The note.
    pub note: LoanNote,
    /// Whether the staff marked it as seen.
    pub seen: bool,
}

/// Which notes the staff ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotesAsk {
    /// The seen ones as well.
    pub all: bool,
    /// Only of the loans made at this branch.
    pub branch: Option<BranchId>,
    /// The page, from 1; one past the last reads as the last.
    pub page: usize,
}

/// A page of the staff's list, the oldest note first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NotesPage {
    /// The lines.
    pub notes: Vec<StaffNote>,
    /// How many there are in all.
    pub total: usize,
    /// The page shown, from 1.
    pub page: usize,
}

/// A note the staff mark, by its loan and the moment of the text they read: a text written
/// after it stays unseen (loan-notes.md, edge case 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRead {
    /// The loan.
    pub loan: LoanId,
    /// When the text they read was written.
    pub at: Timestamp,
}

/// A write on the notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoanNoteCommand {
    /// The patron writes, changes or removes the note of a loan of theirs; no staff member
    /// acts.
    Write {
        /// The patron.
        patron: PatronId,
        /// The Item they have.
        item: ItemId,
        /// The text, checked by [`checked_note`]; `None` removes the note.
        note: Option<String>,
        /// When, in the library's time zone.
        at: Zoned,
    },
    /// The staff mark notes as seen, or as not seen.
    Mark {
        /// Which.
        notes: Vec<NoteRead>,
        /// Seen, or not.
        seen: bool,
    },
}

impl LoanNoteCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Write { note: Some(_), .. } => "circ.write_loan_note",
            Self::Write { note: None, .. } => "circ.remove_loan_note",
            Self::Mark { .. } => "circ.mark_loan_notes",
        }
    }

    /// What `audit_log` keeps of a note: whose and of which Item, never the text (item 12).
    #[must_use]
    pub const fn audited(&self) -> Option<(PatronId, ItemId)> {
        match self {
            Self::Write { patron, item, .. } => Some((*patron, *item)),
            Self::Mark { .. } => None,
        }
    }
}

/// Why a note was not saved or marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LoanNoteRefusal {
    /// The library does not take notes about loans
    /// (`circulation.loans.patron_loan_notes`).
    #[error("the library takes no notes about loans")]
    Off,
    /// The patron does not have the Item, or uses it inside the library.
    #[error("the item is not on loan to the patron")]
    NotTheirLoan,
    /// The text is over [`MAX_NOTE`] characters.
    #[error("the note has {written} characters, over the {MAX_NOTE} allowed")]
    TooLong {
        /// Characters written.
        written: usize,
    },
    /// No note was chosen to mark.
    #[error("no note was chosen")]
    NoneChosen,
    /// More notes than [`MOST_MARKED`] at once.
    #[error("more than {MOST_MARKED} notes at once")]
    TooMany,
}

impl LoanNoteRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::Off => "loan-note-error-off",
            Self::NotTheirLoan => "loan-note-error-no-loan",
            Self::TooLong { .. } => "loan-note-error-too-long",
            Self::NoneChosen => "loan-notes-error-none",
            Self::TooMany => "loan-notes-error-too-many",
        }
    }
}

/// The text as it is kept: without the spaces around it and with one kind of line break;
/// `None` when nothing is left, which removes the note.
///
/// # Errors
/// [`LoanNoteRefusal::TooLong`] for a text over [`MAX_NOTE`].
pub fn checked_note(text: &str) -> Result<Option<String>, LoanNoteRefusal> {
    let text = text.replace("\r\n", "\n");
    let text = text.trim();
    let written = text.chars().count();
    if written > MAX_NOTE {
        return Err(LoanNoteRefusal::TooLong { written });
    }
    Ok((written > 0).then(|| text.to_owned()))
}

/// The notes, as the patron's account, the API and the circulation back office use them.
pub trait LoanNotes: Send + Sync {
    /// Whether the library takes notes now (item 1).
    ///
    /// # Errors
    /// When storage fails.
    fn taken(&self) -> Result<bool, CirculationDeskError>;

    /// The notes of the loans the patron has, by Item.
    ///
    /// # Errors
    /// When storage fails.
    fn of_patron(&self, patron: PatronId) -> Result<Vec<(ItemId, LoanNote)>, CirculationDeskError>;

    /// The patron's loan of `item`, with its note; `None` when it takes no note of theirs
    /// (item 3).
    ///
    /// # Errors
    /// When storage fails.
    fn noted_loan(
        &self,
        patron: PatronId,
        item: ItemId,
    ) -> Result<Option<NotedLoan>, CirculationDeskError>;

    /// Saves what the patron typed about their loan of `item`; whether a note stays.
    ///
    /// # Errors
    /// A [`LoanNoteRefusal`], or when storage fails.
    fn write_note(
        &self,
        patron: PatronId,
        item: ItemId,
        text: &str,
        at: Zoned,
    ) -> Result<bool, CirculationDeskError>;

    /// A page of the staff's list.
    ///
    /// # Errors
    /// When storage fails.
    fn staff_notes(&self, ask: NotesAsk) -> Result<NotesPage, CirculationDeskError>;

    /// Marks notes as seen or not seen; how many were marked.
    ///
    /// # Errors
    /// A [`LoanNoteRefusal`], or when storage fails.
    fn mark_notes(
        &self,
        actor: StaffId,
        notes: Vec<NoteRead>,
        seen: bool,
    ) -> Result<usize, CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_kept_without_blanks_around_it_and_an_empty_one_removes() {
        assert_eq!(
            checked_note("  Page 12 torn.\r\nAlso 14. \n"),
            Ok(Some("Page 12 torn.\nAlso 14.".to_owned()))
        );
        assert_eq!(checked_note(" \r\n\t"), Ok(None));
    }

    #[test]
    fn the_limit_counts_characters_and_not_bytes() {
        let most = "ã".repeat(MAX_NOTE);
        assert_eq!(checked_note(&most), Ok(Some(most.clone())));
        assert_eq!(
            checked_note(&(most + "ã")),
            Err(LoanNoteRefusal::TooLong {
                written: MAX_NOTE + 1
            })
        );
    }
}
