// SPDX-License-Identifier: GPL-3.0-or-later
//! Works with no Instance: what goes into their index, and the indexer that follows the
//! effect outbox (docs/specs/catalog/moving.md, items 28 to 31). The catalog's index has
//! one document per Instance, so it cannot find them.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use elzevir_domain::catalog::WorkId;

use crate::catalog::{CatalogReadError, CatalogReader};
use crate::instance_move::MoveWork;
use crate::search::{Effect, EffectLog, EffectLogError, SearchError};

/// Effect kind asking the index to read one Work again after commit.
pub const REINDEX_LONE_WORK: &str = "catalog.reindex_lone_work";

/// The longest text a search of these Works reads.
pub const MAX_WORDS_CHARS: usize = 200;

/// Most of these Works a page or a dialog lists (item 29).
pub const MOST_LISTED: usize = 8;

/// What the index knows about one Work with no Instance (item 28).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoneWorkDocument {
    /// The Work; one document each.
    pub id: WorkId,
    /// Its title.
    pub title: String,
    /// Where its title stands in a list
    /// ([title order](../../../docs/specs/catalog/title-order.md)).
    pub title_key: String,
    /// The headings of its contributors.
    pub contributors: Vec<String>,
}

/// One change to the index, committed with the outbox position it reaches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoneWorkBatch {
    /// Documents to add or replace (by Work).
    pub upserts: Vec<LoneWorkDocument>,
    /// Works that are gone or have an Instance now.
    pub removals: Vec<WorkId>,
    /// The last outbox id this batch covers; saved with the commit.
    pub cursor: i64,
}

/// The Works found, by title then number, with how many match in all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoneWorksFound {
    /// How many match.
    pub total: usize,
    /// The first of them.
    pub works: Vec<WorkId>,
}

/// Port: the index of the Works with no Instance.
pub trait LoneWorkIndex: Send + Sync {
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
    fn apply(&self, batch: LoneWorkBatch) -> Result<(), SearchError>;

    /// The Works that have every word of `text`, at most `limit`; none when it has no
    /// word.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn search(&self, text: &str, limit: usize) -> Result<LoneWorksFound, SearchError>;
}

/// Port: the documents, read from storage.
pub trait LoneWorkSource: Send + Sync {
    /// The documents of `works` that exist and have no Instance.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn lone_works(&self, works: &[WorkId]) -> Result<Vec<LoneWorkDocument>, SearchError>;
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LoneWorkIndexError {
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// Storage or the index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// Brings the index up to the end of the outbox, `batch` effects at a time, until it is
/// there or `should_stop` returns true; returns the effects read.
///
/// # Errors
///
/// [`LoneWorkIndexError`] when the outbox, storage or the index fails.
pub fn index_lone_works_until<L, S, I>(
    log: &L,
    source: &S,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<u64, LoneWorkIndexError>
where
    L: EffectLog + ?Sized,
    S: LoneWorkSource + ?Sized,
    I: LoneWorkIndex + ?Sized,
{
    let mut read = 0_u64;
    while !should_stop() {
        let effects = log.after(index.cursor()?, batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        read = read.saturating_add(u64::try_from(effects.len()).unwrap_or(u64::MAX));
        let mut asked: BTreeSet<WorkId> = effects
            .iter()
            .filter_map(|logged| match logged.effect {
                Effect::ReindexLoneWork(work) => Some(work),
                _ => None,
            })
            .collect();
        let works: Vec<WorkId> = asked.iter().copied().collect();
        let upserts = if works.is_empty() {
            Vec::new()
        } else {
            source.lone_works(&works)?
        };
        for document in &upserts {
            asked.remove(&document.id);
        }
        index.apply(LoneWorkBatch {
            upserts,
            removals: asked.into_iter().collect(),
            cursor: last,
        })?;
    }
    Ok(read)
}

/// The Works with no Instance that have every word of `text`, as the dialogs name them.
/// One that got an Instance or went away since the index read it is left out.
///
/// # Errors
///
/// When storage or the index fails.
pub fn find(
    index: &dyn LoneWorkIndex,
    catalog: &dyn CatalogReader,
    text: &str,
    limit: usize,
) -> Result<Vec<MoveWork>, CatalogReadError> {
    let found = index
        .search(text, limit)
        .map_err(|error| CatalogReadError(error.0))?;
    let mut works = Vec::new();
    for work in found.works {
        works.extend(catalog.move_work(work)?);
    }
    Ok(works)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::search::LoggedEffect;

    struct Log(Vec<LoggedEffect>);

    impl EffectLog for Log {
        fn after(&self, cursor: i64, limit: usize) -> Result<Vec<LoggedEffect>, EffectLogError> {
            let later = self.0.iter().filter(|logged| logged.id > cursor);
            Ok(later.take(limit).copied().collect())
        }
    }

    /// Only Work 1 has no Instance.
    struct Source;

    impl LoneWorkSource for Source {
        fn lone_works(&self, works: &[WorkId]) -> Result<Vec<LoneWorkDocument>, SearchError> {
            let lone = works.iter().filter(|work| work.0 == 1);
            Ok(lone.map(|work| document(work.0)).collect())
        }
    }

    #[derive(Default)]
    struct Index(Mutex<Vec<LoneWorkBatch>>);

    impl LoneWorkIndex for Index {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .last()
                .map_or(0, |batch| batch.cursor))
        }

        fn apply(&self, batch: LoneWorkBatch) -> Result<(), SearchError> {
            self.0.lock().unwrap().push(batch);
            Ok(())
        }

        fn search(&self, _: &str, _: usize) -> Result<LoneWorksFound, SearchError> {
            Ok(LoneWorksFound::default())
        }
    }

    fn document(id: i64) -> LoneWorkDocument {
        LoneWorkDocument {
            id: WorkId(id),
            title: "Dom Casmurro".to_owned(),
            title_key: "dom casmurro".to_owned(),
            contributors: Vec::new(),
        }
    }

    #[test]
    fn a_work_with_an_instance_leaves_the_index_and_other_effects_only_move_the_cursor() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let log = Log(vec![
            logged(4, Effect::ReindexLoneWork(WorkId(1))),
            logged(5, Effect::ReindexLoneWork(WorkId(2))),
            logged(6, Effect::ReindexLoneWork(WorkId(1))),
            logged(9, Effect::Other),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(3).unwrap();
        let read = index_lone_works_until(&log, &Source, &index, batch, || false);
        assert_eq!(read, Ok(4));
        assert_eq!(
            *index.0.lock().unwrap(),
            [
                LoneWorkBatch {
                    upserts: vec![document(1)],
                    removals: vec![WorkId(2)],
                    cursor: 6,
                },
                LoneWorkBatch {
                    cursor: 9,
                    ..LoneWorkBatch::default()
                },
            ]
        );
        let stopped = index_lone_works_until(&log, &Source, &Index::default(), batch, || true);
        assert_eq!(stopped, Ok(0));
    }
}
