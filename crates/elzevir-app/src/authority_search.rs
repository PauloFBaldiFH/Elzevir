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
use crate::authority_unlink::{LinkedAuthority, UnlinkingKind};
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

impl AuthorityClass {
    /// The class the list opens on when it finds `agents` and `subjects`: the one `asked`
    /// for, else the agents, or the subjects when only subjects are found
    /// (authorities.md, item 36).
    #[must_use]
    pub fn opened(asked: Option<Self>, agents: u64, subjects: u64) -> Self {
        asked.unwrap_or(if agents == 0 && subjects > 0 {
            Self::Subject
        } else {
            Self::Agent
        })
    }
}

/// An authority the index found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundAuthority {
    /// Which authority.
    pub authority: LinkedAuthority,
    /// Whether its heading begins with the text typed (item 62).
    pub begins: bool,
}

/// One page of the authorities found, with how many of each class are found in all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPage {
    /// The class of the page, as [`AuthorityClass::opened`] chooses it.
    pub class: AuthorityClass,
    /// The authorities of this page, in the order of [`AuthorityIndex::find`].
    pub found: Vec<FoundAuthority>,
    /// How many agents match, on every page.
    pub agents: u64,
    /// How many controlled subjects match, on every page.
    pub subjects: u64,
}

/// An authority one of whose names is the text typed, whole (search-and-record.md, item 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedAuthority {
    /// Which authority.
    pub authority: LinkedAuthority,
    /// Whether the text is its heading; otherwise it is a variant form that has a word the
    /// heading does not.
    pub adopted: bool,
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

    /// The authorities of the class [`AuthorityClass::opened`] chooses that
    /// [`AuthorityIndex::find`] would list for `text`, after the first `skip` and at most
    /// `limit`, with how many of each class it finds in all (authorities.md, items 35 to
    /// 37). The counts and the page come from one state of the index, so they agree while
    /// the indexer commits.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn page(
        &self,
        class: Option<AuthorityClass>,
        text: &str,
        skip: usize,
        limit: usize,
    ) -> Result<FoundPage, SearchError>;

    /// Up to `limit` authorities of `class` whose heading is `text` and up to `limit` that
    /// have it as a variant form with a word their heading does not have, each part most
    /// used first (search-and-record.md, items 27 and 28). The whole name counts: the same
    /// words in any order, case and accents ignored, with or without its years.
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn named(
        &self,
        class: AuthorityClass,
        text: &str,
        limit: usize,
    ) -> Result<Vec<NamedAuthority>, SearchError>;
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

/// How many authorities a page of the list shows (authorities.md, item 37).
pub const LIST_PAGE: usize = 25;

/// The longest search the list reads, in characters (item 37).
pub const MAX_LOOKUP: usize = 200;

/// An authority on the list (item 38).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedAuthority {
    /// Which authority.
    pub authority: LinkedAuthority,
    /// Its class and kind, for its icon.
    pub kind: UnlinkingKind,
    /// Its heading.
    pub heading: String,
    /// Its variant forms that hold every word typed, when the heading does not.
    pub variants: Vec<String>,
    /// How many Works name it.
    pub works: u64,
}

/// One page of the list of authorities (items 36 and 37).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityList {
    /// The tab shown.
    pub class: AuthorityClass,
    /// Its authorities on this page.
    pub rows: Vec<ListedAuthority>,
    /// How many agents are found in all.
    pub agents: u64,
    /// How many controlled subjects are found in all.
    pub subjects: u64,
}

impl AuthorityList {
    /// How many authorities the tab shown finds in all.
    #[must_use]
    pub const fn total(&self) -> u64 {
        match self.class {
            AuthorityClass::Agent => self.agents,
            AuthorityClass::Subject => self.subjects,
        }
    }
}

/// How many headings of each class a see reference names at most
/// (search-and-record.md, item 29).
pub const SEE_LIMIT: usize = 5;

/// A heading a reader who typed another form is sent to (search-and-record.md, items 27
/// and 29).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeeReference {
    /// Whether it names agents or subjects.
    pub class: AuthorityClass,
    /// The adopted heading.
    pub heading: String,
    /// Whether the text typed is this very heading, and also another authority's variant
    /// form.
    pub adopted: bool,
}

/// Port: the list of authorities that the top bar's Authorities scope opens
/// (authorities.md, items 33 to 41).
pub trait AuthorityLookup: Send + Sync {
    /// Page `page` (from 1) of the authorities of `class` that `text` finds, as
    /// [`AuthorityIndex::find`] orders them; without a class, the agents, or the subjects
    /// when only subjects are found (item 36).
    ///
    /// # Errors
    ///
    /// When the index or storage cannot be read.
    fn look_up(
        &self,
        class: Option<AuthorityClass>,
        text: &str,
        page: NonZeroUsize,
    ) -> Result<AuthorityList, CatalogReadError>;

