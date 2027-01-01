// SPDX-License-Identifier: GPL-3.0-or-later
//! The pages' own search index, beside the catalog's (docs/specs/interface/page-builder.md,
//! item 34): the published OPAC pages, by their title and the texts readers see, so the
//! OPAC search can offer them without changing the catalog's counts. Pages are few and
//! change seldom, so any change to the contents rebuilds the whole index from storage;
//! the window and the reader's branch are applied when the found pages are shown.

use std::num::NonZeroUsize;

use crate::contents::ContentId;
use crate::search::{Effect, EffectLog, EffectLogError, IndexReport, SearchError};

/// Effect kind asking the pages' index to be built again from the stored pages.
pub const REINDEX_PAGES: &str = "pages.reindex";

/// Most pages one search gives back, before the reader's window and branch narrow them.
pub const MAX_FOUND: usize = 50;

/// What the index knows of a page: what readers search it by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSearchDocument {
    /// Which page.
    pub id: ContentId,
    /// Its title.
    pub title: String,
    /// The texts readers see in it: its Markdown, or the texts of its blocks.
    pub text: String,
}

/// One change to the pages' index, committed with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageBatch {
    /// Every page the index now holds, replacing what it held; `None` keeps them.
    pub pages: Option<Vec<PageSearchDocument>>,
    /// The last outbox id this batch covers.
    pub cursor: i64,
}

/// Port: the pages' full-text index.
pub trait PageIndex: Send + Sync {
    /// The last outbox id already in the index; `None` for an index never built, which
    /// is filled from storage before the outbox is read.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn cursor(&self) -> Result<Option<i64>, SearchError>;

    /// Applies `batch` and commits it with its cursor, atomically.
    ///
    /// # Errors
    ///
    /// When the index cannot be written.
    fn apply(&self, batch: PageBatch) -> Result<(), SearchError>;

    /// The pages with every word of `text` in their title or text (accents and case
    /// ignored, as the catalog), best first; at most [`MAX_FOUND`].
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find_pages(&self, text: &str) -> Result<Vec<ContentId>, SearchError>;
}

/// Port: the pages the index holds, as stored now.
pub trait PageSearchDocuments: Send + Sync {
    /// The document of every published page shown on the OPAC, whatever its window.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn page_search_documents(&self) -> Result<Vec<PageSearchDocument>, SearchError>;
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PageIndexError {
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// Storage or the index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// Brings the pages' index up to the end of the outbox, batch by batch, until
/// `should_stop` returns true before a batch; an index never built is first filled from
/// storage. Running it twice is harmless.
///
/// # Errors
///
/// [`PageIndexError`] when the outbox, storage or the index fails.
pub fn index_pages_until<L, D, I>(
    log: &L,
    documents: &D,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<IndexReport, PageIndexError>
where
    L: EffectLog + ?Sized,
    D: PageSearchDocuments + ?Sized,
    I: PageIndex + ?Sized,
{
    whole_index_until(
        (log, Effect::ReindexPages),
        || documents.page_search_documents(),
        || index.cursor(),
        |pages, cursor| index.apply(PageBatch { pages, cursor }),
        (batch, &mut should_stop),
    )
}

/// Brings an index that is always built whole up to the end of the outbox: `read` gives all
/// it holds, and `wanted` is the effect that asks for it again.
pub(crate) fn whole_index_until<L, T>(
    (log, wanted): (&L, Effect),
    read: impl Fn() -> Result<Vec<T>, SearchError>,
    cursor: impl Fn() -> Result<Option<i64>, SearchError>,
    apply: impl Fn(Option<Vec<T>>, i64) -> Result<(), SearchError>,
    (batch, should_stop): (NonZeroUsize, &mut dyn FnMut() -> bool),
) -> Result<IndexReport, PageIndexError>
where
    L: EffectLog + ?Sized,
{
    let mut report = IndexReport::default();
    if cursor()?.is_none() {
        let all = read()?;
        report.indexed = count(all.len());
        apply(Some(all), 0)?;
    }
    while !should_stop() {
        let effects = log.after(cursor()?.unwrap_or(0), batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        report.effects = report.effects.saturating_add(count(effects.len()));
        // However many changes the batch holds, the index is built once.
        let all = if effects.iter().any(|logged| logged.effect == wanted) {
            let all = read()?;
            report.indexed = report.indexed.saturating_add(count(all.len()));
            Some(all)
        } else {
            None
        };
        apply(all, last)?;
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

    struct Stored(Mutex<usize>);

    impl PageSearchDocuments for Stored {
        fn page_search_documents(&self) -> Result<Vec<PageSearchDocument>, SearchError> {
            *self.0.lock().unwrap() += 1;
            Ok(vec![PageSearchDocument {
                id: ContentId(3),
                title: "Horário".to_owned(),
                text: "Segunda a sexta.".to_owned(),
            }])
        }
    }

    #[derive(Default)]
    struct Index(Mutex<Vec<PageBatch>>);

    impl PageIndex for Index {
        fn cursor(&self) -> Result<Option<i64>, SearchError> {
            Ok(self.0.lock().unwrap().last().map(|batch| batch.cursor))
        }

        fn apply(&self, batch: PageBatch) -> Result<(), SearchError> {
            self.0.lock().unwrap().push(batch);
            Ok(())
        }

        fn find_pages(&self, _: &str) -> Result<Vec<ContentId>, SearchError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn a_new_index_is_filled_then_built_again_once_per_batch_with_a_change() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(1, Effect::ReindexPages),
            logged(2, Effect::Other),
            logged(3, Effect::ReindexPages),
            logged(4, Effect::Other),
            logged(5, Effect::Other),
        ]);
        let stored = Stored(Mutex::new(0));
        let index = Index::default();
        let batch = NonZeroUsize::new(3).unwrap();
        let report = index_pages_until(&log, &stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed), (5, 2));
        // Filled from storage, then once for the first batch, never for the second.
        assert_eq!(*stored.0.lock().unwrap(), 2);
        let batches = index.0.lock().unwrap();
        let shape: Vec<(i64, bool)> = batches
            .iter()
            .map(|batch| (batch.cursor, batch.pages.is_some()))
            .collect();
        assert_eq!(shape, [(0, true), (3, true), (5, false)]);
        drop(batches);
        let again = index_pages_until(&log, &stored, &index, batch, || false).unwrap();
        assert_eq!(again, IndexReport::default());
        assert_eq!(*stored.0.lock().unwrap(), 2);
    }
}
