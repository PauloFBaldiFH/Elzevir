// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions' own search index, beside the catalog's: purchase suggestions now,
//! orders and vendors in later tasks of Phase 11 (docs/specs/acquisitions/suggestions.md,
//! item 25). It is kept by the same effect outbox as the catalog's, with its own cursor,
//! and holds no patron data.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_domain::catalog::{BranchId, IdentifierKind};
use elzevir_domain::suggestion::SuggestionStatus;

use crate::purchase_suggestions::SuggestionId;
use crate::search::{
    Effect, EffectLog, EffectLogError, IndexReport, SearchError, normalized_identifier,
};

/// Effect kind asking the acquisitions index to rebuild one suggestion's document.
pub const REINDEX_SUGGESTION: &str = "acquisitions.reindex_suggestion";

/// Most suggestions one search gives back.
pub const MAX_FOUND: usize = 1_000;

/// What the index knows of a suggestion: what staff search by and what narrows a tab,
/// never the patron (item 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionDocument {
    /// Which suggestion.
    pub id: SuggestionId,
    /// The title.
    pub title: String,
    /// The author, if typed.
    pub author: Option<String>,
    /// The publisher, if typed.
    pub publisher: Option<String>,
    /// The series, if typed.
    pub series: Option<String>,
    /// The ISBN, if typed, without hyphens or spaces.
    pub isbn: Option<String>,
    /// Its status.
    pub status: SuggestionStatus,
    /// The branch it is for, if any.
    pub branch: Option<BranchId>,
    /// Whether staff archived it.
    pub archived: bool,
}

impl SuggestionDocument {
    /// The ISBN as the index keeps and compares it: `85-7232-040-x` is `857232040X`.
    #[must_use]
    pub fn isbn_key(typed: &str) -> String {
        normalized_identifier(IdentifierKind::Isbn, typed.trim())
    }
}

/// One change to the acquisitions index, committed with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcquisitionBatch {
    /// Suggestions to add or replace.
    pub upserts: Vec<SuggestionDocument>,
    /// Suggestions that no longer exist.
    pub removals: Vec<SuggestionId>,
    /// The last outbox id this batch covers.
    pub cursor: i64,
}

/// Port: the acquisitions' full-text index.
pub trait AcquisitionIndex: Send + Sync {
    /// The last outbox id already in the index (0 for a new index).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn cursor(&self) -> Result<i64, SearchError>;

    /// Applies `batch` and commits it with its cursor, atomically.
    ///
    /// # Errors
    ///
    /// When the index cannot be written.
    fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError>;

    /// The suggestions with every word of `text` in their title, author, publisher or
    /// series (accents and case ignored, as the catalog), or whose ISBN is `text` with or
    /// without hyphens; at most [`MAX_FOUND`], by id.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_suggestions(&self, text: &str) -> Result<Vec<SuggestionId>, SearchError>;
}

/// Port: the suggestions as the index sees them.
pub trait SuggestionDocuments: Send + Sync {
    /// The document of each suggestion, or `None` for one that no longer exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn suggestion_documents(
        &self,
        ids: &[SuggestionId],
    ) -> Result<Vec<(SuggestionId, Option<SuggestionDocument>)>, SearchError>;
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AcquisitionIndexError {
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// Storage or the index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// Brings the acquisitions index up to the end of the outbox, batch by batch, until
/// `should_stop` returns true before a batch. Running it twice is harmless.
///
/// # Errors
///
/// [`AcquisitionIndexError`] when the outbox, storage or the index fails.
pub fn index_acquisitions_until<L, D, I>(
    log: &L,
    documents: &D,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<IndexReport, AcquisitionIndexError>
where
    L: EffectLog + ?Sized,
    D: SuggestionDocuments + ?Sized,
    I: AcquisitionIndex + ?Sized,
{
    let mut report = IndexReport::default();
    while !should_stop() {
        let effects = log.after(index.cursor()?, batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        report.effects = report.effects.saturating_add(count(effects.len()));
        let mut seen = BTreeSet::new();
        let ids: Vec<SuggestionId> = effects
            .iter()
            .filter_map(|logged| match logged.effect {
                Effect::ReindexSuggestion(id) => Some(id),
                Effect::ReindexInstance(_)
                | Effect::ReindexSubscription(_)
                | Effect::ReindexAuthority(_)
                | Effect::ReindexPages
                | Effect::Other => None,
            })
            .filter(|id| seen.insert(*id))
            .collect();
        let mut out = AcquisitionBatch {
            upserts: Vec::new(),
            removals: Vec::new(),
            cursor: last,
        };
        if !ids.is_empty() {
            for (id, document) in documents.suggestion_documents(&ids)? {
                match document {
                    Some(document) => out.upserts.push(document),
                    None => out.removals.push(id),
                }
            }
        }
        report.indexed = report.indexed.saturating_add(count(out.upserts.len()));
        report.removed = report.removed.saturating_add(count(out.removals.len()));
        index.apply(out)?;
    }
    Ok(report)
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::search::LoggedEffect;

    struct Log(Vec<LoggedEffect>);

    impl EffectLog for Log {
        fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
            Ok(self
                .0
                .iter()
                .filter(|logged| logged.id > cursor)
                .take(limit)
                .copied()
                .collect())
        }
    }

    struct Stored;

    impl SuggestionDocuments for Stored {
        fn suggestion_documents(
            &self,
            ids: &[SuggestionId],
        ) -> Result<Vec<(SuggestionId, Option<SuggestionDocument>)>, SearchError> {
            Ok(ids
                .iter()
                .map(|id| {
                    let document = (id.0 != 2).then(|| SuggestionDocument {
                        id: *id,
                        title: format!("Title {}", id.0),
                        author: None,
                        publisher: None,
                        series: None,
                        isbn: None,
                        status: SuggestionStatus::Pending,
                        branch: None,
                        archived: false,
                    });
                    (*id, document)
                })
                .collect())
        }
    }

    #[derive(Default)]
    struct Index(Mutex<Vec<AcquisitionBatch>>);

    impl AcquisitionIndex for Index {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .last()
                .map_or(0, |batch| batch.cursor))
        }

        fn apply(&self, batch: AcquisitionBatch) -> Result<(), SearchError> {
            self.0.lock().unwrap().push(batch);
            Ok(())
        }

        fn find_suggestions(&self, _: &str) -> Result<Vec<SuggestionId>, SearchError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn suggestions_are_indexed_once_per_batch_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexSuggestion(SuggestionId(1))),
            logged(
                2,
                Effect::ReindexInstance(elzevir_domain::catalog::InstanceId(9)),
            ),
            logged(3, Effect::ReindexSuggestion(SuggestionId(1))),
            logged(4, Effect::ReindexSuggestion(SuggestionId(2))),
            logged(5, Effect::Other),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(4).unwrap();
        let report = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (5, 1, 1));
        let batches = index.0.lock().unwrap();
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].cursor, 4);
        assert_eq!(batches[0].upserts.len(), 1);
        assert_eq!(batches[0].removals, [SuggestionId(2)]);
        // A batch without suggestions still moves the cursor.
        assert_eq!((batches[1].cursor, batches[1].upserts.len()), (5, 0));
        drop(batches);
        let again = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!(again, IndexReport::default());
    }

    #[test]
    fn an_isbn_is_compared_without_hyphens() {
        assert_eq!(
            SuggestionDocument::isbn_key(" 85-7232-040-x "),
            "857232040X"
        );
    }
}