    /// Every authority of `class` that `text` finds, in the order of the list
    /// (authority-export.md, item 27).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn found(
        &self,
        class: AuthorityClass,
        text: &str,
    ) -> Result<Vec<LinkedAuthority>, CatalogReadError>;

    /// The headings to see for `text`, which is a variant form of them, among `classes`:
    /// first a heading that is the text itself, when another has it as a variant form.
    /// Empty when no authority with Works has the text as a variant form
    /// (search-and-record.md, items 27 to 29).
    ///
    /// # Errors
    ///
    /// When the index or storage cannot be read.
    fn see(
        &self,
        classes: &[AuthorityClass],
        text: &str,
    ) -> Result<Vec<SeeReference>, CatalogReadError>;

    /// The authorities among `classes` whose heading is `text`, whole (search-and-record.md,
    /// item 27a).
    ///
    /// # Errors
    ///
    /// When the index cannot be read.
    fn headed(
        &self,
        classes: &[AuthorityClass],
        text: &str,
    ) -> Result<Vec<LinkedAuthority>, CatalogReadError>;
}

impl<I, S> AuthorityLookup for IndexedSuggestions<I, S>
where
    I: AuthorityIndex + ?Sized,
    S: SuggestionsById + AuthorityDocuments + ?Sized,
{
    fn look_up(
        &self,
        class: Option<AuthorityClass>,
        text: &str,
        page: NonZeroUsize,
    ) -> Result<AuthorityList, CatalogReadError> {
        let text: String = text.chars().take(MAX_LOOKUP).collect();
        let failed = |error: SearchError| CatalogReadError(error.0);
        let skip = (page.get() - 1).saturating_mul(LIST_PAGE);
        // One question to the index: asking again could meet another commit of the indexer,
        // and the page would show rows under a count of zero.
        let found = self
            .index
            .page(class, &text, skip, LIST_PAGE)
            .map_err(failed)?;
        Ok(AuthorityList {
            class: found.class,
            rows: self.listed(&found.found, &text)?,
            agents: found.agents,
            subjects: found.subjects,
        })
    }

    fn found(
        &self,
        class: AuthorityClass,
        text: &str,
    ) -> Result<Vec<LinkedAuthority>, CatalogReadError> {
        let text: String = text.chars().take(MAX_LOOKUP).collect();
        let failed = |error: SearchError| CatalogReadError(error.0);
        let counted = self.index.page(Some(class), &text, 0, 0).map_err(failed)?;
        let total = match class {
            AuthorityClass::Agent => counted.agents,
            AuthorityClass::Subject => counted.subjects,
        };
        let total = usize::try_from(total).unwrap_or(usize::MAX);
        let page = self
            .index
            .page(Some(class), &text, 0, total)
            .map_err(failed)?;
        Ok(page.found.into_iter().map(|one| one.authority).collect())
    }

    fn see(
        &self,
        classes: &[AuthorityClass],
        text: &str,
    ) -> Result<Vec<SeeReference>, CatalogReadError> {
        let failed = |error: SearchError| CatalogReadError(error.0);
        let mut references: Vec<SeeReference> = Vec::new();
        for class in classes {
            let named = self.index.named(*class, text, SEE_LIMIT).map_err(failed)?;
            if named.is_empty() {
                continue;
            }
            let ids: Vec<LinkedAuthority> = named.iter().map(|named| named.authority).collect();
            let documents = self.rows.authority_documents(&ids).map_err(failed)?;
            for named in named {
                let heading = documents
                    .iter()
                    .find(|(known, _)| *known == named.authority)
                    .and_then(|(_, document)| document.as_ref())
                    .filter(|document| document.works > 0)
                    .map(|document| document.heading.clone());
                let Some(heading) = heading else { continue };
                // Two authorities may share a heading, and its link finds both.
                if !references
                    .iter()
                    .any(|known| known.class == *class && known.heading == heading)
                {
                    references.push(SeeReference {
                        class: *class,
                        heading,
                        adopted: named.adopted,
                    });
                }
            }
        }
        if references.iter().all(|reference| reference.adopted) {
            return Ok(Vec::new());
        }
        references.sort_by_key(|reference| !reference.adopted);
        Ok(references)
    }

    fn headed(
        &self,
        classes: &[AuthorityClass],
        text: &str,
    ) -> Result<Vec<LinkedAuthority>, CatalogReadError> {
        let failed = |error: SearchError| CatalogReadError(error.0);
        let mut headed = Vec::new();
        for class in classes {
            let named = self.index.named(*class, text, SEE_LIMIT).map_err(failed)?;
            let adopted = named.into_iter().filter(|named| named.adopted);
            headed.extend(adopted.map(|named| named.authority));
        }
        Ok(headed)
    }
}

