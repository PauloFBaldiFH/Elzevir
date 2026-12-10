// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities' own search index, beside the catalog's (docs/specs/catalog/editing.md,
//! items 61 to 63): agents and subjects found by the start of any word of their heading or
//! variant forms while a cataloger types. It is kept by the same effect outbox as the
//! catalog's, with its own cursor.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;

use crate::authority_duplicates::folded;
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::CatalogReadError;
use crate::search::{Effect, EffectLog, EffectLogError, IndexReport, SearchError};
use crate::suggestions::{
    AgentSuggestion, AuthoritySuggestions, SubjectSuggestion, SuggestionsById,
};

/// Effect kind asking the authorities' index to rebuild one authority's document.
pub const REINDEX_AUTHORITY: &str = "authorities.reindex_authority";

/// What the index knows of an agent or a subject.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityDocument {
    /// Which authority.
    pub authority: LinkedAuthority,
    /// Its heading.
    pub heading: String,
    /// Its variant forms: an independent record's, and the headings merges removed.
    pub variants: Vec<String>,
    /// How many Works name it.
    pub works: u64,
}

/// One change to the authorities' index, committed with the outbox position it reaches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityBatch {
    /// Authorities to add or replace.
    pub upserts: Vec<AuthorityDocument>,
    /// Authorities that no longer exist.
    pub removals: Vec<LinkedAuthority>,
    /// The last outbox id this batch covers.
    pub cursor: i64,
}

/// Which class a lookup asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthorityClass {
    /// Agents (persons, organizations, meetings, families).
    Agent,
    /// Subjects.
    Subject,
}

/// An authority the index found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundAuthority {
    /// Which authority.
    pub authority: LinkedAuthority,
    /// Whether its heading begins with the text typed (item 62).
    pub begins: bool,
}

/// Port: the authorities' search index.
pub trait AuthorityIndex: Send + Sync {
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
    fn apply(&self, batch: AuthorityBatch) -> Result<(), SearchError>;

    /// Up to `limit` authorities of `class` where every word of `text` starts a word of
    /// the heading or of a variant form, case and accents ignored (item 61): first those
    /// whose heading begins with `text`, then the others, each part by how many Works name
    /// them.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn find(
        &self,
        class: AuthorityClass,
        text: &str,
        limit: usize,
    ) -> Result<Vec<FoundAuthority>, SearchError>;
}

/// Port: the authorities as the index sees them.
pub trait AuthorityDocuments: Send + Sync {
    /// The document of each authority, or `None` for one that no longer exists or is an
    /// uncontrolled subject term, which is never suggested.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn authority_documents(
        &self,
        authorities: &[LinkedAuthority],
    ) -> Result<Vec<(LinkedAuthority, Option<AuthorityDocument>)>, SearchError>;
}

