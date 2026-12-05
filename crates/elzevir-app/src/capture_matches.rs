// SPDX-License-Identifier: GPL-3.0-or-later
//! Local duplicate review for the final ISBNs of a native capture preview.

use std::collections::BTreeSet;

use elzevir_domain::capture::capture_isbn;
use elzevir_domain::catalog::{InstanceId, WorkId};

use crate::capture_selection::Preview;
use crate::catalog::CatalogReadError;

/// Canonical, distinct keys in comparison order, including keys with no local hits.
#[derive(serde::Serialize, Clone, Debug, Eq, PartialEq)]
pub struct FinalIsbns(Vec<String>);

impl FinalIsbns {
    /// Collect the final identifiers, including operator replacements, after normal validation.
    ///
    /// # Errors
    /// Refuses values that cannot be matched using capture's ISBN rules.
    pub fn from_preview(preview: &Preview<'_>) -> Result<Self, InvalidIsbn> {
        Self::from_values(
            preview
                .record
                .instance
                .identifiers
                .iter()
                .map(|id| id.value.as_str()),
        )
    }

    /// Build the keys for an explicit set of reviewed ISBN values.
    ///
    /// # Errors
    /// A malformed ISBN invalidates the whole selection.
    pub fn from_values<'a>(values: impl IntoIterator<Item = &'a str>) -> Result<Self, InvalidIsbn> {
        let keys = values
            .into_iter()
            .map(|v| capture_isbn(v).ok_or(InvalidIsbn))
            .collect::<Result<BTreeSet<_>, _>>()?;
        Ok(Self(keys.into_iter().collect()))
    }

    /// Keys in canonical ISBN-13 form.
    #[must_use]
    pub fn keys(&self) -> &[String] {
        &self.0
    }
}

/// A selected ISBN cannot be used for duplicate review.
#[derive(Debug, thiserror::Error)]
#[error("invalid ISBN in capture preview")]
pub struct InvalidIsbn;

/// Local candidate as observed in the same database snapshot as the other matches.
#[derive(serde::Serialize, Clone, Debug, Eq, PartialEq)]
pub struct ReviewedMatch {
    /// Instance to inspect.
    pub instance: InstanceId,
    /// Instance revision.
    pub instance_revision: i64,
    /// Parent Work supplying shared descriptive fields.
    pub work: WorkId,
    /// Work revision.
    pub work_revision: i64,
    /// Instance title for staff review.
    pub title: String,
}

/// Result of a single local read for all final ISBNs.
#[derive(serde::Serialize, Clone, Debug, Eq, PartialEq)]
pub struct MatchSnapshot {
    /// Final keys, even when the candidate list is empty.
    pub isbns: FinalIsbns,
    /// Distinct Instances in ID order.
    pub candidates: Vec<ReviewedMatch>,
    /// More results exist than can be shown for approval.
    pub truncated: bool,
}

impl MatchSnapshot {
    /// Whether both observations are complete and the reviewed keys and matches still agree.
    #[must_use]
    pub fn still_current(&self, current: &Self) -> bool {
        !self.truncated && self == current
    }
}

/// Institution-scoped local read for the confirmation preview.
pub trait CaptureMatches {
    /// Read all selected keys in one consistent snapshot.
    ///
    /// # Errors
    /// Propagates local storage failures.
    fn capture_matches(&self, isbns: &FinalIsbns) -> Result<MatchSnapshot, CatalogReadError>;
}
