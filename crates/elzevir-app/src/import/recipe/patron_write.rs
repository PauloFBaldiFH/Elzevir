// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing a recipe's patron member in reviewed pages (ADR 0020; spec
//! `import-recipe.md`, "Writing patrons", points 6 to 9).
//!
//! The store reads, for each row of a page, the patron its origin, agency
//! and external id are bound to and the checks of the registration writer;
//! the types here carry the page to the writer and the counts back to the
//! operator, never a patron's data.
use super::patron_rows::{PatronReason, ProjectedPatron};
use super::rehearse::FirstRefused;
use crate::import::joint_catalog::{Checkpoint, Page as Window};
use serde::Serialize;

/// Most rows of the patron member in one page.
pub const PAGE_ROWS: usize = 1024;

/// What the batch id is followed by in the cursor of the patron pages, so a
/// mixed set keeps its catalog cursor apart (point 8).
pub const CURSOR_SUFFIX: &str = "#patrons";

/// What a page does with one row (point 7).
#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "outcome", content = "reason")]
pub enum PatronOutcome {
    /// No patron has this origin, agency and external id: the row is written.
    New,
    /// The patron imported from this row reads the same: nothing is written.
    Matched,
    /// The row reads differently from when its patron was imported: counted,
    /// and nothing is overwritten.
    Differs,
    /// The row would break a check of the writer and is not written.
    Refused(PatronReason),
}

/// How many rows of a page come to each outcome.
#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PatronPageCounts {
    /// Rows with every cell missing.
    pub blank: u64,
    /// Rows written as new patrons.
    pub new: u64,
    /// Rows whose patron reads the same.
    pub matched: u64,
    /// Rows whose patron reads differently.
    pub differs: u64,
    /// Rows refused.
    pub refused: u64,
}

/// The preview of one page: counts and the refused rows, with no patron
/// data.
#[derive(Serialize, Clone, PartialEq, Eq)]
pub struct PatronPageReview {
    /// The rows of the member this page covers.
    pub page: Window,
    /// Rows by outcome.
    pub counts: PatronPageCounts,
    /// Each refused row's number and reason, in row order.
    pub refused: Vec<FirstRefused>,
}

impl std::fmt::Debug for PatronPageReview {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PatronPageReview")
            .field("committed", &self.page.committed)
            .field("end", &self.page.end)
            .field("counts", &self.counts)
            .field("refused", &self.refused)
            .finish()
    }
}

impl PatronPageReview {
    /// An empty review of `page` with `blank` blank rows.
    #[must_use]
    pub fn new(page: Window, blank: u64) -> Self {
        Self {
            page,
            counts: PatronPageCounts {
                blank,
                ..PatronPageCounts::default()
            },
            refused: Vec::new(),
        }
    }

    /// Counts one row's outcome.
    pub fn add(&mut self, row: u64, outcome: PatronOutcome) {
        let count = match outcome {
            PatronOutcome::New => &mut self.counts.new,
            PatronOutcome::Matched => &mut self.counts.matched,
            PatronOutcome::Differs => &mut self.counts.differs,
            PatronOutcome::Refused(reason) => {
                self.refused.push(FirstRefused { row, reason });
                &mut self.counts.refused
            }
        };
        *count = count.saturating_add(1);
    }
}

/// One reviewed page of patrons, as the writer receives it.
#[derive(Clone, PartialEq, Eq)]
pub struct PatronPage {
    /// The source set's origin, as in a registration plan.
    pub origin: String,
    /// The recipe's agency.
    pub agency: String,
    /// Whether the set is mixed, so the source inventory permission applies
    /// instead of the patrons permission (point 10).
    pub mixed: bool,
    /// The page's rows that describe a patron, in row order.
    pub rows: Vec<ProjectedPatron>,
    /// Blank rows of the page, which are counted and not written.
    pub blank: u64,
    /// The cursor under the batch id followed by [`CURSOR_SUFFIX`].
    pub checkpoint: Checkpoint,
    /// What the store read for the page, as the preview saw it.
    pub stamp: String,
}

impl std::fmt::Debug for PatronPage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PatronPage")
            .field("rows", &self.rows.len())
            .field("blank", &self.blank)
            .finish_non_exhaustive()
    }
}

/// The digest of one row as `patron_origins.projection` keeps it, so a
/// patron a registration plan imported from the same id and fields reads as
/// the same.
/// # Errors
/// Reports a registration that cannot be serialized.
pub fn projection(row: &ProjectedPatron) -> Result<String, serde_json::Error> {
    crate::import::patron::fingerprint(&(1, &row.external_id, &row.fields))
}

/// A request to review, or with a stamp confirm, the next patron page.
pub struct PatronWriteRequest {
    /// The recipe whose patron member is written: a patron-set recipe, or a
    /// mixed one with `mapping.patrons`.
    pub document: super::patrons::Document,
    /// The stamp of the reviewed page, which confirms it.
    pub approval: Option<String>,
}

/// What reviewing, or confirming, a patron page gives the operator.
#[derive(Serialize)]
pub struct PatronPageReply {
    /// The page's counts and refused rows.
    pub review: PatronPageReview,
    /// The recipe the page was read with.
    pub recipe_sha256: String,
    /// The stamp that confirms this page.
    pub stamp: String,
    /// Patrons created, once the page is confirmed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<usize>,
}
