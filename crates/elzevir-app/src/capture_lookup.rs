// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only comparison of one photographic ISBN with institutional and external records.

use elzevir_domain::capture::{CaptureFields, StatedText, capture_isbn};
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use thiserror::Error;

use crate::capture_review::{CaptureReview, ReviewError, stated_texts};
use crate::catalog::{CatalogReadError, CatalogReader};
use crate::drafts::{
    DRAFTS_PER_PAGE, Draft, DraftQuery, DraftSource, DraftSummary, SourceOutcome, SourceResult,
};

/// One page of local candidates; the external port uses the same page size.
pub const LOCAL_LIMIT: u32 = DRAFTS_PER_PAGE;

/// One staff-visible Instance already bearing this ISBN match key.
#[derive(Debug, PartialEq, Eq)]
pub struct LocalCandidate {
    /// Link to the local edition.
    pub instance: InstanceId,
    /// Instance title at lookup time.
    pub title: String,
}

/// The first local matches, ordered by Instance ID.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LocalCandidates {
    /// At most [`LOCAL_LIMIT`] candidates.
    pub records: Vec<LocalCandidate>,
    /// At least one more Instance shared this key.
    pub has_more: bool,
}

/// Institution-scoped, read-only ISBN matching for capture review.
pub trait CaptureCatalog {
    /// Looks up the canonical key without selecting a preferred edition.
    ///
    /// # Errors
    /// Returns a read failure if the institution's catalog is unavailable.
    fn isbn_candidates(&self, isbn: &str) -> Result<LocalCandidates, CatalogReadError>;
}

/// Relationship between a source's own recorded identifiers and the selected ISBN.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum IsbnEvidence {
    /// At least one valid identifier is equivalent to the selected ISBN.
    Exact,
    /// All supplied identifiers are valid and different.
    Different,
    /// Missing or invalid identifiers prevent a comparison and none matched.
    Unverified,
}

/// The source's bibliographic description and its identifier evidence.
#[derive(Debug, PartialEq, Eq)]
pub struct SourceCandidate {
    /// Configured origin assigned by the source adapter (protocol and server name).
    pub origin: String,
    /// Fields as supplied by the existing source adapter.
    pub summary: DraftSummary,
    /// Native fields of an exact match, when its source record could be mapped.
    pub description: Option<CaptureFields>,
    /// Computed locally from the summary.
    pub evidence: IsbnEvidence,
}

/// A transient comparison for staff review.
pub struct CaptureLookup {
    /// Canonical ISBN-13 actually queried.
    pub isbn: String,
    /// Local candidates, including records hidden from public discovery.
    pub local: LocalCandidates,
    /// Per-source first pages or failures in configured order.
    pub sources: Vec<SourceResult<SourceCandidate>>,
}

/// First-page candidates paired with the transcription that supplied the selected ISBN.
pub struct PhotographicLookup {
    photograph: CaptureFields,
    lookup: CaptureLookup,
}

impl PhotographicLookup {
    /// The results to display while the cataloger chooses an edition.
    #[must_use]
    pub fn candidates(&self) -> &CaptureLookup {
        &self.lookup
    }

    /// Compare a configured source result with the original transcription.
    ///
    /// # Errors
    /// Refuses unavailable positions or unrelated editions.
    pub fn review_source(
        &self,
        source: usize,
        position: usize,
    ) -> Result<CaptureReview, ReviewError> {
        self.lookup
            .review_source(self.photograph.clone(), source, position)
    }

    /// Compare a current local edition with the original transcription.
    ///
    /// # Errors
    /// Refuses an unlisted or changed match and propagates catalog read failures.
    pub fn review_local(
        &self,
        id: InstanceId,
        reader: &dyn CatalogReader,
    ) -> Result<CaptureReview, ReviewError> {
        self.lookup
            .review_local(self.photograph.clone(), id, reader)
    }
}

/// Search by position in the server-held photographic reading after staff authorization.
/// Call in a blocking context with institution-scoped ports.
///
/// # Errors
/// An absent position or invalid selected ISBN fails before any catalog or source read.
pub fn lookup_photograph(
    photograph: CaptureFields,
    position: usize,
    catalog: &dyn CaptureCatalog,
    sources: Option<&dyn DraftSource>,
) -> Result<PhotographicLookup, LookupError> {
    let selected = photograph
        .isbns
        .get(position)
        .ok_or(LookupError::InvalidIsbn)?;
    let lookup = lookup_isbn(selected, catalog, sources)?;
    Ok(PhotographicLookup { photograph, lookup })
}

