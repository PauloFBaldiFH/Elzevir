// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic, transient field comparison for an explicitly selected capture candidate.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::capture::{CaptureFields, GapRequest, StatedText, capture_isbn};
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use thiserror::Error;

use crate::capture_lookup::CaptureLookup;
use crate::catalog::{CatalogReadError, CatalogReader};
use crate::drafts::SourceOutcome;

/// Where the selected edition values were observed.
#[derive(serde::Serialize, Debug, Eq, PartialEq)]
pub enum EditionOrigin {
    /// Institution's Instance at the time of review.
    Local(InstanceId, i64),
    /// Configured origin and zero-based position within its first page.
    Draft {
        /// Protocol and configured server name.
        origin: String,
        /// Position within this transient page.
        position: usize,
    },
}

/// Relationship between the evidence on each side for one property.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldStatus {
    /// Neither side provided a value. This property is a gap.
    Missing,
    /// Only the photographs supplied values.
    PhotographOnly,
    /// Only the selected edition supplied values.
    EditionOnly,
    /// Both sides supplied equivalent values.
    Agrees,
    /// The evidence differs or contains an unverifiable ISBN.
    NeedsReview,
}

/// Evidence and deterministic classifications. This is never a write command.
pub struct CaptureReview {
    selected_isbn: String,
    pub(crate) local_work: Option<(elzevir_domain::catalog::WorkId, i64)>,
    /// Values observed on the photographed publication.
    pub photograph: CaptureFields,
    /// Native evidence from the selected edition.
    pub edition: CaptureFields,
    /// Trusted catalog or configured source attribution.
    pub origin: EditionOrigin,
    /// Comparison of preferred Work titles.
    pub title: FieldStatus,
    /// Comparison of ordered Work contributions.
    pub contributions: FieldStatus,
    /// Comparison of Instance ISBN sets.
    pub isbns: FieldStatus,
    /// Comparison of each text that the publication states.
    pub stated: BTreeMap<StatedText, FieldStatus>,
    /// Comparison of the ordered Work languages.
    pub languages: FieldStatus,
}

/// A capture selection cannot be reviewed.
#[derive(Debug, Error)]
pub enum ReviewError {
    /// The selected lookup ISBN is absent from the supplied photographic reading.
    #[error("photographic reading does not contain the lookup ISBN")]
    DifferentReading,
    /// The selection is absent from the lookup or its current ISBN evidence no longer matches.
    #[error("selected edition unavailable for this ISBN")]
    Unavailable,
    /// The local edition could not be read.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
}

impl CaptureReview {
    /// Plans one optional suggestion for the ISBN chosen in the lookup. A
    /// complete review produces no provider request.
    #[must_use]
    pub fn gap_request(&self) -> Option<GapRequest> {
        GapRequest::from_evidence(&self.selected_isbn, &self.photograph, &self.edition)
    }
}

fn compare<T: PartialEq>(photo: Option<T>, edition: Option<T>) -> FieldStatus {
    match (photo, edition) {
        (None, None) => FieldStatus::Missing,
        (None, Some(_)) => FieldStatus::EditionOnly,
        (Some(_), None) => FieldStatus::PhotographOnly,
        (Some(a), Some(b)) if a == b => FieldStatus::Agrees,
        (Some(_), Some(_)) => FieldStatus::NeedsReview,
    }
}

fn headings(fields: &CaptureFields) -> Option<Vec<(elzevir_domain::catalog::AgentKind, &str)>> {
    (!fields.contributions.is_empty()).then(|| {
        fields
            .contributions
            .iter()
            .map(|(kind, v)| (*kind, v.trim()))
            .collect()
    })
}

/// The texts that an edition has.
pub(crate) fn stated_texts(
    texts: [(StatedText, Option<String>); 6],
) -> BTreeMap<StatedText, String> {
    texts
        .into_iter()
        .filter_map(|(text, value)| Some((text, value?)))
        .collect()
}

