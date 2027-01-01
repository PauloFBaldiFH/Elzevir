// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of an import of records, by which it is undone
//! (docs/specs/catalog/undoing-an-import.md; evolution roadmap item W3-06; ADR 0026, decisions
//! 9 to 11).

use elzevir_domain::catalog::BatchId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::undoing::ImportSlice;
use crate::staff::Permission;

/// Longest file name kept with an import, in characters.
pub const MAX_NAME: usize = 200;

/// The most blocks whose images one transaction takes away (item 37).
pub const EMPTIED_AT_ONCE: usize = 200;

/// The way an import came in (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportWay {
    /// A file given to `elzevir import`.
    File,
    /// A file prepared and confirmed, on the Import page or by command.
    Prepared,
    /// A recipe, over one file of a set.
    Recipe,
    /// The records of a mixed import.
    Mixed,
}

impl ImportWay {
    /// Every way, in the order of the specification.
    pub const ALL: [Self; 4] = [Self::File, Self::Prepared, Self::Recipe, Self::Mixed];

    /// The code the register keeps.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Prepared => "prepared",
            Self::Recipe => "recipe",
            Self::Mixed => "mixed",
        }
    }

    /// The way a code stands for.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|way| way.code() == code)
    }
}

/// Where the records of an import came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportSource {
    /// The way in.
    pub way: ImportWay,
    /// The name of the file, without its folder, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The installation the records came from, when it was said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// SHA-256 of what was imported, which tells the same file when it comes again; `None`
    /// where the import itself knows the records it brought, and in the imports made before.
    /// The register keeps it; the audit log, which is for what was done, does not repeat it.
    #[serde(skip)]
    pub sha256: Option<String>,
}

impl ImportSource {
    /// A file called `name`, cut at [`MAX_NAME`] characters.
    #[must_use]
    pub fn new(way: ImportWay, name: Option<&str>, origin: Option<&str>) -> Self {
        Self {
            way,
            name: name
                .map(|name| name.trim().chars().take(MAX_NAME).collect::<String>())
                .filter(|name| !name.is_empty()),
            origin: origin.map(str::to_owned),
            sha256: None,
        }
    }

    /// The same, of a file whose content has this SHA-256.
    #[must_use]
    pub fn with_digest(self, sha256: String) -> Self {
        Self {
            sha256: Some(sha256),
            ..self
        }
    }
}

/// Opens and ends the batch of an import whose records are written one by one. The pages of a
/// recipe or of a mixed import open and end theirs by themselves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportCommand {
    /// Gives the import its number.
    Open {
        /// Where the records come from.
        source: ImportSource,
        /// The prepared batch they were confirmed in, which answers by this number later. The
        /// register keeps it; the audit log, which is for what was done, does not repeat it.
        #[serde(skip)]
        staged: Option<String>,
        /// When.
        at: Timestamp,
    },
    /// Says that the import ended.
    Close {
        /// The number.
        batch: BatchId,
        /// How many records the file had.
        read: u64,
        /// When.
        at: Timestamp,
    },
    /// Undoes the next records of the import, and what came with them once none is left
    /// (item 24).
    Undo {
        /// The number.
        batch: BatchId,
        /// When.
        at: Timestamp,
    },
    /// Takes away what the import keeps for its undoing, of at most [`EMPTIED_AT_ONCE`] blocks
    /// (item 37).
    Empty {
        /// The number.
        batch: BatchId,
        /// When.
        at: Timestamp,
    },
}

impl ImportCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Open { .. } => "catalog.open_import",
            Self::Close { .. } => "catalog.close_import",
            Self::Undo { .. } => "catalog.undo_import",
            Self::Empty { .. } => "catalog.purge_import",
        }
    }

    /// The permission it needs: undoing deletes the records the import created (item 26), and
    /// taking away what undoes it is deleting for good (item 38).
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Undo { .. } => Permission::DeleteRecords,
            Self::Empty { .. } => Permission::PurgeBin,
            Self::Open { .. } | Self::Close { .. } => Permission::Cataloguing,
        }
    }
}

/// What a command of an import answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportStep {
    /// The import has this number.
    Opened(BatchId),
    /// It ended, keeping what it did under this number; none when it entered nothing (item 4).
    Closed(Option<BatchId>),
    /// A slice of its undoing.
    Undone(ImportSlice),
    /// What it kept went, whole or in part.
    Emptied {
        /// Whether nothing is left.
        finished: bool,
    },
}

/// Why an import was not undone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ImportUndoRefusal {
    /// No import has this number.
    #[error("there is no import {}", .0.0)]
    Unknown(BatchId),
    /// It was undone already.
    #[error("import {} was undone already", .0.0)]
    Undone(BatchId),
    /// What undoes it was thrown away with the bin.
    #[error("nothing is kept of import {}", .0.0)]
    NothingKept(BatchId),
}

#[cfg(test)]
mod tests {
    use super::{ImportSource, ImportWay, MAX_NAME};

    #[test]
    fn a_way_is_read_back_by_its_code() {
        for way in ImportWay::ALL {
            assert_eq!(ImportWay::from_code(way.code()), Some(way));
        }
        assert_eq!(ImportWay::from_code("koha"), None);
    }

    #[test]
    fn a_name_is_kept_short_and_an_empty_one_is_none() {
        let named = |name: &str| ImportSource::new(ImportWay::File, Some(name), None).name;
        assert_eq!(named(" acervo.mrc ").as_deref(), Some("acervo.mrc"));
        assert_eq!(named("  "), None);
        let long = named(&"é".repeat(MAX_NAME + 1)).unwrap();
        assert_eq!(long.chars().count(), MAX_NAME);
    }
}