/// Failures before an external lookup. Remote failures remain per-source outcomes.
#[derive(Debug, Error)]
pub enum LookupError {
    /// No valid bibliographic ISBN could be read.
    #[error("invalid capture ISBN")]
    InvalidIsbn,
    /// The local catalog could not be checked.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
}

fn isbn_evidence(values: &[String], isbn: &str) -> IsbnEvidence {
    let mut all_valid = !values.is_empty();
    for value in values {
        match capture_isbn(value) {
            Some(key) if key == isbn => return IsbnEvidence::Exact,
            Some(_) => (),
            None => all_valid = false,
        }
    }
    if all_valid {
        IsbnEvidence::Different
    } else {
        IsbnEvidence::Unverified
    }
}

fn source_candidate(draft: Draft, isbn: &str) -> SourceCandidate {
    let evidence = isbn_evidence(&draft.summary.isbns, isbn);
    let description = if evidence == IsbnEvidence::Exact {
        crate::drafts::draft_description(&draft.record)
            .ok()
            .map(|native| CaptureFields {
                // The preferred title: a uniform title names the Hub since the Work
                // keeps the title proper (marc21-mapping.md, §1.5).
                work_title: Some(match native.hub {
                    Some(crate::catalog::HubLink::Titled(uniform)) => uniform,
                    _ => native.work_title,
                }),
                contributions: native
                    .contributions
                    .into_iter()
                    .map(|c| (c.kind, c.heading))
                    .collect(),
                isbns: native
                    .instance
                    .identifiers
                    .into_iter()
                    .filter(|id| id.kind == IdentifierKind::Isbn)
                    .map(|id| id.value)
                    .collect(),
                stated: stated_texts([
                    (StatedText::Edition, native.instance.edition),
                    (StatedText::Place, native.instance.place),
                    (StatedText::Publisher, native.instance.publisher),
                    (StatedText::Date, native.instance.date),
                    (StatedText::Extent, native.instance.extent),
                    (StatedText::Series, native.instance.series),
                ]),
                languages: native.languages,
            })
    } else {
        None
    };
    SourceCandidate {
        description,
        evidence,
        origin: draft.origin,
        summary: draft.summary,
    }
}

fn compare_source(result: SourceResult, isbn: &str) -> SourceResult<SourceCandidate> {
    let outcome = match result.outcome {
        SourceOutcome::Found {
            total,
            skipped,
            missing,
            kept,
            drafts,
        } => SourceOutcome::Found {
            total,
            skipped,
            missing,
            kept,
            drafts: drafts
                .into_iter()
                .map(|draft| source_candidate(draft, isbn))
                .collect(),
        },
        SourceOutcome::NoResponse(why) => SourceOutcome::NoResponse(why),
        SourceOutcome::Refused(diagnostic) => SourceOutcome::Refused(diagnostic),
    };
    SourceResult {
        source: result.source,
        outcome,
    }
}

/// Looks up a single selected ISBN on behalf of authorized staff. Call from a
/// blocking context with both ports scoped to the same institution. Only the
/// canonical identifier goes to the configured sources, once, on page one.
///
/// # Errors
/// Invalid input fails before either port is touched. A local read failure
/// prevents any external query.
pub fn lookup_isbn(
    selected: &str,
    catalog: &dyn CaptureCatalog,
    sources: Option<&dyn DraftSource>,
) -> Result<CaptureLookup, LookupError> {
    let isbn = capture_isbn(selected).ok_or(LookupError::InvalidIsbn)?;
    let local = catalog.isbn_candidates(&isbn)?;
    let sources = sources.map_or_else(Vec::new, |port| {
        let query = DraftQuery {
            isbn: Some(isbn.clone()),
            ..Default::default()
        };
        port.search(&query, 1)
            .into_iter()
            .map(|result| compare_source(result, &isbn))
            .collect()
    });
    Ok(CaptureLookup {
        isbn,
        local,
        sources,
    })
}
