// SPDX-License-Identifier: GPL-3.0-or-later
//! Linking catalog headings to independent authority records, on the real store
//! (docs/specs/catalog/authority-merge.md, items 29 to 34). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_linking::{HeadingLink, RecordLinking, plan};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, NewContribution, NewInstance, NewRecord,
    NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(WriteCommand::Catalog(command)).unwrap().wait()
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

fn subject_entry(heading: &str, uncontrolled: bool) -> NewSubject {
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

/// Adds a Work naming `agent` and `subjects`.
fn add(store: &ElzevirStore, title: &str, agent: &str, subjects: Vec<NewSubject>) {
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
        contributions: vec![NewContribution {
            kind: AgentKind::Person,
            heading: agent.to_owned(),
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
            title: title.to_owned(),
            ..NewInstance::default()
        },
    };
    submit(store, CatalogCommand::AddRecord(Box::new(record))).unwrap();
}

fn raw(dir: &tempfile::TempDir) -> rusqlite::Connection {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    connection
}

/// An independent authority record, written as the authority import writes it
/// (universal-import-v4.md): its own agent (with the subject projection) or subject, under
/// an identity no catalog heading has, and its variant forms. Returns the authority.
fn give_record(
    dir: &tempfile::TempDir,
    external: &str,
    agent: Option<&str>,
    subject: (u8, &str),
    variants: &[&str],
) -> LinkedAuthority {
    let c = raw(dir);
    c.execute(
        "INSERT INTO subjects (kind, heading, identity) VALUES (?1, ?2, ?3)",
        rusqlite::params![subject.0, subject.1, external],
    )
    .unwrap();
    let subject_id = c.last_insert_rowid();
    let agent_id = agent.map(|heading| {
        c.execute(
            "INSERT INTO agents (kind, heading, identity) VALUES (1, ?1, ?2)",
            rusqlite::params![heading, external],
        )
        .unwrap();
        c.last_insert_rowid()
    });
    c.execute(
        "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                      projection, subject_version, agent_version)
         VALUES ('marc21', 'FICTIONAL', ?1, ?2, ?3, '{}', 1, 1)",
        rusqlite::params![external, subject_id, agent_id],
    )
    .unwrap();
    let node = c.last_insert_rowid();
    for (position, heading) in variants.iter().enumerate() {
        c.execute(
            "INSERT INTO authority_variants (node_id, position, kind, heading, form)
             VALUES (?1, ?2, 1, ?3, '{}')",
            rusqlite::params![node, i64::try_from(position).unwrap(), heading],
        )
        .unwrap();
    }
    agent_id.map_or(LinkedAuthority::Subject(SubjectId(subject_id)), |id| {
        LinkedAuthority::Agent(AgentId(id))
    })
}

fn catalog_agent(store: &ElzevirStore, heading: &str) -> LinkedAuthority {
    let id: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM agents WHERE heading = ?1 AND identity = ''",
                [heading],
                |row| row.get(0),
            )
        })
        .unwrap();
    LinkedAuthority::Agent(AgentId(id))
}

fn count(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

/// A small catalog: two spellings of a person a record names, a topic a record names by a
/// variant, a name two records share, and an uncontrolled term.
fn catalog(dir: &tempfile::TempDir, store: &ElzevirStore) -> (LinkedAuthority, LinkedAuthority) {
    add(
        store,
        "Cadernos de exemplo",
        "Ribeyro, Lia",
        vec![subject_entry("Hortas", false)],
    );
    add(
        store,
        "Notas de exemplo",
        "Ribeiro, Lia, 1950-",
        vec![subject_entry("hortas", true)],
    );
    add(store, "Folhas de exemplo", "Silva, José", Vec::new());
    let lia = give_record(
        dir,
        "n1",
        Some("Ribeiro, Lia, 1950-"),
        (3, "Ribeiro, Lia, 1950-"),
        &["Ribeyro, Lia"],
    );
    let horticultura = give_record(dir, "s1", None, (1, "Horticultura"), &["Hortas"]);
    give_record(
        dir,
        "n2",
        Some("Silva, José, 1900-1970"),
        (3, "Silva, José, 1900-1970"),
        &["Silva, José"],
    );
    give_record(
        dir,
        "n3",
        Some("Silva, José, 1950-"),
        (3, "Silva, José, 1950-"),
        &["Silva, José"],
    );
    (lia, horticultura)
}

#[test]
fn the_plan_links_what_one_record_repeats_and_leaves_shared_names() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (lia, horticultura) = catalog(&dir, &store);
    let found = plan(&store.link_input().unwrap());
    let links: Vec<_> = found
        .links
        .iter()
        .map(|planned| {
            (
                planned.from_heading.as_str(),
                planned.link.into,
                planned.works,
            )
        })
        .collect();
    assert_eq!(
        links,
        vec![
            ("Hortas", horticultura, 1),
            ("Ribeiro, Lia, 1950-", lia, 1),
            ("Ribeyro, Lia", lia, 1),
        ]
    );
    // The uncontrolled term "hortas" is not a candidate (item 29).
    let ambiguous: Vec<_> = found
        .ambiguous
        .iter()
        .map(|heading| (heading.heading.as_str(), heading.records.len()))
        .collect();
    assert_eq!(ambiguous, vec![("Silva, José", 2)]);
    // Seven record authorities: four subjects (three of them people) and three agents;
    // two found something.
    assert_eq!((found.records, found.unmatched), (7, 5));
}

