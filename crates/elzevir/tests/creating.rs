// SPDX-License-Identifier: GPL-3.0-or-later
//! A record created from the staff screen exports valid MARC and is found by the search
//! and as a possible duplicate (docs/specs/catalog/record-creation.md, the done criterion
//! of task 2.6, and items 29 to 32).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::catalog::{
    CatalogOutput, CatalogRefusal, ClassChoice, InstanceChange, NewContribution, NewIdentifier,
    NewInstanceOfWork, NewRecord, WorkChange,
};
use elzevir_app::creating::{new_instance, new_record};
use elzevir_app::duplicates::{Creating, Likeness, Sources, candidates};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{AgentKind, IdentifierKind, InstanceId, WorkId};
use elzevir_marc::{Limits, MarcReader};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;

use common::imported;

const CATALOGUER: StaffId = StaffId(7);

fn create(store: &ElzevirStore, edit: Edit) -> CatalogOutput {
    store.apply(CATALOGUER, edit).unwrap()
}

/// Tag and text of each field of one exported ISO 2709 record.
fn exported_fields(store: &ElzevirStore, instance: InstanceId) -> Vec<(String, String)> {
    let bytes = export_record(store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let record = reader.next_record().unwrap().unwrap();
    let fields = record
        .fields()
        .map(|field| {
            (
                field.tag().to_string(),
                String::from_utf8_lossy(field.raw()).into_owned(),
            )
        })
        .collect();
    assert!(reader.next_record().is_none(), "one record per export");
    fields
}

fn text_of(fields: &[(String, String)], tag: &str) -> String {
    fields
        .iter()
        .filter(|field| field.0 == tag)
        .map(|field| field.1.as_str())
        .collect()
}

#[test]
fn a_family_and_an_instance_created_on_screen_export_and_are_found() {
    let (_dir, store) = imported();
    let record = new_record(
        vec![
            WorkChange::Title("Esaú e Jacó".to_owned()),
            WorkChange::Classes(
                ["Text", "Monograph"]
                    .map(|class| ClassChoice {
                        class: class.to_owned(),
                    })
                    .to_vec(),
            ),
            WorkChange::Languages(vec!["por".to_owned()]),
            WorkChange::Contributions(vec![NewContribution {
                kind: AgentKind::Person,
                heading: "Assis, Machado de, 1839-1908".to_owned(),
                role: Some("aut".to_owned()),
                primary: true,
                name_parts: Vec::new(),
                role_term: None,
                identifiers: Vec::new(),
                authority: None,
            }]),
        ],
        vec![
            InstanceChange::Publisher(Some("Garnier".to_owned())),
            InstanceChange::Date(Some("1904".to_owned())),
            InstanceChange::Identifiers(vec![NewIdentifier {
                kind: IdentifierKind::Isbn,
                value: "978-85-359-1066-7".to_owned(),
                qualifier: None,
            }]),
        ],
    )
    .unwrap();
    let CatalogOutput::Record { work, instance, .. } =
        create(&store, Edit::NewRecord(Box::new(record)))
    else {
        panic!("a new family answers with its record")
    };
    let second = new_instance(vec![
        InstanceChange::Title("Esaú e Jacó".to_owned()),
        InstanceChange::Edition(Some("2. ed.".to_owned())),
        InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: "85-7139-058-4".to_owned(),
            qualifier: None,
        }]),
    ])
    .unwrap();
    let CatalogOutput::InstanceAdded {
        work: of,
        instance: added,
    } = create(
        &store,
        Edit::NewInstance(Box::new(NewInstanceOfWork {
            work,
            instance: second,
            source: None,
        })),
    )
    else {
        panic!("a new Instance answers with its id")
    };
    assert_eq!(of, work);
    // The new Instance's ISBN is a match key, as on import.
    let keys: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM match_keys WHERE instance_id = ?1",
                [added.0],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(keys, 1);

    // Valid MARC: it parses, and the mapped fields are there.
    let first = exported_fields(&store, instance);
    assert!(text_of(&first, "245").contains("Esaú e Jacó"));
    assert!(text_of(&first, "100").contains("Assis, Machado de"));
    assert!(text_of(&first, "020").contains("9788535910667"));
    let other = exported_fields(&store, added);
    assert!(text_of(&other, "250").contains("2. ed."));
    assert!(text_of(&other, "100").contains("Assis, Machado de"));

    // Both are queued for the index and found once it runs.
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    let found: Vec<InstanceId> = index
        .search(&SearchQuery::words("esau jaco"), SearchScope::Staff, 0, 10)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance)
        .collect();
    assert!(
        found.contains(&instance) && found.contains(&added),
        "{found:?}"
    );

    found_as_duplicates(&store, &index, work, added);
}

