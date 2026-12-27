// SPDX-License-Identifier: GPL-3.0-or-later
//! Batches of requests followed together
//! (docs/specs/circulation/interlibrary-loan.md, section 13).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::RequestKind;
use elzevir_domain::interlibrary_terms::Accepted;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::requests::{Asker, Next, RequestRefusal, WorkAsked};
use crate::staff::StaffId;

/// Batches on one page of the list.
pub const BATCHES_PAGE_SIZE: usize = 50;

/// The most characters of the name of a batch.
///
/// Koha: `illbatches.name`.
pub const MAX_BATCH_NAME_CHARS: usize = 100;

/// The most characters of the note of a batch.
pub const MAX_BATCH_NOTE_CHARS: usize = 1_000;

/// The most works asked for at once (item 105).
pub const MAX_WORKS: usize = 100;

/// A batch of requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BatchId(pub i64);

/// What a batch says (item 101).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchDetails {
    /// Its name.
    pub name: String,
    /// The branch that follows it.
    pub branch: BranchId,
    /// A note for the staff.
    pub note: String,
}

impl BatchDetails {
    /// The details as stored: trimmed, with no control character but the line breaks of the
    /// note.
    ///
    /// # Errors
    ///
    /// Why they are not taken (item 102).
    pub fn checked(&self) -> Result<Self, BatchRefusal> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(BatchRefusal::NoName);
        }
        if name.chars().count() > MAX_BATCH_NAME_CHARS || name.chars().any(char::is_control) {
            return Err(BatchRefusal::BadName);
        }
        let note = self.note.trim().replace("\r\n", "\n");
        let odd = |c: char| c.is_control() && c != '\n';
        if note.chars().count() > MAX_BATCH_NOTE_CHARS || note.chars().any(odd) {
            return Err(BatchRefusal::BadNote);
        }
        Ok(Self {
            name: name.to_owned(),
            branch: self.branch,
            note,
        })
    }
}

/// What is asked for at once, all of it by one patron or partner (item 105).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filling {
    /// Who asks.
    pub asker: Asker,
    /// What for.
    pub kind: RequestKind,
    /// Each work, in the order of the lines.
    pub works: Vec<WorkAsked>,
    /// Until which day they are of use.
    pub needed_by: Option<Date>,
    /// The day.
    pub on: Date,
    /// Whether whoever writes them goes past the limit of the patron or branch.
    #[serde(default)]
    pub past_limit: bool,
    /// The terms the patron accepted, once for all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms: Option<Accepted>,
}

/// A change of the batches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatchCommand {
    /// A new batch, with no request.
    Add(BatchDetails),
    /// Changes what it says.
    Change {
        /// Which batch.
        batch: BatchId,
        /// The version the person read.
        row_version: i64,
        /// What it says from now on.
        details: BatchDetails,
    },
    /// Deletes it; its requests stay (item 108).
    Delete {
        /// Which batch.
        batch: BatchId,
        /// The version the person read.
        row_version: i64,
    },
    /// Makes a request of each work, all of them or none.
    Fill {
        /// In which batch.
        batch: BatchId,
        /// What is asked for.
        filling: Filling,
    },
}

impl BatchCommand {
    /// The kind recorded in `audit_log`.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Add(_) => "interlibrary.add_batch",
            Self::Change { .. } => "interlibrary.change_batch",
            Self::Delete { .. } => "interlibrary.delete_batch",
            Self::Fill { .. } => "interlibrary.fill_batch",
        }
    }
}

/// Why a batch was not written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BatchRefusal {
    /// No batch has this number, or it is of a branch where the account does not work.
    #[error("no such batch")]
    Unknown,
    /// Somebody changed it since it was read.
    #[error("it was changed meanwhile")]
    Stale,
    /// It has no name.
    #[error("the batch has no name")]
    NoName,
    /// The name is too long, or has a character that is not text.
    #[error("the name is too long or has a control character")]
    BadName,
    /// The same of the note.
    #[error("the note is too long or has a control character")]
    BadNote,
    /// Another batch has the name.
    #[error("the batch {0:?} has this name")]
    Repeated(String),
    /// No branch has this number.
    #[error("no such branch")]
    UnknownBranch,
    /// The account does not work at the branch (item 27).
    #[error("the account does not work at the branch")]
    OtherBranch,
    /// No work was described.
    #[error("no work was described")]
    NoWork,
    /// More works than are taken at once.
    #[error("{0} works at once")]
    TooMany(usize),
    /// One of the works is not taken.
    #[error("line {line}: {why}")]
    Line {
        /// Which one, from one.
        line: usize,
        /// Why.
        why: Box<RequestRefusal>,
    },
    /// None of them is, for a reason that is of no line.
    #[error(transparent)]
    Asked(Box<RequestRefusal>),
}

