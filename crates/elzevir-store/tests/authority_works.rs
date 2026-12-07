// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works of an authority on the real store (docs/specs/catalog/authorities.md, items
//! 28 to 32). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_works::MAX_SHOWN_WORKS;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, NewContribution, NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn person(heading: &str, role: &str, primary: bool) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some(role.to_owned()),
        role_term: None,
        primary,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn topic(heading: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: Some("lcsh".to_owned()),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn add(
    store: &ElzevirStore,
    title: &str,
    date: Option<&str>,
    contributions: Vec<NewContribution>,
    subjects: Vec<NewSubject>,
) {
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
            date: date.map(str::to_owned),
            ..NewInstance::default()
        },
    };
    match store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap()
    {
        WriteOutput::Catalog(CatalogOutput::Record { .. }) => {}
        other => panic!("{other:?}"),
    }
}

fn id(store: &ElzevirStore, sql: &str, heading: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [heading], |row| row.get(0)))
        .unwrap()
}

#[test]
fn an_agent_s_works_come_by_title_with_their_date_and_roles() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(
        &store,
        "Versos da vila",
        Some("1999"),
        vec![person("Ribeyro, Lia", "ill", false)],
        vec![topic("Hortas urbanas")],
    );
    add(
        &store,
        "Contos da serra",
        None,
        vec![person("Ribeyro, Lia", "aut", true)],
        vec![topic("Hortas urbanas")],
    );
    add(
        &store,
        "Atlas do rio",
        Some("2004"),
        vec![person("Fontes, Caio", "aut", true)],
        Vec::new(),
    );
    let lia = AgentId(id(
        &store,
        "SELECT id FROM agents WHERE heading = ?1",
        "Ribeyro, Lia",
    ));
    let read = store
        .works_of(LinkedAuthority::Agent(lia))
        .unwrap()
        .unwrap();
    assert_eq!(read.heading, "Ribeyro, Lia");
    assert_eq!(read.total, 2);
    let shown: Vec<_> = read
        .works
        .iter()
        .map(|work| {
            (
                work.work.title.as_str(),
                work.date.as_deref(),
                work.work.main,
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("Contos da serra", None, true),
            ("Versos da vila", Some("1999"), false),
        ]
    );
    assert!(read.works.iter().all(|work| work.hub.is_none()));
    assert_eq!(read.works[0].work.instances, 1);

    let hortas = SubjectId(id(
        &store,
        "SELECT id FROM subjects WHERE heading = ?1",
        "Hortas urbanas",
    ));
    let subject = store
        .works_of(LinkedAuthority::Subject(hortas))
        .unwrap()
        .unwrap();
    assert_eq!(subject.total, 2);
    assert!(subject.works.iter().all(|work| work.work.roles.is_empty()));
    assert!(
        store
            .works_of(LinkedAuthority::Agent(AgentId(999)))
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_dialog_lists_fifty_works_and_counts_them_all() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    for number in 0..52 {
        add(
            &store,
            &format!("Volume {number:02}"),
            None,
            vec![person("Fontes, Caio", "aut", true)],
            Vec::new(),
        );
    }
    let caio = AgentId(id(
        &store,
        "SELECT id FROM agents WHERE heading = ?1",
        "Fontes, Caio",
    ));
    let read = store
        .works_of(LinkedAuthority::Agent(caio))
        .unwrap()
        .unwrap();
    assert_eq!(read.total, 52);
    assert_eq!(read.works.len(), MAX_SHOWN_WORKS);
    assert_eq!(read.works[0].work.title, "Volume 00");
    assert_eq!(read.works[49].work.title, "Volume 49");
}
