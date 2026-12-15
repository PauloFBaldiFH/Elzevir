// SPDX-License-Identifier: GPL-3.0-or-later
//! The acquisitions' own search index, beside the catalog's: purchase suggestions
//! (docs/specs/acquisitions/suggestions.md, item 25) and vendors
//! (docs/specs/acquisitions/vendors.md, item 24) now, orders in a later task of Phase 11.
//! It is kept by the same effect outbox as the catalog's, with its own cursor, and holds no
//! patron data.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_domain::catalog::{BranchId, IdentifierKind};
use elzevir_domain::suggestion::SuggestionStatus;

use crate::purchase_suggestions::SuggestionId;
use crate::search::{
    Effect, EffectLog, EffectLogError, IndexReport, SearchError, normalized_identifier,
};
use crate::vendors::VendorId;

/// Effect kind asking the acquisitions index to rebuild one suggestion's document.
pub const REINDEX_SUGGESTION: &str = "acquisitions.reindex_suggestion";

/// Effect kind asking the acquisitions index to rebuild one vendor's document.
pub const REINDEX_VENDOR: &str = "acquisitions.reindex_vendor";

/// Most suggestions or vendors one search gives back.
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

/// What the index knows of a vendor: the names staff find it by and whether it is
/// active (item 24).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorDocument {
    /// Which vendor.
    pub id: VendorId,
    /// Its name.
    pub name: String,
    /// Its other names, in their order.
    pub other_names: Vec<String>,
    /// Whether it is active.
    pub active: bool,
}

/// One change to the acquisitions index, committed with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcquisitionBatch {
    /// Suggestions to add or replace.
    pub upserts: Vec<SuggestionDocument>,
    /// Suggestions that no longer exist.
    pub removals: Vec<SuggestionId>,
    /// Vendors to add or replace.
    pub vendors: Vec<VendorDocument>,
    /// Vendors that no longer exist.
    pub gone_vendors: Vec<VendorId>,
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

    /// The vendors with every word of `text` in their name or in one of their other names
    /// (accents and case ignored, as the catalog), the inactive ones only when `inactive`;
    /// at most [`MAX_FOUND`], by id. Koha: `Koha::Acquisition::Booksellers->search` on
    /// `name` and `aliases.alias` (`acqui/booksellers.pl`).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_vendors(&self, text: &str, inactive: bool) -> Result<Vec<VendorId>, SearchError>;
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

/// Port: the vendors as the index sees them.
pub trait VendorDocuments: Send + Sync {
    /// The document of each vendor, or `None` for one that no longer exists.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn vendor_documents(
        &self,
        ids: &[VendorId],
    ) -> Result<Vec<(VendorId, Option<VendorDocument>)>, SearchError>;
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
    D: SuggestionDocuments + VendorDocuments + ?Sized,
    I: AcquisitionIndex + ?Sized,
{
    let mut report = IndexReport::default();
    while !should_stop() {
        let effects = log.after(index.cursor()?, batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        report.effects = report.effects.saturating_add(count(effects.len()));
        let mut suggestions = BTreeSet::new();
        let mut vendors = BTreeSet::new();
        for logged in &effects {
            match logged.effect {
                Effect::ReindexSuggestion(id) => {
                    suggestions.insert(id);
                }
                Effect::ReindexVendor(id) => {
                    vendors.insert(id);
                }
                Effect::ReindexInstance(_)
                | Effect::ReindexSubscription(_)
                | Effect::ReindexAuthority(_)
                | Effect::ReindexPages
                | Effect::Other => {}
            }
        }
        let out = batch_of(documents, &suggestions, &vendors, last)?;
        let indexed = out.upserts.len().saturating_add(out.vendors.len());
        let removed = out.removals.len().saturating_add(out.gone_vendors.len());
        report.indexed = report.indexed.saturating_add(count(indexed));
        report.removed = report.removed.saturating_add(count(removed));
        index.apply(out)?;
    }
    Ok(report)
}

/// The documents of the suggestions and vendors one batch of effects names.
fn batch_of<D>(
    documents: &D,
    suggestions: &BTreeSet<SuggestionId>,
    vendors: &BTreeSet<VendorId>,
    cursor: i64,
) -> Result<AcquisitionBatch, SearchError>
where
    D: SuggestionDocuments + VendorDocuments + ?Sized,
{
    let mut out = AcquisitionBatch {
        upserts: Vec::new(),
        removals: Vec::new(),
        vendors: Vec::new(),
        gone_vendors: Vec::new(),
        cursor,
    };
    if !suggestions.is_empty() {
        let ids: Vec<SuggestionId> = suggestions.iter().copied().collect();
        for (id, document) in documents.suggestion_documents(&ids)? {
            match document {
                Some(document) => out.upserts.push(document),
                None => out.removals.push(id),
            }
        }
    }
    if !vendors.is_empty() {
        let ids: Vec<VendorId> = vendors.iter().copied().collect();
        for (id, document) in documents.vendor_documents(&ids)? {
            match document {
                Some(document) => out.vendors.push(document),
                None => out.gone_vendors.push(id),
            }
        }
    }
    Ok(out)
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

    impl VendorDocuments for Stored {
        fn vendor_documents(
            &self,
            ids: &[VendorId],
        ) -> Result<Vec<(VendorId, Option<VendorDocument>)>, SearchError> {
            Ok(ids
                .iter()
                .map(|id| {
                    let document = (id.0 != 8).then(|| VendorDocument {
                        id: *id,
                        name: format!("Vendor {}", id.0),
                        other_names: Vec::new(),
                        active: true,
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

        fn find_vendors(&self, _: &str, _: bool) -> Result<Vec<VendorId>, SearchError> {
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
    fn vendors_are_indexed_beside_suggestions_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexVendor(VendorId(7))),
            logged(2, Effect::ReindexSuggestion(SuggestionId(1))),
            logged(3, Effect::ReindexVendor(VendorId(7))),
            logged(4, Effect::ReindexVendor(VendorId(8))),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(10).unwrap();
        let report = index_acquisitions_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (4, 2, 1));
        let batches = index.0.lock().unwrap();
        assert_eq!(batches.len(), 1);
        let names: Vec<&str> = batches[0].vendors.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["Vendor 7"]);
        assert_eq!(batches[0].gone_vendors, [VendorId(8)]);
        assert_eq!(batches[0].upserts.len(), 1);
    }

    #[test]
    fn an_isbn_is_compared_without_hyphens() {
        assert_eq!(
            SuggestionDocument::isbn_key(" 85-7232-040-x "),
            "857232040X"
        );
    }
}
