// SPDX-License-Identifier: GPL-3.0-or-later
//! The authorities no Work names and `catalog.delete_authorities`, on the real store
//! (docs/specs/catalog/authority-merge.md, items 23 to 27). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_duplicates::DistinctAuthorities;
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::{AuthorityUnlink, LinkedAuthority, UnlinkedWork};
use elzevir_app::authority_unused::{AuthorityDeletion, DeletedAuthority, sorted};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, NewContribution, NewInstance, NewRecord,
    NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind, WorkId};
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

/// Adds a Work naming `agent` and `subject` (a topic of `lcsh`).
fn add(store: &ElzevirStore, title: &str, agent: &str, subject: &str) {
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
        subjects: vec![NewSubject {
            kind: SubjectKind::Topic,
            heading: subject.to_owned(),
            thesaurus: Some("lcsh".to_owned()),
            uncontrolled: false,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }],
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    };
    submit(store, CatalogCommand::AddRecord(Box::new(record))).unwrap();
}

fn number(store: &ElzevirStore, sql: &str, value: rusqlite::types::Value) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [value], |row| row.get(0)))
        .unwrap()
}

fn agent(store: &ElzevirStore, heading: &str) -> LinkedAuthority {
    let sql = "SELECT id FROM agents WHERE heading = ?1";
    LinkedAuthority::Agent(AgentId(number(store, sql, heading.to_owned().into())))
}

fn subject(store: &ElzevirStore, heading: &str) -> LinkedAuthority {
    let sql = "SELECT id FROM subjects WHERE heading = ?1";
    LinkedAuthority::Subject(SubjectId(number(store, sql, heading.to_owned().into())))
}

fn version(store: &ElzevirStore, authority: LinkedAuthority) -> i64 {
    match authority {
        LinkedAuthority::Agent(id) => number(
            store,
            "SELECT row_version FROM agents WHERE id = ?1",
            id.0.into(),
        ),
        LinkedAuthority::Subject(id) => number(
            store,
            "SELECT row_version FROM subjects WHERE id = ?1",
            id.0.into(),
        ),
    }
}

/// Unlinks `authority` from every Work that names it.
fn unlink(store: &ElzevirStore, authority: LinkedAuthority) {
    let sql = match authority {
        LinkedAuthority::Agent(_) => {
            "SELECT DISTINCT work_id FROM contributions WHERE agent_id = ?1"
        }
        LinkedAuthority::Subject(_) => {
            "SELECT DISTINCT work_id FROM work_subjects WHERE subject_id = ?1"
        }
    };
    let id = match authority {
        LinkedAuthority::Agent(id) => id.0,
        LinkedAuthority::Subject(id) => id.0,
    };
    let works: Vec<i64> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(sql)?;
            statement
                .query_map([id], |row| row.get(0))?
                .collect::<Result<_, _>>()
        })
        .unwrap();
    let works = works
        .into_iter()
        .map(|work| UnlinkedWork {
            work: WorkId(work),
            version: number(
                store,
                "SELECT row_version FROM works WHERE id = ?1",
                work.into(),
            ),
        })
        .collect();
    submit(
        store,
        CatalogCommand::UnlinkAuthority(Box::new(AuthorityUnlink {
            authority,
            works,
            editions: Vec::new(),
        })),
    )
    .unwrap();
}

fn deleted(store: &ElzevirStore, authority: LinkedAuthority, heading: &str) -> DeletedAuthority {
    DeletedAuthority {
        authority,
        version: version(store, authority),
        heading: heading.to_owned(),
    }
}

fn delete(
    store: &ElzevirStore,
    authorities: Vec<DeletedAuthority>,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let deletion = AuthorityDeletion::new(authorities).unwrap();
    submit(store, CatalogCommand::DeleteAuthorities(Box::new(deletion)))
}

/// An independent authority record naming `subject` (and `agent`), written as the
/// authority import would (universal-import-v4.md): only the columns the list reads.
fn give_record(dir: &tempfile::TempDir, subject: i64, agent: Option<i64>) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .busy_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    connection
        .execute(
            "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                          projection, subject_version, agent_version)
             VALUES ('marc21', 'FICTIONAL', 'n1', ?1, ?2, '{}', 1, 1)",
            rusqlite::params![subject, agent],
        )
        .unwrap();
}

const fn id_of(authority: LinkedAuthority) -> i64 {
    match authority {
        LinkedAuthority::Agent(id) => id.0,
        LinkedAuthority::Subject(id) => id.0,
    }
}

#[test]
fn the_list_leaves_out_used_authorities_and_those_an_authority_record_keeps() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(&store, "Cadernos de exemplo", "Ribeiro, Lia", "Hortas");
    add(&store, "Notas de exemplo", "Botelho, Ana", "Pomares");
    add(&store, "Folhas de exemplo", "Cardoso, Rui", "Quintais");
    for authority in [
        agent(&store, "Botelho, Ana"),
        subject(&store, "Pomares"),
        agent(&store, "Cardoso, Rui"),
        subject(&store, "Quintais"),
    ] {
        unlink(&store, authority);
    }
    give_record(
        &dir,
        id_of(subject(&store, "Quintais")),
        Some(id_of(agent(&store, "Cardoso, Rui"))),
    );

    let found = store.unused().unwrap();
    let rows = sorted(found.rows);
    let shown: Vec<_> = rows
        .iter()
        .map(|row| (row.authority, row.heading.as_str(), row.source.as_deref()))
        .collect();
    assert_eq!(
        shown,
        vec![
            (agent(&store, "Botelho, Ana"), "Botelho, Ana", None),
            (subject(&store, "Pomares"), "Pomares", Some("lcsh")),
        ]
    );
    // Cardoso and Quintais are one authority record, in the other list (items 24 and 77).
    let recorded: Vec<_> = found.recorded.iter().map(|row| row.authority).collect();
    assert_eq!(recorded, vec![agent(&store, "Cardoso, Rui")]);
}

