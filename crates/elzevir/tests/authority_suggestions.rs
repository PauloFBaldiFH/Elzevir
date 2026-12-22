// SPDX-License-Identifier: GPL-3.0-or-later
//! Agents and subjects suggested while typing, through the authorities' search index
//! (docs/specs/catalog/editing.md, items 61 to 63): the store's triggers and effects, the
//! Tantivy index and the suggestions that read both. Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;
use std::sync::Arc;

use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_search::{
    AuthorityBatch, AuthorityClass, AuthorityIndex, AuthorityList, AuthorityLookup, FoundAuthority,
    FoundPage, IndexedSuggestions, ListedAuthority, NamedAuthority, index_authorities_until,
};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, NewContribution, NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::search::SearchError;
use elzevir_app::suggestions::AuthoritySuggestions;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectKind, WorkId};
use elzevir_search::TantivyAuthorities;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> Arc<ElzevirStore> {
    Arc::new(
        ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    )
}

fn submit(store: &ElzevirStore, command: CatalogCommand) -> WriteOutput {
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap()
}

fn person(heading: &str) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some("aut".to_owned()),
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn topic(heading: &str, uncontrolled: bool) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: (!uncontrolled).then(|| "lcsh".to_owned()),
        uncontrolled,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn add(
    store: &ElzevirStore,
    title: &str,
    contributions: Vec<NewContribution>,
    subjects: Vec<NewSubject>,
) -> WorkId {
    let record = NewRecord {
        work_title: title.to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions,
        subjects,
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    };
    match submit(store, CatalogCommand::AddRecord(Box::new(record))) {
        WriteOutput::Catalog(CatalogOutput::Record { work, .. }) => work,
        other => panic!("{other:?}"),
    }
}

fn agent(store: &ElzevirStore, heading: &str) -> (AgentId, i64) {
    let (id, version) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id, row_version FROM agents WHERE heading = ?1",
                [heading],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    (AgentId(id), version)
}

/// The suggestions as the staff screen reads them, after the indexer caught up.
fn suggestions(
    store: &Arc<ElzevirStore>,
    index: &Arc<TantivyAuthorities>,
) -> IndexedSuggestions<TantivyAuthorities, ElzevirStore> {
    let batch = NonZeroUsize::new(64).unwrap();
    index_authorities_until(&**store, &**store, &**index, batch, || false).unwrap();
    IndexedSuggestions {
        index: Arc::clone(index),
        rows: Arc::clone(store),
    }
}

fn agents(suggestions: &impl AuthoritySuggestions, text: &str) -> Vec<(String, u64)> {
    suggestions
        .agents(text, 10)
        .unwrap()
        .into_iter()
        .map(|agent| (agent.heading, agent.works))
        .collect()
}

fn subjects(suggestions: &impl AuthoritySuggestions, text: &str) -> Vec<String> {
    suggestions
        .subjects(text, 10)
        .unwrap()
        .into_iter()
        .map(|subject| subject.heading)
        .collect()
}

fn owned(rows: &[(&str, u64)]) -> Vec<(String, u64)> {
    rows.iter()
        .map(|(heading, works)| ((*heading).to_owned(), *works))
        .collect()
}

fn catalog(store: &ElzevirStore) {
    add(
        store,
        "Contos da serra",
        vec![
            person("Assis, Machado de, 1839-1908"),
            person("Liar, Teodoro"),
        ],
        vec![topic("Hortas urbanas", false)],
    );
    add(
        store,
        "Cartas do rio",
        vec![
            person("Assis, Machado de, 1839-1908"),
            person("Liar, Teodoro"),
        ],
        vec![topic("Hortas comunitárias", true)],
    );
    add(
        store,
        "Diário da lagoa",
        vec![
            person("Ribeyro, Lía"),
            person("Lima, Ana"),
            person("Liar, Teodoro"),
        ],
        Vec::new(),
    );
}

#[test]
fn every_word_typed_starts_a_word_and_headings_that_begin_with_it_come_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    let index = Arc::new(TantivyAuthorities::in_memory().unwrap());
    let found = suggestions(&store, &index);
    // Out of order, a middle word, accents and case ignored.
    let assis = owned(&[("Assis, Machado de, 1839-1908", 2)]);
    assert_eq!(agents(&found, "mach assis"), assis);
    assert_eq!(agents(&found, "MACHADO"), assis);
    assert_eq!(agents(&found, "assis, mách"), assis);
    assert_eq!(agents(&found, "achado"), owned(&[]));
    // "Liar" and "Lima" begin with "li", most used first; "Lía" only has a word that does.
    assert_eq!(
        agents(&found, "li"),
        owned(&[("Liar, Teodoro", 3), ("Lima, Ana", 1), ("Ribeyro, Lía", 1)])
    );
    assert_eq!(
        agents(&found, "lia"),
        owned(&[("Liar, Teodoro", 3), ("Ribeyro, Lía", 1)])
    );
    // An uncontrolled term is never suggested.
    assert_eq!(subjects(&found, "hortas"), ["Hortas urbanas"]);
    assert_eq!(subjects(&found, "urb"), ["Hortas urbanas"]);
    assert!(subjects(&found, "comunit").is_empty());
}

