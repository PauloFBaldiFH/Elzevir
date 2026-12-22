// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of likely duplicate authorities, "Not the same", and the authority a refused
//! rename names, on the real store (docs/specs/catalog/authority-merge.md, items 15, 17 and
//! 18). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_duplicates::{
    DistinctAuthorities, GroupReason, groups, identifier_groups, likely,
};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AuthorityLink, CatalogCommand, CatalogOutput, CatalogRefusal, NewContribution, NewInstance,
    NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_domain::catalog::{AgentId, AgentKind, AuthorityLinkKind, SubjectId, SubjectKind};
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

fn links(values: &[&str]) -> Vec<AuthorityLink> {
    values
        .iter()
        .map(|value| AuthorityLink {
            kind: AuthorityLinkKind::RealWorldObject,
            value: (*value).to_owned(),
        })
        .collect()
}

fn named(kind: AgentKind, heading: &str, identifiers: &[&str]) -> NewContribution {
    NewContribution {
        kind,
        heading: heading.to_owned(),
        role: Some("aut".to_owned()),
        role_term: None,
        primary: true,
        name_parts: Vec::new(),
        identifiers: links(identifiers),
        authority: None,
    }
}

fn topic(heading: &str, identifiers: &[&str]) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: Some("lcsh".to_owned()),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: links(identifiers),
        authority: None,
    }
}

fn add(store: &ElzevirStore, title: &str, agent: NewContribution, subjects: Vec<NewSubject>) {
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
        contributions: vec![agent],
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

fn id(store: &ElzevirStore, sql: &str, heading: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [heading], |row| row.get(0)))
        .unwrap()
}

fn agent(store: &ElzevirStore, heading: &str) -> LinkedAuthority {
    let sql = "SELECT id FROM agents WHERE heading = ?1 ORDER BY id LIMIT 1";
    LinkedAuthority::Agent(AgentId(id(store, sql, heading)))
}

fn subject(store: &ElzevirStore, heading: &str) -> LinkedAuthority {
    let sql = "SELECT id FROM subjects WHERE heading = ?1";
    LinkedAuthority::Subject(SubjectId(id(store, sql, heading)))
}

fn distinct(
    store: &ElzevirStore,
    one: LinkedAuthority,
    others: Vec<LinkedAuthority>,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let marked = DistinctAuthorities { one, others };
    submit(store, CatalogCommand::MarkDistinct(Box::new(marked)))
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

/// The groups as headings, most used first.
fn listed(store: &ElzevirStore) -> Vec<(Vec<String>, Vec<GroupReason>)> {
    let kept = store.duplicate_groups().unwrap();
    // What is kept is what the catalog says now (item 49).
    assert_eq!(kept, groups(&store.duplicate_input().unwrap()));
    kept.into_iter()
        .map(|group| {
            let headings = group.members.into_iter().map(|m| m.heading).collect();
            (headings, group.reasons)
        })
        .collect()
}

fn version(store: &ElzevirStore, authority: LinkedAuthority) -> i64 {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => ("SELECT row_version FROM agents WHERE id = ?1", id.0),
        LinkedAuthority::Subject(id) => ("SELECT row_version FROM subjects WHERE id = ?1", id.0),
    };
    store
        .readers()
        .read(|c| c.query_row(sql, [id], |row| row.get(0)))
        .unwrap()
}

/// Three spellings of one person (one with a link), an organization of the same words,
/// two topics that share an identifier, and names that stand alone.
fn catalog(store: &ElzevirStore) {
    let person = |heading, ids: &[&str]| named(AgentKind::Person, heading, ids);
    add(
        store,
        "Contos de exemplo",
        person("Ribeyro, Lia", &[]),
        vec![topic("Hortas", &["http://example.org/fictional/h"])],
    );
    add(
        store,
        "Mais contos",
        person("Ribeyro, Lia", &[]),
        Vec::new(),
    );
    // A link makes another agent of the same heading (authorities.md, agent identity).
    add(
        store,
        "Crônicas",
        person("Ribeyro, Lia", &["http://example.org/fictional/lia"]),
        Vec::new(),
    );
    add(
        store,
        "Poemas",
        person("RIBEYRO,  Lía.", &[]),
        vec![topic("Horticultura", &["http://example.org/fictional/h"])],
    );
    // An organization of the same words is another kind; another name stays alone.
    add(
        store,
        "Relatório",
        named(AgentKind::Organization, "Ribeyro, Lia", &[]),
        Vec::new(),
    );
    add(
        store,
        "Diário",
        person("Fontes, Caio", &[]),
        vec![topic("Jardins", &[])],
    );
}

