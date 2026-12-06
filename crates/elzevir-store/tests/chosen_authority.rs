// SPDX-License-Identifier: GPL-3.0-or-later
//! The authority component: suggestions that tell homonyms apart, and the chosen Agent or
//! Subject linked as it is, and the record approved from an authority source
//! (docs/specs/catalog/editing.md, items 42, 43 and 54).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    AuthorityLink, ClassChoice, NewContribution, NewSubject, WorkChange, WorkUpdate,
};
use elzevir_app::creating::new_record;
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::StaffId;
use elzevir_app::suggestions::{AuthoritySuggestions, link_sources};
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, SubjectId, SubjectKind, WorkId,
};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const CATALOGUER: StaffId = StaffId(7);

fn data(tag: [u8; 3], pairs: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: pairs
            .iter()
            .map(|&(code, value)| Subfield {
                code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A record by "Silva, Ana" with these links, about "Contos" in `lcsh`.
fn record(title: &str, links: &[&str]) -> Vec<u8> {
    let mut author = vec![(b'a', "Silva, Ana")];
    author.extend(links.iter().map(|link| (b'0', *link)));
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            data(*b"100", &author),
            data(*b"245", &[(b'a', title)]),
            Field::Data {
                tag: Tag::new(*b"650"),
                indicators: *b" 0",
                subfields: vec![Subfield {
                    code: b'a',
                    value: b"Contos".to_vec(),
                }],
            },
        ],
    };
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    bytes
}

/// Three "Silva, Ana": linked to LC in two Works, to VIAF in one, and local in one.
fn homonyms() -> (tempfile::TempDir, ElzevirStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut bytes = Vec::new();
    bytes.extend(record("Um", &["(DLC)n  2001000001"]));
    bytes.extend(record("Dois", &["(DLC)n  2001000001"]));
    bytes.extend(record("Três", &["http://viaf.org/viaf/9"]));
    bytes.extend(record("Quatro", &[]));
    let report = import_marc21(bytes.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 4);
    (dir, store)
}

fn agent_of(store: &ElzevirStore, work: i64) -> i64 {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT agent_id FROM contributions WHERE work_id = ?1 AND position = 0",
                [work],
                |row| row.get(0),
            )
        })
        .unwrap()
}

fn subject_of(store: &ElzevirStore, work: i64) -> i64 {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT subject_id FROM work_subjects WHERE work_id = ?1 AND position = 0",
                [work],
                |row| row.get(0),
            )
        })
        .unwrap()
}

fn silva(authority: Option<AgentId>, heading: &str) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: None,
        role_term: None,
        primary: true,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority,
    }
}

/// A new family typed on screen with this contribution and subject; its Work.
fn create(store: &ElzevirStore, contribution: NewContribution, subject: NewSubject) -> i64 {
    let record = new_record(
        vec![
            WorkChange::Title("Cinco".to_owned()),
            WorkChange::Classes(vec![ClassChoice {
                class: "Text".to_owned(),
            }]),
            WorkChange::Contributions(vec![contribution]),
            WorkChange::Subjects(vec![subject]),
        ],
        Vec::new(),
    )
    .unwrap();
    let output = store
        .apply(CATALOGUER, Edit::NewRecord(Box::new(record)))
        .unwrap();
    // A new family answers with its record.
    let work = match output {
        elzevir_app::catalog::CatalogOutput::Record { work, .. } => Some(work.0),
        _ => None,
    };
    work.unwrap()
}

fn contos(authority: Option<SubjectId>, thesaurus: Option<&str>) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: "Contos".to_owned(),
        thesaurus: thesaurus.map(str::to_owned),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority,
    }
}