#[test]
fn a_merge_s_removed_heading_finds_the_authority_kept_with_its_works() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    add(&store, "Notas", vec![person("Ribeiro, Lia")], Vec::new());
    let index = Arc::new(TantivyAuthorities::in_memory().unwrap());
    let found = suggestions(&store, &index);
    assert_eq!(agents(&found, "ribeyro"), owned(&[("Ribeyro, Lía", 1)]));
    let (from, from_version) = agent(&store, "Ribeyro, Lía");
    let (into, into_version) = agent(&store, "Ribeiro, Lia");
    submit(
        &store,
        CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents { from, into },
            from_version,
            into_version,
        })),
    );
    let found = suggestions(&store, &index);
    let kept = owned(&[("Ribeiro, Lia", 2)]);
    assert_eq!(agents(&found, "ribeyro"), kept);
    assert_eq!(agents(&found, "lía rib"), kept);
    let ids: Vec<AgentId> = found
        .agents("ribe", 10)
        .unwrap()
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    assert_eq!(ids, [into]);
}

#[test]
fn a_new_index_is_filled_from_the_outbox_and_a_new_work_moves_an_authority_up() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    let index = Arc::new(TantivyAuthorities::in_memory().unwrap());
    suggestions(&store, &index);
    add(&store, "Versos", vec![person("Lima, Ana")], Vec::new());
    add(&store, "Prosas", vec![person("Lima, Ana")], Vec::new());
    add(&store, "Ensaios", vec![person("Lima, Ana")], Vec::new());
    let found = suggestions(&store, &index);
    assert_eq!(
        agents(&found, "li")[..2],
        owned(&[("Lima, Ana", 4), ("Liar, Teodoro", 3)])
    );
    // A second index replays the whole outbox, from the migration's queue on.
    let fresh = Arc::new(TantivyAuthorities::in_memory().unwrap());
    let again = suggestions(&store, &fresh);
    assert_eq!(agents(&again, "li"), agents(&found, "li"));
}

/// An index that always fails.
struct Broken;

impl AuthorityIndex for Broken {
    fn cursor(&self) -> Result<i64, SearchError> {
        Err(SearchError("broken".to_owned()))
    }

    fn apply(&self, _: AuthorityBatch) -> Result<(), SearchError> {
        Err(SearchError("broken".to_owned()))
    }

    fn find(
        &self,
        _: AuthorityClass,
        _: &str,
        _: usize,
    ) -> Result<Vec<FoundAuthority>, SearchError> {
        Err(SearchError("broken".to_owned()))
    }

    fn page(
        &self,
        _: Option<AuthorityClass>,
        _: &str,
        _: usize,
        _: usize,
    ) -> Result<FoundPage, SearchError> {
        Err(SearchError("broken".to_owned()))
    }

    fn named(
        &self,
        _: AuthorityClass,
        _: &str,
        _: usize,
    ) -> Result<Vec<NamedAuthority>, SearchError> {
        Err(SearchError("broken".to_owned()))
    }
}

#[test]
fn a_failing_index_falls_back_to_headings_that_begin_with_the_text() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    let found = IndexedSuggestions {
        index: Arc::new(Broken),
        rows: Arc::clone(&store),
    };
    assert_eq!(
        agents(&found, "Assis"),
        owned(&[("Assis, Machado de, 1839-1908", 2)])
    );
    assert!(agents(&found, "machado").is_empty());
}

#[test]
fn authorities_stored_before_the_index_are_queued_once_by_its_migration() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    // As a database migrated before item 63: no reindex effects, no triggers.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let triggers: Vec<String> = connection
        .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND name GLOB 'authority_index_*'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(triggers.len(), 22);
    for trigger in &triggers {
        connection
            .execute_batch(&format!("DROP TRIGGER {trigger};"))
            .unwrap();
    }
    connection
        .execute_batch(
            "DELETE FROM effect_outbox WHERE kind = 'authorities.reindex_authority';
             DROP TABLE authority_changes;",
        )
        .unwrap();
    let index = Arc::new(TantivyAuthorities::in_memory().unwrap());
    assert!(agents(&suggestions(&store, &index), "assis").is_empty());
    connection
        .execute_batch(include_str!("../../elzevir-store/src/authority_index.sql"))
        .unwrap();
    let queued: i64 = connection
        .query_row(
            "SELECT count(*) FROM effect_outbox WHERE kind = 'authorities.reindex_authority'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    // Four agents and the one controlled subject; the uncontrolled term stays out.
    assert_eq!(queued, 5);
    let found = suggestions(&store, &index);
    assert_eq!(
        agents(&found, "assis"),
        owned(&[("Assis, Machado de, 1839-1908", 2)])
    );
    assert_eq!(subjects(&found, "hortas"), ["Hortas urbanas"]);
}

