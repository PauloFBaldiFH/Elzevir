// SPDX-License-Identifier: GPL-3.0-or-later
//! A record with a uniform title joins the Hub of that title and main entry, or creates
//! it (docs/specs/catalog/marc21-mapping.md, §1.2).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, HubLink, NewContribution, NewInstance, NewRecord,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_domain::catalog::{AgentKind, WorkId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::{OptionalExtension, params};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn record(title: &str, uniform: Option<&str>, author: Option<&str>) -> NewRecord {
    NewRecord {
        work_title: uniform.unwrap_or(title).to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: uniform.map(|uniform| HubLink::Titled(uniform.to_owned())),
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: author
            .map(|heading| NewContribution {
                kind: AgentKind::Person,
                heading: heading.to_owned(),
                role: None,
                primary: true,
                name_parts: Vec::new(),
                role_term: None,
                identifiers: Vec::new(),
                authority: None,
            })
            .into_iter()
            .collect(),
        subjects: Vec::new(),
        items: elzevir_app::catalog::RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    }
}

fn add(store: &ElzevirStore, record: NewRecord) -> WorkId {
    let command = WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record)));
    match store.submit(command).unwrap().wait() {
        Ok(WriteOutput::Catalog(CatalogOutput::Record { work, .. })) => work,
        other => panic!("unexpected {other:?}"),
    }
}

/// The Hub of a Work and that Hub's title.
fn hub_of(store: &ElzevirStore, work: WorkId) -> Option<(i64, String)> {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT hubs.id, hubs.title FROM works JOIN hubs ON hubs.id = works.hub_id
                 WHERE works.id = ?1",
                params![work.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
        })
        .unwrap()
}

fn hubs(store: &ElzevirStore) -> i64 {
    store
        .readers()
        .read(|c| c.query_row("SELECT count(*) FROM hubs", [], |row| row.get(0)))
        .unwrap()
}

const AUTHOR: &str = "Sheldon, Sidney, 1917-2007";

#[test]
fn two_translations_of_one_work_by_one_author_share_its_hub() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let portuguese = add(
        &store,
        record(
            "A senhora do jogo",
            Some("Mistress of the game"),
            Some(AUTHOR),
        ),
    );
    // Case and final punctuation do not part them: the Hub is found by its sort key.
    let spanish = add(
        &store,
        record(
            "La dueña del juego",
            Some("Mistress of the Game."),
            Some(AUTHOR),
        ),
    );
    let (hub, title) = hub_of(&store, portuguese).unwrap();
    assert_eq!(title, "Mistress of the game");
    assert_eq!(hub_of(&store, spanish).map(|(id, _)| id), Some(hub));
    assert_eq!(hubs(&store), 1);
}

#[test]
fn the_same_uniform_title_by_another_author_is_another_hub() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let one = add(
        &store,
        record("Poemas", Some("Poems"), Some("Poe, Edgar Allan")),
    );
    let other = add(
        &store,
        record("Poemas", Some("Poems"), Some("Dickinson, Emily")),
    );
    assert_ne!(
        hub_of(&store, one).map(|(id, _)| id),
        hub_of(&store, other).map(|(id, _)| id)
    );
    assert_eq!(hubs(&store), 2);
}

#[test]
fn a_uniform_title_main_entry_joins_the_hub_of_works_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let first = add(&store, record("Bíblia sagrada", Some("Bible"), None));
    let second = add(&store, record("La Sainte Bible", Some("Bible"), None));
    // A Work with an author does not join the Hub of a title alone.
    let authored = add(&store, record("Bible stories", Some("Bible"), Some(AUTHOR)));
    let hub = hub_of(&store, first).map(|(id, _)| id);
    assert_eq!(hub_of(&store, second).map(|(id, _)| id), hub);
    assert_ne!(hub_of(&store, authored).map(|(id, _)| id), hub);
}

#[test]
fn a_record_without_a_uniform_title_has_no_hub() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let work = add(
        &store,
        record("Dom Casmurro", None, Some("Assis, Machado de")),
    );
    assert_eq!(hub_of(&store, work), None);
    assert_eq!(hubs(&store), 0);
}
