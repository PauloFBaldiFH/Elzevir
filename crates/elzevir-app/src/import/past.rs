// SPDX-License-Identifier: GPL-3.0-or-later
//! The imports already made, as their screens read them
//! (docs/specs/catalog/undoing-an-import.md, items 28 to 35).

use elzevir_domain::catalog::{BatchId, InstanceId};
use jiff::Timestamp;
use jiff::civil::Date;

use super::register::ImportSource;
use super::undoing::ImportObstacle;
use crate::catalog::CatalogReadError;
use crate::listing::FamilyHead;

/// Imports on one page of their list (item 28).
pub const IMPORT_PAGE: usize = 50;

/// Most records a page names among the ones that stay (items 31 and 32).
pub const LEFT_PAGE: usize = 100;

/// An import in the list of them (item 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportLine {
    /// Its number.
    pub batch: BatchId,
    /// Where the records came from.
    pub source: ImportSource,
    /// The login of who imported; empty for the server's own command.
    pub author: String,
    /// When it began.
    pub started: Timestamp,
    /// When it ended; `None` when it stopped midway or is still going on.
    pub finished: Option<Timestamp>,
    /// How many records it read.
    pub read: usize,
    /// How many entered or changed the catalog.
    pub changed: usize,
    /// When its undoing ended, and the login of who asked for it.
    pub undone: Option<(Timestamp, String)>,
    /// When what it kept went for good.
    pub emptied: Option<Timestamp>,
    /// How far it went, when it was confirmed to be written at once and has more to write.
    pub unfinished: Option<UnfinishedImport>,
}

/// The import that took a file before (docs/specs/catalog/import.md, item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SameFile {
    /// Its number.
    pub batch: BatchId,
    /// When it began.
    pub started: Timestamp,
    /// How many records entered or changed the catalog.
    pub changed: usize,
}

/// An import confirmed to be written at once that has more to write: it stopped, or goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnfinishedImport {
    /// The staged set it is of.
    pub staged: String,
    /// The number of who confirmed it: only this person goes on with it.
    pub actor: i64,
    /// How many titles were written.
    pub done: u64,
    /// How many there are.
    pub of: u64,
}

/// A record the undoing leaves as it is, or gave back in part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedLeft {
    /// Its number.
    pub instance: InstanceId,
    /// Its title now; `None` when it is no longer in the catalog.
    pub title: Option<String>,
    /// Its place in the catalog, when it is there.
    pub family: Option<FamilyHead>,
    /// Why.
    pub obstacle: ImportObstacle,
}

/// Records with their reasons: how many for each, and one page of them by name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LeftRecords {
    /// How many for each reason, the most frequent first.
    pub counts: Vec<(ImportObstacle, usize)>,
    /// The ones of the page, by number.
    pub shown: Vec<ImportedLeft>,
}

impl LeftRecords {
    /// How many there are in all.
    #[must_use]
    pub fn total(&self) -> usize {
        self.counts.iter().map(|(_, count)| count).sum()
    }
}

/// What an import did, and what became of its undoing (item 30).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportView {
    /// What the list says of it.
    pub line: ImportLine,
    /// How many records it created.
    pub created: usize,
    /// How many it found and changed.
    pub written_over: usize,
    /// How many wait to be undone.
    pub waiting: usize,
    /// How many went back.
    pub back: usize,
    /// The ones left as they were, and the ones that went back without something they named.
    pub left: LeftRecords,
}

impl ImportView {
    /// Whether there is anything left to undo.
    #[must_use]
    pub const fn undoable(&self) -> bool {
        self.line.undone.is_none() && self.line.emptied.is_none()
    }

    /// Whether an undoing began and did not end.
    #[must_use]
    pub fn midway(&self) -> bool {
        self.undoable() && self.back + self.left.total() > 0
    }
}

/// What undoing an import would do now (item 31).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WouldUndo {
    /// How many records it created would go to the bin.
    pub gone: usize,
    /// How many it changed would be as they were.
    pub restored: usize,
    /// The ones that would stay.
    pub left: LeftRecords,
}

/// Reads the imports already made.
pub trait PastImportReader: Send + Sync {
    /// The imports of page `page`, from 1, the newest first, and how many there are.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn past_imports(&self, page: usize) -> Result<(Vec<ImportLine>, usize), CatalogReadError>;

    /// One import, with page `page` of what its undoing left; `None` when no import has this
    /// number.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn past_import(
        &self,
        batch: BatchId,
        page: usize,
    ) -> Result<Option<ImportView>, CatalogReadError>;

    /// What undoing `batch` would do now, with nothing written, by the rules of the writer.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn would_undo_import(&self, batch: BatchId) -> Result<WouldUndo, CatalogReadError>;

    /// The imports that began up to the day `until`, in UTC, and may still be undone or keep
    /// something, the oldest first (item 38).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn kept_imports(&self, until: Date) -> Result<Vec<BatchId>, CatalogReadError>;
}