fn listed(list: &AuthorityList) -> Vec<(String, Vec<String>, u64)> {
    list.rows
        .iter()
        .map(|row: &ListedAuthority| (row.heading.clone(), row.variants.clone(), row.works))
        .collect()
}

fn look_up(
    found: &impl AuthorityLookup,
    class: Option<AuthorityClass>,
    text: &str,
    page: usize,
) -> AuthorityList {
    found
        .look_up(class, text, NonZeroUsize::new(page).unwrap())
        .unwrap()
}

/// The top bar's list (authorities.md, items 35 to 38): three letters find the headings
/// that begin with them and the authorities with a variant form that does, which the row
/// shows; accents are ignored either way.
#[test]
fn the_list_finds_headings_and_variant_forms_by_their_start() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    add(&store, "Notas", vec![person("Ribeiro, Lia")], Vec::new());
    let (from, from_version) = agent(&store, "Ribeyro, Lía");
    let (into, into_version) = agent(&store, "Ribeiro, Lia");
    submit(
        &store,
        CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents { from, into },
            from_version,
            into_version,
        })),
    );
    let index = Arc::new(TantivyAuthorities::in_memory().unwrap());
    let found = suggestions(&store, &index);
    let list = look_up(&found, None, "rib", 1);
    assert_eq!(list.class, AuthorityClass::Agent);
    assert_eq!((list.agents, list.subjects), (1, 0));
    assert_eq!(listed(&list), [("Ribeiro, Lia".to_owned(), vec![], 2)]);
    // Only the variant form holds "ribey": it is shown, with or without the accent.
    for text in ["ribey", "RIBEY lía", "ribey lia"] {
        assert_eq!(
            listed(&look_up(&found, None, text, 1)),
            [(
                "Ribeiro, Lia".to_owned(),
                vec!["Ribeyro, Lía".to_owned()],
                2
            )],
            "{text}"
        );
    }
    // An authority without variant forms is found by its heading alone.
    assert_eq!(
        listed(&look_up(&found, None, "lim", 1)),
        [("Lima, Ana".to_owned(), vec![], 1)]
    );
    // Only subjects found: the list opens on them; uncontrolled terms are not there.
    let list = look_up(&found, None, "hort", 1);
    assert_eq!(list.class, AuthorityClass::Subject);
    assert_eq!((list.agents, list.subjects), (0, 1));
    assert_eq!(listed(&list), [("Hortas urbanas".to_owned(), vec![], 1)]);
    let agents = look_up(&found, Some(AuthorityClass::Agent), "hort", 1);
    assert!(agents.rows.is_empty());
    assert_eq!(agents.total(), 0);
    assert!(look_up(&found, None, "", 1).rows.is_empty());
}

/// Many matches come in pages of 25 with the true count, and a page past the last is empty
/// with the count still there (item 37).
#[test]
fn many_matches_are_paged_with_their_total() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let names: Vec<NewContribution> = (0..30)
        .map(|n| person(&format!("Moura, Autor {n:02}")))
        .collect();
    add(&store, "Antologia", names, Vec::new());
    let index = Arc::new(TantivyAuthorities::in_memory().unwrap());
    let found = suggestions(&store, &index);
    let first = look_up(&found, None, "mou", 1);
    assert_eq!((first.rows.len(), first.agents), (25, 30));
    let second = look_up(&found, None, "mou", 2);
    assert_eq!((second.rows.len(), second.agents), (5, 30));
    let mut every: Vec<String> = first
        .rows
        .iter()
        .chain(&second.rows)
        .map(|row| row.heading.clone())
        .collect();
    every.sort();
    every.dedup();
    assert_eq!(every.len(), 30);
    let past = look_up(&found, None, "mou", 3);
    assert_eq!((past.rows.len(), past.agents), (0, 30));
}

/// If the index cannot be read, the list says so rather than listing nothing (item 40).
#[test]
fn a_failing_index_fails_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);
    let found = IndexedSuggestions {
        index: Arc::new(Broken),
        rows: Arc::clone(&store),
    };
    assert!(found.look_up(None, "assis", NonZeroUsize::MIN).is_err());
}