#[test]
fn confirming_merges_each_heading_into_the_record_s_authority() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (lia, horticultura) = catalog(&dir, &store);
    let ribeyro = catalog_agent(&store, "Ribeyro, Lia");
    let found = plan(&store.link_input().unwrap());
    let output = submit(
        &store,
        CatalogCommand::LinkToRecords(Box::new(found.command().unwrap())),
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::HeadingsLinked { links, works }) = output else {
        panic!("{output:?}");
    };
    assert_eq!((links, works.len()), (3, 2));
    let (LinkedAuthority::Agent(lia_id), LinkedAuthority::Subject(topic_id)) = (lia, horticultura)
    else {
        panic!("classes");
    };
    // Both Works name the record's person; the first names its topic.
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM contributions WHERE agent_id = {}",
                lia_id.0
            )
        ),
        2
    );
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM work_subjects WHERE subject_id = {}",
                topic_id.0
            )
        ),
        1
    );
    // The other spelling is a variant now and its block redirects; the heading equal to
    // the record's is not repeated as a variant (item 5).
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM agent_variants WHERE agent_id = {}",
                lia_id.0
            )
        ),
        1
    );
    let LinkedAuthority::Agent(ribeyro_id) = ribeyro else {
        panic!("agent");
    };
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT kept FROM authority_merges WHERE class = 'agent' AND removed = {}",
                ribeyro_id.0
            )
        ),
        lia_id.0
    );
    // Each Work's history has the link (item 34).
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM audit_entities WHERE entity_kind = 2 AND audit_seq =
               (SELECT max(seq) FROM audit_log WHERE kind = 'catalog.link_to_authority_records')"
        ),
        2
    );
    // What is left: the shared name, and nothing to link.
    let again = plan(&store.link_input().unwrap());
    assert!(again.links.is_empty());
    assert_eq!(again.ambiguous.len(), 1);
}

#[test]
fn every_refusal_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (lia, _) = catalog(&dir, &store);
    let found = plan(&store.link_input().unwrap());
    let good = found.command().unwrap().links;
    let changes = || count(&store, "SELECT count(*) FROM authority_merges");
    let with = |change: &dyn Fn(&mut HeadingLink)| {
        let mut links = good.clone();
        if let Some(last) = links.last_mut() {
            change(last);
        }
        RecordLinking::new(links).unwrap()
    };
    let send =
        |linking: RecordLinking| submit(&store, CatalogCommand::LinkToRecords(Box::new(linking)));

    assert!(matches!(
        refusal(send(with(&|link| link.from_version += 1))),
        CatalogRefusal::Stale { .. }
    ));
    assert!(matches!(
        refusal(send(with(&|link| link.into_version += 1))),
        CatalogRefusal::Stale { .. }
    ));
    assert_eq!(
        refusal(send(with(
            &|link| link.into = LinkedAuthority::Subject(SubjectId(1))
        ))),
        CatalogRefusal::MergeKindDiffers
    );
    assert_eq!(
        refusal(send(with(
            &|link| link.from = LinkedAuthority::Agent(AgentId(9_999))
        ))),
        CatalogRefusal::UnknownAgent(AgentId(9_999))
    );
    // A heading that gained its own record since the plan.
    let ribeyro = catalog_agent(&store, "Ribeyro, Lia");
    let LinkedAuthority::Agent(ribeyro_id) = ribeyro else {
        panic!("agent");
    };
    let c = raw(&dir);
    c.execute(
        "INSERT INTO subjects (kind, heading, identity) VALUES (3, 'Ribeyro, Lia', 'n9')",
        [],
    )
    .unwrap();
    c.execute(
        "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                      projection, subject_version, agent_version)
         VALUES ('marc21', 'FICTIONAL', 'n9', ?1, ?2, '{}', 1, 1)",
        [c.last_insert_rowid(), ribeyro_id.0],
    )
    .unwrap();
    assert_eq!(
        refusal(send(RecordLinking::new(good.clone()).unwrap())),
        CatalogRefusal::LinkTargetChanged("Ribeyro, Lia".to_owned())
    );
    assert_eq!(changes(), 0);
    let LinkedAuthority::Agent(lia_id) = lia else {
        panic!("agent");
    };
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM contributions WHERE agent_id = {}",
                lia_id.0
            )
        ),
        0
    );
}