#[test]
fn homonyms_are_suggested_apart_with_their_source_and_works() {
    let (_dir, store) = homonyms();
    let found = store.agents("silva", 10).unwrap();
    let seen: Vec<(Vec<String>, u64)> = found
        .iter()
        .map(|agent| (link_sources(&agent.links), agent.works))
        .collect();
    // The one in most Works first; the local heading has no source.
    assert_eq!(
        seen,
        [
            (vec!["LC".to_owned()], 2),
            (vec!["VIAF".to_owned()], 1),
            (Vec::new(), 1),
        ]
    );
    assert!(found.iter().all(|agent| agent.heading == "Silva, Ana"));
    let subjects = store.subjects("cont", 10).unwrap();
    assert_eq!(subjects.len(), 1);
    assert_eq!(subjects[0].works, 4);
    assert_eq!(subjects[0].thesaurus.as_deref(), Some("lcsh"));
}

#[test]
fn the_chosen_homonym_is_linked_and_a_name_typed_over_is_not() {
    let (_dir, store) = homonyms();
    let viaf = AgentId(agent_of(&store, 3));
    let local = agent_of(&store, 4);
    assert_ne!(viaf.0, local);

    // Chosen from the list: that very Agent, though it is linked and the row is not.
    let chosen = create(&store, silva(Some(viaf), "Silva, Ana"), contos(None, None));
    assert_eq!(agent_of(&store, chosen), viaf.0);
    // Typed without choosing: the local heading, as before.
    let typed = create(&store, silva(None, "Silva, Ana"), contos(None, None));
    assert_eq!(agent_of(&store, typed), local);
    // Chosen, then typed over: a new heading, not the chosen Agent.
    let over = create(
        &store,
        silva(Some(viaf), "Silva, Ana M."),
        contos(None, None),
    );
    assert!(![viaf.0, local].contains(&agent_of(&store, over)));
    // Chosen, then another kind: another entity.
    let mut family = silva(Some(viaf), "Silva, Ana");
    family.kind = AgentKind::Family;
    let other = create(&store, family, contos(None, None));
    assert_ne!(agent_of(&store, other), viaf.0);
    // An Agent that does not exist is no choice.
    let gone = create(
        &store,
        silva(Some(AgentId(99_999)), "Silva, Ana"),
        contos(None, None),
    );
    assert_eq!(agent_of(&store, gone), local);
}

#[test]
fn the_chosen_subject_needs_its_thesaurus() {
    let (_dir, store) = homonyms();
    let lcsh = SubjectId(subject_of(&store, 1));
    let same = create(
        &store,
        silva(None, "Silva, Ana"),
        contos(Some(lcsh), Some("lcsh")),
    );
    assert_eq!(subject_of(&store, same), lcsh.0);
    let other = create(&store, silva(None, "Silva, Ana"), contos(Some(lcsh), None));
    assert_ne!(subject_of(&store, other), lcsh.0);
}

#[test]
fn an_edit_relinks_a_row_to_the_chosen_homonym() {
    let (_dir, store) = homonyms();
    let lc = AgentId(agent_of(&store, 1));
    let version: i64 = store
        .readers()
        .read(|c| {
            c.query_row("SELECT row_version FROM works WHERE id = 4", [], |row| {
                row.get(0)
            })
        })
        .unwrap();
    // Work 4 has the local "Silva, Ana": the same heading, chosen as the LC one.
    let edit = Edit::Work(WorkUpdate {
        work: WorkId(4),
        row_version: version,
        changes: vec![WorkChange::Contributions(vec![silva(
            Some(lc),
            "Silva, Ana",
        )])],
    });
    store.apply(CATALOGUER, edit).unwrap();
    assert_eq!(agent_of(&store, 4), lc.0);
    assert_eq!(store.agents("silva", 10).unwrap()[0].works, 3);
}

