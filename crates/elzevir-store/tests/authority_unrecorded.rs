// SPDX-License-Identifier: GPL-3.0-or-later
//! The headings Works use that no authority record names, on the real store
//! (docs/specs/catalog/authority-merge.md, items 50 and 51). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_unrecorded::{ROWS_PER_PAGE, UnrecordedCount};
use elzevir_app::catalog::{
    CatalogCommand, NewContribution, NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::authority::koha::{
    KohaAuthorityBatch, KohaAuthorityRow, koha_authorities,
};
use elzevir_domain::catalog::{AgentKind, SubjectKind};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn submit(store: &ElzevirStore, command: WriteCommand) {
    store.submit(command).unwrap().wait().unwrap();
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

/// Adds a Work by `author` about `subjects`.
fn add(store: &ElzevirStore, author: &str, subjects: Vec<NewSubject>) {
    let record = NewRecord {
        work_title: "Quintal".to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: vec![NewContribution {
            kind: AgentKind::Person,
            heading: author.to_owned(),
            role: Some("aut".to_owned()),
            role_term: None,
            primary: true,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }],
        subjects,
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: "Quintal".to_owned(),
            ..NewInstance::default()
        },
    };
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
    );
}

/// An authority record for a person, as the switch from Koha writes it.
fn record_person(store: &ElzevirStore, authid: u64, heading: &str) {
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <record xmlns=\"http://www.loc.gov/MARC21/slim\">\
         <leader>00000nz  a2200000n  4500</leader>\
         <controlfield tag=\"001\">{authid}</controlfield>\
         <datafield tag=\"100\" ind1=\"1\" ind2=\" \">\
         <subfield code=\"a\">{heading}</subfield></datafield></record>"
    );
    let row = KohaAuthorityRow {
        authid,
        xml: Some(xml.into_bytes()),
    };
    let plan = koha_authorities(&[row], Some("XX-Lib"));
    assert!(plan.left.is_empty());
    submit(
        store,
        WriteCommand::MigrateKohaAuthorities(Box::new(KohaAuthorityBatch::Records {
            origin: "koha".into(),
            units: plan.units,
        })),
    );
}

fn headings(store: &ElzevirStore, page: usize) -> Vec<(String, u64)> {
    store
        .unrecorded(page)
        .unwrap()
        .into_iter()
        .map(|row| (row.heading, row.works))
        .collect()
}

#[test]
fn used_headings_without_a_record_are_listed_once_the_library_has_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    add(
        &store,
        "Ribeiro, Lia",
        vec![topic("Hortas", false), topic("quintais", true)],
    );
    // Without records nothing is pending.
    assert_eq!(
        store.unrecorded_count().unwrap(),
        UnrecordedCount::default()
    );

    // A record whose heading no Work uses: the library now keeps an authority file. An
    // uncontrolled term and the record's own agent and subject stay out.
    record_person(&store, 4, "Nogueira, Iara");
    add(&store, "Botelho, Ana", vec![topic("Hortas", false)]);
    let count = store.unrecorded_count().unwrap();
    assert_eq!((count.records, count.headings), (1, 3));
    assert_eq!(
        headings(&store, 1),
        [
            ("Hortas".to_owned(), 2),
            ("Botelho, Ana".to_owned(), 1),
            ("Ribeiro, Lia".to_owned(), 1),
        ]
    );

    // The count is that of the rows of every page.
    let many: Vec<NewSubject> = (0..ROWS_PER_PAGE)
        .map(|n| topic(&format!("Tema {n:03}"), false))
        .collect();
    add(&store, "Ribeiro, Lia", many);
    let count = store.unrecorded_count().unwrap();
    assert_eq!((count.headings, count.pages()), (103, 2));
    let (first, second) = (headings(&store, 1), headings(&store, 2));
    assert_eq!((first.len(), second.len()), (ROWS_PER_PAGE, 3));
    assert_eq!(
        first.first(),
        Some(&("Hortas".to_owned(), 2)),
        "the most used first"
    );
    assert_eq!(second.last(), Some(&("Tema 099".to_owned(), 1)));
    assert!(headings(&store, 3).is_empty());
}
