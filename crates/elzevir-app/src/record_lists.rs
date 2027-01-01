// SPDX-License-Identifier: GPL-3.0-or-later
//! Lists of Instances, as commands and a read port (docs/specs/opac/lists.md). This part
//! holds the library's lists, which staff fill and publish in the OPAC (items 8 to 14).
//!
//! The rules of one list are pure, in [`elzevir_domain::record_list`]; the writer checks
//! names against the other lists and counts entries in the command's transaction.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::{ListName, ListRefusal, ListSort};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::read_mark::ReadMark;
use crate::staff::StaffId;

/// Internal identifier of a list, the library's or a patron's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ListId(pub i64);

/// `catalog.change_library_list`: one change to the library's lists (item 13), at `at`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryListCommand {
    /// What changes.
    pub change: LibraryListChange,
    /// When, kept as the moment the list's contents last changed when they do.
    pub at: Timestamp,
}

/// What a library list command changes (item 13).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryListChange {
    /// A new list, not yet published (item 11), holding these Instances.
    Create {
        /// Its name.
        name: ListName,
        /// Its sort.
        sort: ListSort,
        /// Its first entries, in the order chosen.
        instances: Vec<InstanceId>,
    },
    /// The list gets another name.
    Rename {
        /// The list.
        list: ListId,
        /// The new name.
        name: ListName,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// The list gets another sort.
    SetSort {
        /// The list.
        list: ListId,
        /// The new sort.
        sort: ListSort,
        /// What the form had read, so that someone else's change is not undone.
        #[serde(default)]
        read: Option<ReadMark>,
    },
    /// The list is published in the OPAC, or withdrawn from it (item 11).
    Publish {
        /// The list.
        list: ListId,
        /// Whether readers see it.
        published: bool,
    },
    /// Instances added; those already there stay as they were (item 1).
    Add {
        /// The list.
        list: ListId,
        /// The Instances.
        instances: Vec<InstanceId>,
    },
    /// Instances taken out of the list; the records stay in the catalog.
    Remove {
        /// The list.
        list: ListId,
        /// The Instances.
        instances: Vec<InstanceId>,
    },
    /// The list and its entries are gone; the records stay in the catalog.
    Delete {
        /// The list.
        list: ListId,
    },
}

impl LibraryListCommand {
    /// Short, stable name for the audit log (item 13).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        "catalog.change_library_list"
    }
}

/// What a library list command did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryListOutput {
    /// The list is saved.
    Saved(ListId),
    /// The list is gone.
    Deleted(ListId),
}

/// Why a library list command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LibraryListRefusal {
    /// The change breaks a rule of items 2 and 4.
    #[error(transparent)]
    Invalid(#[from] ListRefusal),
    /// No library list has this number.
    #[error("there is no library list {}", .0.0)]
    Unknown(ListId),
    /// No Instance has this number.
    #[error("there is no Instance {}", .0.0)]
    UnknownInstance(InstanceId),
    /// Someone else changed it since the form was opened.
    #[error("someone else changed it since it was read")]
    Stale,
}

impl LibraryListRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Invalid(refusal) => refusal.message_key(),
            Self::Unknown(_) => "list-error-unknown",
            Self::UnknownInstance(_) => "list-error-unknown-instance",
            Self::Stale => "form-stale",
        }
    }
}

/// A storage failure, or a refusal, while reading or changing library lists.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LibraryListsError {
    /// The writer refused the change.
    #[error(transparent)]
    Refused(#[from] LibraryListRefusal),
    /// The writer's queue is full; try again.
    #[error("the writer is busy")]
    Busy,
    /// Storage failed.
    #[error("library lists unavailable: {0}")]
    Unavailable(String),
}

/// One line of the staff page of library lists (item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryListLine {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// Its sort.
    pub sort: ListSort,
    /// Whether the OPAC shows it.
    pub published: bool,
    /// How many entries it holds, those hidden from the OPAC included.
    pub entries: u32,
}

/// One entry of a list (item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListEntry {
    /// The Instance.
    pub instance: InstanceId,
    /// When it was added.
    pub added_at: Timestamp,
}

/// A library list with its entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryList {
    /// The list.
    pub id: ListId,
    /// Its name.
    pub name: String,
    /// Its sort.
    pub sort: ListSort,
    /// Whether the OPAC shows it.
    pub published: bool,
    /// When it was created.
    pub created_at: Timestamp,
    /// When its entries last changed.
    pub changed_at: Timestamp,
    /// Its entries, the one added last first, as stored; the pages sort them.
    pub entries: Vec<ListEntry>,
}

/// The mark of what the form of a library list shows: its name and its sort. What the list
/// holds has forms of its own, which add and take away.
#[must_use]
pub fn list_mark(name: &str, sort: ListSort) -> ReadMark {
    ReadMark::of(&(name, sort))
}

/// The library's lists, read and changed.
pub trait LibraryLists: Send + Sync {
    /// Every library list, by name without regard to case, then by number.
    ///
    /// # Errors
    /// [`LibraryListsError::Unavailable`] when storage fails.
    fn library_lists(&self) -> Result<Vec<LibraryListLine>, LibraryListsError>;

    /// One library list with its entries, or `None` when there is no such list.
    ///
    /// # Errors
    /// [`LibraryListsError::Unavailable`] when storage fails.
    fn library_list(&self, id: ListId) -> Result<Option<LibraryList>, LibraryListsError>;

    /// Applies `command` as `actor`, waiting for the writer.
    ///
    /// # Errors
    /// [`LibraryListsError::Refused`] with the reason, [`LibraryListsError::Busy`] or
    /// [`LibraryListsError::Unavailable`].
    fn change_library_list(
        &self,
        actor: StaffId,
        command: LibraryListCommand,
    ) -> Result<LibraryListOutput, LibraryListsError>;
}