/// Why indexing stopped. What was committed before stays, with its cursor.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthorityIndexError {
    /// The outbox could not be read.
    #[error(transparent)]
    Effects(#[from] EffectLogError),
    /// Storage or the index failed.
    #[error(transparent)]
    Index(#[from] SearchError),
}

/// Brings the authorities' index up to the end of the outbox, batch by batch, until
/// `should_stop` returns true before a batch. Running it twice is harmless.
///
/// # Errors
///
/// [`AuthorityIndexError`] when the outbox, storage or the index fails.
pub fn index_authorities_until<L, D, I>(
    log: &L,
    documents: &D,
    index: &I,
    batch: NonZeroUsize,
    mut should_stop: impl FnMut() -> bool,
) -> Result<IndexReport, AuthorityIndexError>
where
    L: EffectLog + ?Sized,
    D: AuthorityDocuments + ?Sized,
    I: AuthorityIndex + ?Sized,
{
    let mut report = IndexReport::default();
    while !should_stop() {
        let effects = log.after(index.cursor()?, batch.get())?;
        let Some(last) = effects.last().map(|logged| logged.id) else {
            break;
        };
        report.effects = report.effects.saturating_add(count(effects.len()));
        let mut seen = BTreeSet::new();
        let authorities: Vec<LinkedAuthority> = effects
            .iter()
            .filter_map(|logged| match logged.effect {
                Effect::ReindexAuthority(authority) => Some(authority),
                _ => None,
            })
            .filter(|authority| seen.insert(key(*authority)))
            .collect();
        let mut out = AuthorityBatch {
            upserts: Vec::new(),
            removals: Vec::new(),
            cursor: last,
        };
        if !authorities.is_empty() {
            for (authority, document) in documents.authority_documents(&authorities)? {
                match document {
                    Some(document) => out.upserts.push(document),
                    None => out.removals.push(authority),
                }
            }
        }
        report.indexed = report.indexed.saturating_add(count(out.upserts.len()));
        report.removed = report.removed.saturating_add(count(out.removals.len()));
        index.apply(out)?;
    }
    Ok(report)
}

/// Suggestions found by the authorities' index and read from storage (items 61 and 62).
/// If the index fails, the stored headings that begin with the text are suggested
/// instead, as before task 9.4c1, so typing a name never ends in an error.
pub struct IndexedSuggestions<I: ?Sized, S: ?Sized> {
    /// The authorities' index.
    pub index: Arc<I>,
    /// Storage, for the rows found and for the fallback.
    pub rows: Arc<S>,
}

impl<I, S> AuthoritySuggestions for IndexedSuggestions<I, S>
where
    I: AuthorityIndex + ?Sized,
    S: AuthoritySuggestions + SuggestionsById + ?Sized,
{
    fn agents(&self, prefix: &str, limit: usize) -> Result<Vec<AgentSuggestion>, CatalogReadError> {
        let Ok(found) = self.index.find(AuthorityClass::Agent, prefix, limit) else {
            return self.rows.agents(prefix, limit);
        };
        let ids: Vec<_> = found
            .iter()
            .filter_map(|found| match found.authority {
                LinkedAuthority::Agent(id) => Some(id),
                LinkedAuthority::Subject(_) => None,
            })
            .collect();
        let mut rows = self.rows.agents_by_id(&ids)?;
        rows.sort_by_cached_key(|row| {
            let begins = begins(&found, LinkedAuthority::Agent(row.id));
            (!begins, Reverse(row.works), folded(&row.heading), row.id.0)
        });
        rows.truncate(limit);
        Ok(rows)
    }

    fn subjects(
        &self,
        prefix: &str,
        limit: usize,
    ) -> Result<Vec<SubjectSuggestion>, CatalogReadError> {
        let Ok(found) = self.index.find(AuthorityClass::Subject, prefix, limit) else {
            return self.rows.subjects(prefix, limit);
        };
        let ids: Vec<_> = found
            .iter()
            .filter_map(|found| match found.authority {
                LinkedAuthority::Subject(id) => Some(id),
                LinkedAuthority::Agent(_) => None,
            })
            .collect();
        let mut rows = self.rows.subjects_by_id(&ids)?;
        rows.sort_by_cached_key(|row| {
            let begins = begins(&found, LinkedAuthority::Subject(row.id));
            (!begins, Reverse(row.works), folded(&row.heading), row.id.0)
        });
        rows.truncate(limit);
        Ok(rows)
    }
}

fn begins(found: &[FoundAuthority], authority: LinkedAuthority) -> bool {
    found
        .iter()
        .any(|found| found.authority == authority && found.begins)
}

const fn key(authority: LinkedAuthority) -> (bool, i64) {
    match authority {
        LinkedAuthority::Agent(id) => (true, id.0),
        LinkedAuthority::Subject(id) => (false, id.0),
    }
}

fn count(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId};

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

    /// Agent 2 is gone; the rest exist.
    struct Stored;

    impl AuthorityDocuments for Stored {
        fn authority_documents(
            &self,
            authorities: &[LinkedAuthority],
        ) -> Result<Vec<(LinkedAuthority, Option<AuthorityDocument>)>, SearchError> {
            Ok(authorities
                .iter()
                .map(|authority| {
                    let gone = *authority == LinkedAuthority::Agent(AgentId(2));
                    let document = (!gone).then(|| AuthorityDocument {
                        authority: *authority,
                        heading: "Ribeyro, Lia".to_owned(),
                        variants: Vec::new(),
                        works: 1,
                    });
                    (*authority, document)
                })
                .collect())
        }
    }

    #[derive(Default)]
    struct Index(Mutex<Vec<AuthorityBatch>>);

    impl AuthorityIndex for Index {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .last()
                .map_or(0, |batch| batch.cursor))
        }

        fn apply(&self, batch: AuthorityBatch) -> Result<(), SearchError> {
            self.0.lock().unwrap().push(batch);
            Ok(())
        }

        fn find(
            &self,
            _: AuthorityClass,
            _: &str,
            _: usize,
        ) -> Result<Vec<FoundAuthority>, SearchError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn authorities_are_indexed_once_per_batch_and_gone_ones_removed() {
        let logged = |id, effect| LoggedEffect { id, effect };
        let agent = |id| Effect::ReindexAuthority(LinkedAuthority::Agent(AgentId(id)));
        let log = Log(vec![
            logged(1, agent(1)),
            logged(2, Effect::ReindexInstance(InstanceId(9))),
            logged(3, agent(1)),
            logged(4, agent(2)),
            logged(
                5,
                Effect::ReindexAuthority(LinkedAuthority::Subject(SubjectId(1))),
            ),
            logged(6, Effect::Other),
        ]);
        let index = Index::default();
        let batch = NonZeroUsize::new(4).unwrap();
        let report = index_authorities_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!((report.effects, report.indexed, report.removed), (6, 2, 1));
        let batches = index.0.lock().unwrap();
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].cursor, 4);
        assert_eq!(batches[0].upserts.len(), 1);
        assert_eq!(batches[0].removals, [LinkedAuthority::Agent(AgentId(2))]);
        // Agent 1 and subject 1 share an id and stay two documents.
        assert_eq!((batches[1].cursor, batches[1].upserts.len()), (6, 1));
        drop(batches);
        let again = index_authorities_until(&log, &Stored, &index, batch, || false).unwrap();
        assert_eq!(again, IndexReport::default());
    }
}
