// SPDX-License-Identifier: GPL-3.0-or-later
//! In-process section changes. No deserialization from web or audit data.
use super::preview::Version;
use super::{Profile, System};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Saved profiles that would use a section. Only the names and digest leave the review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Impact {
    /// Sorted by profile name, including manual and automatic profiles.
    pub names: Vec<String>,
    sha256: String,
}

impl Impact {
    /// Fingerprint the exact matching definitions, independently of the UI language.
    ///
    /// # Errors
    /// Returns the serialization error if a profile cannot be encoded.
    pub fn review(
        section: &str,
        profiles: &BTreeMap<String, Profile>,
    ) -> Result<Self, serde_json::Error> {
        let matching: Vec<_> = profiles
            .iter()
            .filter(|(_, p)| p.uses_section(section))
            .collect();
        let bytes = serde_json::to_vec(&(section, &matching))?;
        Ok(Self {
            names: matching.into_iter().map(|(name, _)| name.clone()).collect(),
            sha256: format!("{:x}", Sha256::digest(bytes)),
        })
    }

    /// The fingerprint of the reviewed definitions, which a later request names to show
    /// that it saw the same profiles.
    #[must_use]
    pub fn sha256(&self) -> &str {
        &self.sha256
    }
}

/// One saved version of a managed section, without its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// Creation revision, zero for the startup file captured at takeover.
    pub version: i64,
    /// Digest of the canonical content.
    pub sha256: String,
    /// Declared source.
    pub source: String,
    /// Declared edition.
    pub edition: String,
    /// Declared notation system, if any.
    pub system: Option<System>,
}

/// A managed section's saved versions, newest first, and its latest selection event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    /// Latest revision, the precondition of the next change.
    pub revision: i64,
    /// Version that revision selected.
    pub selected: i64,
    /// Every saved version.
    pub saved: Vec<Saved>,
}

/// A fully checked section and the library's description of its origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Publication {
    /// Immutable candidate produced by the same parser as the preview.
    pub version: Version,
    /// Library-supplied source label.
    pub source: String,
    /// Edition or local revision label.
    pub edition: String,
    /// Declared notation system. Left out when absent, as in commands logged before CN-05.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub system: Option<System>,
}

/// A change to one section of the institution's author table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum Change {
    /// Create a version at the next revision.
    Publish {
        /// New content and provenance.
        new: Box<Publication>,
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
    /// Profile dependencies reviewed before submission.
    pub impact: Impact,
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
            for record in std::iter::once(new.as_ref()).chain(baseline) {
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