/// A new family is checked against the records created (record-creation.md, items 29
/// to 32).
fn found_as_duplicates(
    store: &ElzevirStore,
    index: &TantivyIndex,
    work: WorkId,
    added: InstanceId,
) {
    let sources = Sources {
        listing: store,
        index,
        catalog: store,
        lone: None,
    };
    let check = |title: &str, author: &str, isbn: Option<&str>| {
        let record = family_of(title, author, isbn);
        candidates(sources, Creating::Family(&record)).unwrap()
    };
    // Same title proper and surname: the Work once, though it has two Instances.
    let same = check("Esaú e Jacó : romance", "Assis, Machado de", None);
    let of_work: Vec<_> = same.iter().filter(|c| c.work.id == work).collect();
    assert_eq!(of_work.len(), 1, "the Work once: {same:?}");
    let one = of_work.first().unwrap();
    assert_eq!(one.likeness, Likeness::SameTitleAndAuthor);
    // The ISBN-10 of the second Instance, under any title. The fixture already had it on
    // an older Instance: the oldest holder is the one named.
    let isbn = check("Memorial de Aires", "Silva, Ana", Some("8571390584"));
    let oldest: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT min(instance_id) FROM match_keys WHERE key = '9788571390584'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert!(oldest < added.0);
    assert_eq!(isbn.len(), 1, "one holder: {isbn:?}");
    let holder = isbn.first().unwrap();
    assert_eq!(holder.instance, Some(InstanceId(oldest)));
    assert_eq!(
        holder.likeness,
        Likeness::SameIsbn("9788571390584".to_owned())
    );
    // Another author is another Work.
    let other = check("Esaú e Jacó", "Silva, Ana", None);
    assert!(other.iter().all(|c| c.work.id != work), "{other:?}");
}

/// A new family with one author, and an ISBN when given.
fn family_of(title: &str, author: &str, isbn: Option<&str>) -> NewRecord {
    let identifiers = isbn.map_or_else(Vec::new, |isbn| {
        vec![InstanceChange::Identifiers(vec![NewIdentifier {
            kind: IdentifierKind::Isbn,
            value: isbn.to_owned(),
            qualifier: None,
        }])]
    });
    new_record(
        vec![
            WorkChange::Title(title.to_owned()),
            WorkChange::Classes(vec![ClassChoice {
                class: "Text".to_owned(),
            }]),
            WorkChange::Contributions(vec![NewContribution {
                kind: AgentKind::Person,
                heading: author.to_owned(),
                role: None,
                primary: true,
                name_parts: Vec::new(),
                role_term: None,
                identifiers: Vec::new(),
                authority: None,
            }]),
        ],
        identifiers,
    )
    .unwrap()
}

#[test]
fn an_instance_of_an_unknown_work_is_refused() {
    let (_dir, store) = imported();
    let instance = new_instance(vec![InstanceChange::Title("Sem Obra".to_owned())]).unwrap();
    let refused = store.apply(
        CATALOGUER,
        Edit::NewInstance(Box::new(NewInstanceOfWork {
            work: WorkId(999_999),
            instance,
            source: None,
        })),
    );
    assert_eq!(
        refused,
        Err(EditFailed::Refused(CatalogRefusal::UnknownWork(WorkId(
            999_999
        ))))
    );
}