impl BatchRefusal {
    /// Why the work of `line` was not taken: only what it says, or the limit it goes past, is
    /// of the line.
    #[must_use]
    pub fn of_line(line: usize, why: RequestRefusal) -> Self {
        let why = Box::new(why);
        match *why {
            RequestRefusal::Missing(_)
            | RequestRefusal::BadText(_)
            | RequestRefusal::OverLimit(_) => Self::Line { line, why },
            _ => Self::Asked(why),
        }
    }
}

/// Why a batch could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BatchError {
    /// It was refused.
    #[error(transparent)]
    Refused(#[from] BatchRefusal),
    /// The account may not.
    #[error("the account may not do this")]
    Denied,
    /// It is of a branch where the account does not work (item 107).
    #[error("the batch is of a branch where the account does not work")]
    Elsewhere,
    /// The writer has too much to do.
    #[error("the store is busy")]
    Busy,
    /// Storage failed.
    #[error("the store failed: {0}")]
    Unavailable(String),
}

/// A batch in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchRow {
    /// Which batch.
    pub id: BatchId,
    /// Its name.
    pub name: String,
    /// The name of its branch.
    pub branch: String,
    /// How many of its requests wait for something.
    pub open: u64,
    /// How many ended.
    pub ended: u64,
}

/// A page of the list, the last one made first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BatchPage {
    /// How many there are with the words asked for.
    pub total: usize,
    /// Those of the page.
    pub rows: Vec<BatchRow>,
}

/// A batch with everything its page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    /// Which batch.
    pub id: BatchId,
    /// What it says.
    pub details: BatchDetails,
    /// The name of its branch.
    pub branch: String,
    /// How many of its requests wait for each thing, in the order of [`Next::ALL`].
    pub counts: [u64; Next::ALL.len()],
    /// Its version.
    pub row_version: i64,
}

/// The batches of requests.
pub trait Batches: Send + Sync {
    /// A page of the batches of the branches where `actor` works, with every word of `asked`
    /// in the name.
    ///
    /// # Errors
    ///
    /// [`BatchError::Unavailable`] when storage fails.
    fn batches(&self, actor: StaffId, asked: &str, offset: usize) -> Result<BatchPage, BatchError>;

    /// The batch; `None` when it is not there.
    ///
    /// # Errors
    ///
    /// [`BatchError::Elsewhere`] when it is of a branch where `actor` does not work, and
    /// [`BatchError::Unavailable`] when storage fails.
    fn batch(&self, actor: StaffId, batch: BatchId) -> Result<Option<Batch>, BatchError>;

    /// Applies `command` for the staff account `actor`. Blocking.
    ///
    /// # Errors
    ///
    /// Why it was refused, or that it could not be written.
    fn change_batch(&self, actor: StaffId, command: BatchCommand) -> Result<BatchId, BatchError>;
}

#[cfg(test)]
mod tests {
    use super::super::requests::RequestField;
    use super::*;

    fn named(name: &str, note: &str) -> Result<BatchDetails, BatchRefusal> {
        BatchDetails {
            name: name.to_owned(),
            branch: BranchId(1),
            note: note.to_owned(),
        }
        .checked()
    }

    #[test]
    fn a_batch_has_a_name_of_a_line() {
        let kept = named(" Lote fictício ", " a\r\nb ").unwrap();
        assert_eq!((&*kept.name, &*kept.note), ("Lote fictício", "a\nb"));
        assert_eq!(named(" ", ""), Err(BatchRefusal::NoName));
        assert_eq!(named("a\nb", ""), Err(BatchRefusal::BadName));
        assert!(named(&"é".repeat(MAX_BATCH_NAME_CHARS), "").is_ok());
        let long = "é".repeat(MAX_BATCH_NAME_CHARS + 1);
        assert_eq!(named(&long, ""), Err(BatchRefusal::BadName));
        let long = "x".repeat(MAX_BATCH_NOTE_CHARS + 1);
        assert_eq!(named("a", &long), Err(BatchRefusal::BadNote));
    }

    #[test]
    fn only_what_is_of_a_line_names_it() {
        let missing = RequestRefusal::Missing(RequestField::Title);
        assert!(matches!(
            BatchRefusal::of_line(3, missing),
            BatchRefusal::Line { line: 3, .. }
        ));
        assert_eq!(
            BatchRefusal::of_line(1, RequestRefusal::UnknownPatron),
            BatchRefusal::Asked(Box::new(RequestRefusal::UnknownPatron))
        );
    }
}