#[test]
fn deleting_takes_variants_marks_and_redirects_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(&store, "Cadernos de exemplo", "Ribeyro, Lia", "Hortas");
    add(&store, "Notas de exemplo", "Ribeiro, Lia", "Hortas");
    add(&store, "Folhas de exemplo", "Ribeira, Lia", "Hortas");
    let (from, into) = (agent(&store, "Ribeyro, Lia"), agent(&store, "Ribeiro, Lia"));
    let (LinkedAuthority::Agent(from_id), LinkedAuthority::Agent(into_id)) = (from, into) else {
        panic!("agents");
    };
    let merge = AuthorityMerge {
        pair: MergedPair::Agents {
            from: from_id,
            into: into_id,
        },
        from_version: version(&store, from),
        into_version: version(&store, into),
    };
    submit(&store, CatalogCommand::MergeAuthorities(Box::new(merge))).unwrap();
    let other = agent(&store, "Ribeira, Lia");
    let marked = DistinctAuthorities {
        one: into,
        others: vec![other],
    };
    submit(&store, CatalogCommand::MarkDistinct(Box::new(marked))).unwrap();
    unlink(&store, into);
    let row = store
        .unused()
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.authority == into)
        .unwrap();
    assert_eq!(row.variants, 1);
    let before: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT max(id) FROM effect_outbox", [], |row| row.get(0)))
        .unwrap();

    let output = delete(&store, vec![deleted(&store, into, "Ribeiro, Lia")]).unwrap();
    assert_eq!(
        output,
        WriteOutput::Catalog(CatalogOutput::AuthoritiesDeleted { count: 1 })
    );
    let id = id_of(into);
    for sql in [
        "SELECT count(*) FROM agents WHERE id = ?1",
        "SELECT count(*) FROM agent_variants WHERE agent_id = ?1",
        "SELECT count(*) FROM authority_merges WHERE class = 'agent' AND kept = ?1",
        "SELECT count(*) FROM authority_distinct WHERE class = 'agent' AND (low = ?1 OR high = ?1)",
    ] {
        assert_eq!(number(&store, sql, id.into()), 0, "{sql}");
    }
    // The other agent stays, and the authorities' index is told to forget the deleted one.
    assert_eq!(agent(&store, "Ribeira, Lia"), other);
    let told: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM effect_outbox
                 WHERE kind = 'authorities.reindex_authority' AND id > ?1
                   AND payload = json_object('agent', ?2)",
                [before, id],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(told, 1);
}

#[test]
fn every_refusal_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    add(&store, "Cadernos de exemplo", "Ribeiro, Lia", "Hortas");
    add(&store, "Notas de exemplo", "Botelho, Ana", "Pomares");
    add(&store, "Folhas de exemplo", "Cardoso, Rui", "Quintais");
    let unused = agent(&store, "Botelho, Ana");
    let recorded = agent(&store, "Cardoso, Rui");
    unlink(&store, unused);
    unlink(&store, recorded);
    give_record(
        &dir,
        id_of(subject(&store, "Quintais")),
        Some(id_of(recorded)),
    );
    let free = || deleted(&store, unused, "Botelho, Ana");

    let used = agent(&store, "Ribeiro, Lia");
    assert_eq!(
        refusal(delete(
            &store,
            vec![free(), deleted(&store, used, "Ribeiro, Lia")]
        )),
        CatalogRefusal::AuthorityInUse("Ribeiro, Lia".to_owned())
    );
    assert_eq!(
        refusal(delete(
            &store,
            vec![free(), deleted(&store, recorded, "Cardoso, Rui")]
        )),
        CatalogRefusal::AuthorityHasRecord("Cardoso, Rui".to_owned())
    );
    let mut stale = free();
    stale.version -= 1;
    assert!(matches!(
        refusal(delete(&store, vec![stale])),
        CatalogRefusal::Stale { .. }
    ));
    let gone = LinkedAuthority::Subject(SubjectId(9_999));
    assert_eq!(
        refusal(delete(
            &store,
            vec![
                free(),
                DeletedAuthority {
                    authority: gone,
                    version: 1,
                    heading: "x".to_owned()
                }
            ]
        )),
        CatalogRefusal::UnknownSubject(SubjectId(9_999))
    );
    // Botelho was in every refused command and is still there.
    assert_eq!(agent(&store, "Botelho, Ana"), unused);
    delete(&store, vec![free()]).unwrap();
    assert!(
        store
            .unused()
            .unwrap()
            .rows
            .iter()
            .all(|row| row.authority != unused)
    );
}