fn merge_subjects(store: &ElzevirStore, hortas: LinkedAuthority, horticultura: LinkedAuthority) {
    let (LinkedAuthority::Subject(from), LinkedAuthority::Subject(into)) = (hortas, horticultura)
    else {
        panic!()
    };
    let merge = AuthorityMerge {
        pair: MergedPair::Subjects { from, into },
        from_version: version(store, hortas),
        into_version: version(store, horticultura),
    };
    submit(store, CatalogCommand::MergeAuthorities(Box::new(merge))).unwrap();
}

#[test]
fn spellings_and_shared_identifiers_are_listed_until_marked_or_merged() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    catalog(&store);

    let found = listed(&store);
    assert_eq!(
        found,
        [
            (
                vec![
                    "Ribeyro, Lia".to_owned(),
                    "Ribeyro, Lia".to_owned(),
                    "RIBEYRO,  Lía.".to_owned()
                ],
                vec![GroupReason::SameHeading]
            ),
            (
                vec!["Hortas".to_owned(), "Horticultura".to_owned()],
                vec![GroupReason::SameIdentifier(
                    "http://example.org/fictional/h".to_owned()
                )]
            ),
        ]
    );
    let input = store.duplicate_input().unwrap();
    let kept = store.duplicate_groups().unwrap();
    let first = groups(&input).into_iter().next().unwrap();
    assert_eq!(first.members[0].works, 2);
    // What tells equal headings apart: an agent's link, a subject's vocabulary.
    let sources: Vec<_> = first.members.iter().map(|m| m.source.as_deref()).collect();
    assert_eq!(
        sources,
        [None, Some("http://example.org/fictional/lia"), None]
    );
    // The list of one identifier alone, read from the authorities that carry it.
    let shared = store.shared_identifiers().unwrap();
    assert!(shared.rows.len() < input.rows.len());
    let alone = identifier_groups(&shared);
    assert_eq!(alone, identifier_groups(&input));
    assert_eq!(alone.len(), 1);
    assert_eq!(alone[0], groups(&input)[1]);
    // The merge dialog starts from the group of its authority.
    let lia = first.members[0].authority;
    assert_eq!(likely(kept.clone(), lia), first.members[1..]);
    assert!(likely(kept.clone(), subject(&store, "Jardins")).is_empty());
    let topics = groups(&input).into_iter().nth(1).unwrap();
    assert_eq!(topics.members[0].source.as_deref(), Some("lcsh"));

    // "Not the same": the accented spelling leaves the group, which keeps the other two.
    let accented = agent(&store, "RIBEYRO,  Lía.");
    let others: Vec<_> = first
        .members
        .iter()
        .map(|m| m.authority)
        .filter(|a| *a != accented)
        .collect();
    assert!(matches!(
        distinct(&store, accented, others.clone()),
        Ok(WriteOutput::Catalog(CatalogOutput::MarkedDistinct))
    ));
    // Marking twice changes nothing.
    distinct(&store, accented, others).unwrap();
    let found = listed(&store);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].0, ["Ribeyro, Lia", "Ribeyro, Lia"]);

    // A merge removes the authority and its marks; its group closes.
    let (hortas, horticultura) = (subject(&store, "Hortas"), subject(&store, "Horticultura"));
    distinct(&store, hortas, vec![subject(&store, "Jardins")]).unwrap();
    merge_subjects(&store, hortas, horticultura);
    let marks: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM authority_distinct WHERE class = 'subject'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(marks, 0);
    assert_eq!(listed(&store).len(), 1);
}