#[test]
fn typed_subdivisions_of_topics_are_the_imported_subject_and_others_are_not() {
    let (_dir, store) = homonyms();
    let with = |subdivisions: Vec<SubjectKind>| NewSubject {
        heading: "Contos -- Brasil".to_owned(),
        subdivisions,
        ..contos(None, None)
    };
    // The form sends the kind of every piece; topics only are stored as no kinds.
    let topics = create(
        &store,
        silva(None, "Silva, Ana"),
        with(vec![SubjectKind::Topic]),
    );
    let plain = create(&store, silva(None, "Silva, Ana"), with(Vec::new()));
    assert_eq!(subject_of(&store, topics), subject_of(&store, plain));
    let place = create(
        &store,
        silva(None, "Silva, Ana"),
        with(vec![SubjectKind::Place]),
    );
    assert_ne!(subject_of(&store, place), subject_of(&store, plain));
    let column: String = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT subdivisions FROM subjects WHERE id = ?1",
                [subject_of(&store, place)],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(column, "2");

    // A place made a topic again on screen is a topic: the stored kind does not return.
    let version: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT row_version FROM works WHERE id = ?1",
                [place],
                |row| row.get(0),
            )
        })
        .unwrap();
    let edit = Edit::Work(WorkUpdate {
        work: WorkId(place),
        row_version: version,
        changes: vec![WorkChange::Subjects(vec![with(vec![SubjectKind::Topic])])],
    });
    store.apply(CATALOGUER, edit).unwrap();
    assert_eq!(subject_of(&store, place), subject_of(&store, plain));
    // A suggestion says the kinds of the last subdivisions.
    let found = store.subjects("Contos --", 10).unwrap();
    assert!(
        found
            .iter()
            .any(|subject| subject.subdivisions == [SubjectKind::Place])
    );
}

/// The control number of a record approved from an authority source.
fn approved(value: &str) -> Vec<AuthorityLink> {
    vec![AuthorityLink {
        kind: AuthorityLinkKind::AuthorityRecord,
        value: value.to_owned(),
    }]
}

#[test]
fn a_record_approved_twice_is_one_agent_and_one_subject() {
    let (_dir, store) = homonyms();
    let portinari = |links: Vec<AuthorityLink>| NewContribution {
        identifiers: links,
        ..silva(None, "Portinari, Candido, 1903-1962")
    };
    let pinturas = |links: Vec<AuthorityLink>| NewSubject {
        heading: "Pintura brasileira".to_owned(),
        identifiers: links,
        ..contos(None, None)
    };
    let number = "(XX-Ex)n  00000003";
    let first = create(
        &store,
        portinari(approved(number)),
        pinturas(approved("sh 1")),
    );
    let second = create(
        &store,
        portinari(approved(number)),
        pinturas(approved("sh 1")),
    );
    assert_eq!(agent_of(&store, first), agent_of(&store, second));
    assert_eq!(subject_of(&store, first), subject_of(&store, second));
    // The same name typed without approving is the local heading, another entity.
    let typed = create(&store, portinari(Vec::new()), pinturas(Vec::new()));
    assert_ne!(agent_of(&store, typed), agent_of(&store, first));
    assert_ne!(subject_of(&store, typed), subject_of(&store, first));
    // The suggestion shows the number it was approved with.
    let found = store.agents("portinari", 10).unwrap();
    let linked = found
        .iter()
        .find(|agent| agent.id.0 == agent_of(&store, first))
        .unwrap();
    assert_eq!(linked.links, approved(number));
    assert_eq!(linked.works, 2);
}

#[test]
fn a_stored_row_sent_back_without_links_keeps_them() {
    let (_dir, store) = homonyms();
    let lc = agent_of(&store, 1);
    let version: i64 = store
        .readers()
        .read(|c| {
            c.query_row("SELECT row_version FROM works WHERE id = 1", [], |row| {
                row.get(0)
            })
        })
        .unwrap();
    // The form never sends the stored links back: the row is the same linked Agent.
    let edit = Edit::Work(WorkUpdate {
        work: WorkId(1),
        row_version: version,
        changes: vec![WorkChange::Contributions(vec![silva(None, "Silva, Ana")])],
    });
    store.apply(CATALOGUER, edit).unwrap();
    assert_eq!(agent_of(&store, 1), lc);
}