fn compare_stated(
    photograph: &CaptureFields,
    edition: &CaptureFields,
) -> BTreeMap<StatedText, FieldStatus> {
    let observed = |fields: &CaptureFields, text| -> Option<String> {
        fields.observed(text).map(|value| value.trim().to_owned())
    };
    let status = |text| compare(observed(photograph, text), observed(edition, text));
    StatedText::ALL
        .into_iter()
        .map(|text| (text, status(text)))
        .collect()
}

fn languages(fields: &CaptureFields) -> Option<&[String]> {
    (!fields.languages.is_empty()).then_some(fields.languages.as_slice())
}

fn isbn_set(fields: &CaptureFields) -> Option<BTreeSet<String>> {
    fields.isbns.iter().map(|v| capture_isbn(v)).collect()
}

impl CaptureLookup {
    /// Compares the selected result from the original source page. No I/O.
    ///
    /// # Errors
    /// Refuses unknown positions, incomplete source evidence and unrelated ISBNs.
    pub fn review_source(
        &self,
        photograph: CaptureFields,
        source: usize,
        position: usize,
    ) -> Result<CaptureReview, ReviewError> {
        let Some(SourceOutcome::Found { drafts, .. }) =
            self.sources.get(source).map(|s| &s.outcome)
        else {
            return Err(ReviewError::Unavailable);
        };
        let candidate = drafts.get(position).ok_or(ReviewError::Unavailable)?;
        let edition = candidate
            .description
            .as_ref()
            .ok_or(ReviewError::Unavailable)?;
        self.review(
            photograph,
            edition.clone(),
            EditionOrigin::Draft {
                origin: candidate.origin.clone(),
                position,
            },
        )
    }

    /// Re-reads a local candidate from the same authorized institution. Call in a blocking context.
    ///
    /// # Errors
    /// Refuses a vanished, unlisted or changed ISBN match. Propagates storage failure.
    pub fn review_local(
        &self,
        photograph: CaptureFields,
        id: InstanceId,
        reader: &dyn CatalogReader,
    ) -> Result<CaptureReview, ReviewError> {
        if !self.local.records.iter().any(|r| r.instance == id) {
            return Err(ReviewError::Unavailable);
        }
        let view = reader.instance(id)?.ok_or(ReviewError::Unavailable)?;
        let edition = CaptureFields {
            work_title: Some(view.work_title),
            contributions: (view.contributors.into_iter())
                .map(|contributor| (contributor.kind, contributor.name))
                .collect(),
            isbns: view
                .identifiers
                .into_iter()
                .filter(|(k, _)| *k == IdentifierKind::Isbn)
                .map(|(_, v)| v)
                .collect(),
            stated: stated_texts([
                (StatedText::Edition, view.edition),
                (StatedText::Place, view.place),
                (StatedText::Publisher, view.publisher),
                (StatedText::Date, view.date),
                (StatedText::Extent, view.extent),
                (StatedText::Series, view.series),
            ]),
            languages: view.languages,
        };
        let mut review =
            self.review(photograph, edition, EditionOrigin::Local(id, view.version))?;
        review.local_work = Some((view.work, view.work_version));
        Ok(review)
    }

    fn review(
        &self,
        photograph: CaptureFields,
        edition: CaptureFields,
        origin: EditionOrigin,
    ) -> Result<CaptureReview, ReviewError> {
        if !photograph.contains_isbn(&self.isbn) {
            return Err(ReviewError::DifferentReading);
        }
        if !edition.contains_isbn(&self.isbn) {
            return Err(ReviewError::Unavailable);
        }
        // Both have the lookup ISBN. A second invalid ISBN is still evidence to review.
        let isbns = match (isbn_set(&photograph), isbn_set(&edition)) {
            (Some(a), Some(b)) if a == b => FieldStatus::Agrees,
            _ => FieldStatus::NeedsReview,
        };
        Ok(CaptureReview {
            local_work: None,
            selected_isbn: self.isbn.clone(),
            title: compare(photograph.observed_title(), edition.observed_title()),
            contributions: compare(headings(&photograph), headings(&edition)),
            isbns,
            stated: compare_stated(&photograph, &edition),
            languages: compare(languages(&photograph), languages(&edition)),
            photograph,
            edition,
            origin,
        })
    }
}
