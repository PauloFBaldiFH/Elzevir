// SPDX-License-Identifier: GPL-3.0-or-later
//! In-process section changes. No deserialization from web or audit data.
use super::preview::Version;
use serde::Serialize;

/// A fully checked section and the library's description of its origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Publication {
    /// Immutable candidate produced by the same parser as the preview.
    pub version: Version,
    /// Library-supplied source label.
    pub source: String,
    /// Edition or local revision label.
    pub edition: String,
}

/// A change to one section of the institution's author table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Change {
    /// Create a version at the next revision.
    Publish {
        /// New content and provenance.
        new: Publication,
        /// Reviewed file content before first takeover, if present.
        baseline: Option<Publication>,
    },
    /// Select an existing immutable version within the same section.
    Rollback {
        /// Creation revision, including zero for a captured baseline.
        version: i64,
    },
}

/// The reviewed change and concurrency precondition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Command {
    /// Empty for the default section.
    pub section: String,
    /// Zero until the first committed change.
    pub expected: i64,
    /// Requested operation.
    pub change: Change,
}

/// Business refusals leave both the section and history unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// The reviewed revision is out of date.
    #[error("refresh the author table comparison")]
    Stale,
    /// Reserved section ID, invalid metadata or misplaced baseline.
    #[error("check the section, baseline and provenance")]
    Invalid,
    /// Rollback requires a different version in this section.
    #[error("choose another existing version of this section")]
    Target,
    /// The saved content failed verification.
    #[error("the saved author table version failed verification")]
    Corrupt,
}

impl Command {
    pub(crate) const fn kind(&self) -> &'static str {
        match &self.change {
            Change::Publish { .. } => "author_table.publish",
            Change::Rollback { .. } => "author_table.rollback",
        }
    }

    /// Validate metadata and placement of the baseline before writing.
    ///
    /// # Errors
    /// Rejects malformed identifiers and missing or oversized provenance.
    pub fn check(&self) -> Result<(), Refusal> {
        if self.expected < 0 || !elzevir_domain::call_number::valid_section(&self.section) {
            return Err(Refusal::Invalid);
        }
        if let Change::Publish { new, baseline } = &self.change {
            if self.expected != 0 && baseline.is_some() {
                return Err(Refusal::Invalid);
            }
            for record in std::iter::once(new).chain(baseline) {
                for label in [&record.source, &record.edition] {
                    if label.trim().is_empty()
                        || label.len() > 256
                        || label.chars().any(char::is_control)
                    {
                        return Err(Refusal::Invalid);
                    }
                }
            }
        }
        Ok(())
    }
}