#[test]
fn not_the_same_names_existing_authorities_of_one_class() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(
        &store,
        "Contos de exemplo",
        named(AgentKind::Person, "Ribeyro, Lia", &[]),
        vec![topic("Hortas", &[])],
    );
    add(
        &store,
        "Diário",
        named(AgentKind::Person, "Fontes, Caio", &[]),
        Vec::new(),
    );
    let (lia, caio, hortas) = (
        agent(&store, "Ribeyro, Lia"),
        agent(&store, "Fontes, Caio"),
        subject(&store, "Hortas"),
    );
    assert_eq!(
        refusal(distinct(&store, lia, vec![hortas])),
        CatalogRefusal::MergeKindDiffers
    );
    assert_eq!(
        refusal(distinct(&store, lia, vec![lia])),
        CatalogRefusal::MergeIntoItself
    );
    assert_eq!(
        refusal(distinct(
            &store,
            lia,
            vec![LinkedAuthority::Agent(AgentId(999))]
        )),
        CatalogRefusal::UnknownAgent(AgentId(999))
    );
    assert_eq!(
        refusal(distinct(
            &store,
            LinkedAuthority::Subject(SubjectId(999)),
            vec![hortas]
        )),
        CatalogRefusal::UnknownSubject(SubjectId(999))
    );
    // A refused command writes nothing, not even its first pairs.
    let refused = refusal(distinct(&store, lia, vec![caio, lia]));
    assert_eq!(refused, CatalogRefusal::MergeIntoItself);
    let marks: i64 = store
        .readers()
        .read(|c| {
            c.query_row("SELECT count(*) FROM authority_distinct", [], |row| {
                row.get(0)
            })
        })
        .unwrap();
    assert_eq!(marks, 0);
}

/// Item 15: a rename to another authority's heading names that authority, so the screen
/// can offer to merge with it.
#[test]
fn a_rename_to_a_taken_heading_names_the_authority_that_has_it() {
    use elzevir_app::catalog::{AgentChange, AgentUpdate, SubjectUpdate};
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(
        &store,
        "Contos de exemplo",
        named(AgentKind::Person, "Ribeyro, Lia", &[]),
        vec![topic("Hortas", &[]), topic("Jardins", &[])],
    );
    add(
        &store,
        "Diário",
        named(AgentKind::Person, "Fontes, Caio", &[]),
        Vec::new(),
    );
    let (LinkedAuthority::Agent(lia), LinkedAuthority::Agent(caio)) =
        (agent(&store, "Ribeyro, Lia"), agent(&store, "Fontes, Caio"))
    else {
        panic!()
    };
    let rename = AgentUpdate {
        agent: caio,
        row_version: version(&store, LinkedAuthority::Agent(caio)),
        changes: vec![AgentChange::Heading("Ribeyro, Lia".to_owned())],
        works: None,
    };
    assert_eq!(
        refusal(submit(
            &store,
            CatalogCommand::UpdateAgent(Box::new(rename))
        )),
        CatalogRefusal::AgentHeadingTaken {
            heading: "Ribeyro, Lia".to_owned(),
            other: lia,
        }
    );
    let (LinkedAuthority::Subject(hortas), LinkedAuthority::Subject(jardins)) =
        (subject(&store, "Hortas"), subject(&store, "Jardins"))
    else {
        panic!()
    };
    let rename = SubjectUpdate {
        subject: jardins,
        row_version: version(&store, LinkedAuthority::Subject(jardins)),
        changes: vec![AgentChange::Heading("Hortas".to_owned())],
        works: None,
    };
    assert_eq!(
        refusal(submit(
            &store,
            CatalogCommand::UpdateSubject(Box::new(rename))
        )),
        CatalogRefusal::SubjectHeadingTaken {
            heading: "Hortas".to_owned(),
            other: hortas,
        }
    );
}