impl<I, S> IndexedSuggestions<I, S>
where
    I: ?Sized,
    S: SuggestionsById + AuthorityDocuments + ?Sized,
{
    /// The rows of `found`, in its order, without those storage no longer has.
    fn listed(
        &self,
        found: &[FoundAuthority],
        text: &str,
    ) -> Result<Vec<ListedAuthority>, CatalogReadError> {
        let authorities: Vec<LinkedAuthority> = found.iter().map(|found| found.authority).collect();
        let agent_ids: Vec<_> = authorities
            .iter()
            .filter_map(|authority| match authority {
                LinkedAuthority::Agent(id) => Some(*id),
                LinkedAuthority::Subject(_) => None,
            })
            .collect();
        let subject_ids: Vec<_> = authorities
            .iter()
            .filter_map(|authority| match authority {
                LinkedAuthority::Subject(id) => Some(*id),
                LinkedAuthority::Agent(_) => None,
            })
            .collect();
        let agents = if agent_ids.is_empty() {
            Vec::new()
        } else {
            self.rows.agents_by_id(&agent_ids)?
        };
        let subjects = if subject_ids.is_empty() {
            Vec::new()
        } else {
            self.rows.subjects_by_id(&subject_ids)?
        };
        let documents = if authorities.is_empty() {
            Vec::new()
        } else {
            self.rows
                .authority_documents(&authorities)
                .map_err(|error| CatalogReadError(error.0))?
        };
        let typed = folded_words(text);
        Ok(authorities
            .into_iter()
            .filter_map(|authority| {
                let (kind, heading, works) = match authority {
                    LinkedAuthority::Agent(id) => agents
                        .iter()
                        .find(|row| row.id == id)
                        .map(|row| (UnlinkingKind::Agent(row.kind), &row.heading, row.works))?,
                    LinkedAuthority::Subject(id) => subjects
                        .iter()
                        .find(|row| row.id == id)
                        .map(|row| (UnlinkingKind::Subject(row.kind), &row.heading, row.works))?,
                };
                let variants = if holds_every_word(heading, &typed) {
                    Vec::new()
                } else {
                    documents
                        .iter()
                        .find(|(known, _)| *known == authority)
                        .and_then(|(_, document)| document.as_ref())
                        .map(|document| {
                            document
                                .variants
                                .iter()
                                .filter(|variant| holds_every_word(variant, &typed))
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default()
                };
                Some(ListedAuthority {
                    authority,
                    kind,
                    heading: heading.clone(),
                    variants,
                    works,
                })
            })
            .collect())
    }
}

/// The words of `text` as names compare: lower case and without accents.
fn folded_words(text: &str) -> Vec<String> {
    folded(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether every word of `words` starts a word of `name` (item 35).
fn holds_every_word(name: &str, words: &[String]) -> bool {
    let own = folded_words(name);
    words
        .iter()
        .all(|word| own.iter().any(|known| known.starts_with(word.as_str())))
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

        fn page(
            &self,
            class: Option<AuthorityClass>,
            _: &str,
            _: usize,
            _: usize,
        ) -> Result<FoundPage, SearchError> {
            Ok(FoundPage {
                class: AuthorityClass::opened(class, 0, 0),
                found: Vec::new(),
                agents: 0,
                subjects: 0,
            })
        }

        fn named(
            &self,
            _: AuthorityClass,
            _: &str,
            _: usize,
        ) -> Result<Vec<NamedAuthority>, SearchError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn the_list_opens_on_subjects_only_when_no_agent_is_found() {
        use AuthorityClass::{Agent, Subject};
        assert_eq!(AuthorityClass::opened(None, 0, 0), Agent);
        assert_eq!(AuthorityClass::opened(None, 1, 9), Agent);
        assert_eq!(AuthorityClass::opened(None, 0, 1), Subject);
        // A tab asked for stays, even with nothing in it.
        assert_eq!(AuthorityClass::opened(Some(Agent), 0, 1), Agent);
        assert_eq!(AuthorityClass::opened(Some(Subject), 1, 0), Subject);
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
