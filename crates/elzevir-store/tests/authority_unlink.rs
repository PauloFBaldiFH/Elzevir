// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.unlink_authority` on the real store (docs/specs/catalog/authorities.md, items
//! 17 to 27).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_unlink::{AuthorityUnlink, LinkedAuthority, UnlinkedWork};
use elzevir_app::catalog::{
    AuthorityLink, CatalogCommand, CatalogOutput, CatalogRefusal, NewContribution, NewInstance,
    NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::history::{Change, HistoryReader, Part, entry};
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, InstanceId, SubjectId, SubjectKind, WorkId,
};
use elzevir_domain::statement::{EntityKind, EntityRef};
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

fn contribution(heading: &str, role: &str, primary: bool) -> NewContribution {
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

fn subject(heading: &str) -> NewSubject {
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

/// A Work by Assis (main entry), illustrated by Portinari (with a VIAF link) and
/// translated by Smith, about Brazilian fiction and Rio de Janeiro.
fn add(store: &ElzevirStore, title: &str) -> (WorkId, InstanceId) {
    let mut illustrator = contribution("Portinari, Candido", "ill", false);
    illustrator.identifiers = vec![AuthorityLink {
        kind: AuthorityLinkKind::RealWorldObject,
        value: "http://viaf.org/viaf/1".to_owned(),
    }];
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
        contributions: vec![
            contribution("Assis, Machado de", "aut", true),
            illustrator,
            contribution("Smith, John", "trl", false),
        ],
        subjects: vec![subject("Brazilian fiction"), subject("Rio de Janeiro")],
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    };
    match submit(store, CatalogCommand::AddRecord(Box::new(record))) {
        Ok(WriteOutput::Catalog(CatalogOutput::Record { work, instance, .. })) => (work, instance),
        other => panic!("{other:?}"),
    }
}

fn number(store: &ElzevirStore, sql: &str, id: i64) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [id], |row| row.get(0)))
        .unwrap()
}

fn agent(store: &ElzevirStore, heading: &str) -> AgentId {
    AgentId(
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id FROM agents WHERE heading = ?1",
                    [heading],
                    |row| row.get(0),
                )
            })
            .unwrap(),
    )
}

fn subject_id(store: &ElzevirStore, heading: &str) -> SubjectId {
    SubjectId(
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id FROM subjects WHERE heading = ?1",
                    [heading],
                    |row| row.get(0),
                )
            })
            .unwrap(),
    )
}

fn headings(store: &ElzevirStore, work: WorkId) -> Vec<(String, bool)> {
    store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT a.heading, c.is_primary FROM contributions c
                 JOIN agents a ON a.id = c.agent_id WHERE c.work_id = ?1 ORDER BY c.position",
            )?;
            statement
                .query_map([work.0], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .unwrap()
}

fn subjects(store: &ElzevirStore, work: WorkId) -> Vec<String> {
    store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT s.heading FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
                 WHERE w.work_id = ?1 ORDER BY w.position",
            )?;
            statement.query_map([work.0], |row| row.get(0))?.collect()
        })
        .unwrap()
}

fn work_version(store: &ElzevirStore, work: WorkId) -> i64 {
    number(store, "SELECT row_version FROM works WHERE id = ?1", work.0)
}

fn instance_version(store: &ElzevirStore, instance: InstanceId) -> i64 {
    number(
        store,
        "SELECT row_version FROM instances WHERE id = ?1",
        instance.0,
    )
}

fn unlink(
    store: &ElzevirStore,
    authority: LinkedAuthority,
    works: &[WorkId],
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let works = works
        .iter()
        .map(|work| UnlinkedWork {
            work: *work,
            // An unknown Work has no version; any number reaches the refusal.
            version: store
                .readers()
                .read(|c| {
                    c.query_row(
                        "SELECT row_version FROM works WHERE id = ?1",
                        [work.0],
                        |row| row.get(0),
                    )
                })
                .unwrap_or(1),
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
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_added_contributor_goes_with_its_identifiers_and_the_agent_stays() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, instance) = add(&store, "Dom Casmurro");
    let illustrator = agent(&store, "Portinari, Candido");
    let (work_before, instance_before) = (
        work_version(&store, work),
        instance_version(&store, instance),
    );

    let output = unlink(&store, LinkedAuthority::Agent(illustrator), &[work]).unwrap();

    assert_eq!(
        output,
        WriteOutput::Catalog(CatalogOutput::AuthorityUnlinked {
            works: vec![work],
            editions: Vec::new()
        })
    );
    assert_eq!(
        headings(&store, work),
        vec![
            ("Assis, Machado de".to_owned(), true),
            ("Smith, John".to_owned(), false)
        ]
    );
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM contribution_identifiers WHERE work_id = ?1",
            work.0
        ),
        0
    );
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM agents WHERE id = ?1",
            illustrator.0
        ),
        1,
        "the authority stays (item 23)"
    );
    assert_eq!(work_version(&store, work), work_before + 1);
    assert_eq!(instance_version(&store, instance), instance_before + 1);
    let history = store
        .history(
            EntityRef {
                entity: EntityKind::Work,
                id: work.0,
            },
            10,
        )
        .unwrap();
    assert_eq!(
        entry(history.first().unwrap().clone()).change,
        Change::Edited(vec![Part::Field("Contributions".to_owned())])
    );
    // A Work form opened before the unlink cannot write the old list back.
    assert!(matches!(
        refusal(unlink(&store, LinkedAuthority::Agent(illustrator), &[work])),
        CatalogRefusal::NotLinked(w) if w == work
    ));
}

#[test]
fn the_main_entry_goes_and_no_other_contributor_takes_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, _) = add(&store, "Dom Casmurro");
    let author = agent(&store, "Assis, Machado de");

    let shown = store
        .unlinking(LinkedAuthority::Agent(author), &[work])
        .unwrap()
        .unwrap();
    assert_eq!(shown.heading, "Assis, Machado de");
    assert_eq!(shown.works.len(), 1);
    assert!(shown.works[0].main);
    assert_eq!(shown.works[0].roles, vec!["aut".to_owned()]);
    assert_eq!(shown.works[0].instances, 1);

    unlink(&store, LinkedAuthority::Agent(author), &[work]).unwrap();

    assert_eq!(
        headings(&store, work),
        vec![
            ("Portinari, Candido".to_owned(), false),
            ("Smith, John".to_owned(), false)
        ]
    );
}

#[test]
fn a_subject_shared_by_two_works_leaves_both_in_one_command() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (first, _) = add(&store, "Dom Casmurro");
    let (second, _) = add(&store, "Quincas Borba");
    let rio = subject_id(&store, "Rio de Janeiro");

    let output = unlink(
        &store,
        LinkedAuthority::Subject(rio),
        &[second, first, second],
    )
    .unwrap();

    assert_eq!(
        output,
        WriteOutput::Catalog(CatalogOutput::AuthorityUnlinked {
            works: vec![second, first],
            editions: Vec::new(),
        })
    );
    for work in [first, second] {
        assert_eq!(subjects(&store, work), vec!["Brazilian fiction".to_owned()]);
    }
    assert_eq!(
        number(&store, "SELECT count(*) FROM subjects WHERE id = ?1", rio.0),
        1
    );
}

#[test]
fn a_refusal_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (first, _) = add(&store, "Dom Casmurro");
    let (second, _) = add(&store, "Quincas Borba");
    let translator = agent(&store, "Smith, John");
    let rio = subject_id(&store, "Rio de Janeiro");
    // The second Work no longer names the translator.
    unlink(&store, LinkedAuthority::Agent(translator), &[second]).unwrap();
    let before = work_version(&store, first);

    assert!(matches!(
        refusal(unlink(&store, LinkedAuthority::Agent(translator), &[first, second])),
        CatalogRefusal::NotLinked(w) if w == second
    ));
    assert_eq!(headings(&store, first).len(), 3, "the first Work keeps it");
    assert_eq!(work_version(&store, first), before);

    assert!(matches!(
        refusal(unlink(
            &store,
            LinkedAuthority::Agent(AgentId(9999)),
            &[first]
        )),
        CatalogRefusal::UnknownAgent(AgentId(9999))
    ));
    assert!(matches!(
        refusal(unlink(
            &store,
            LinkedAuthority::Subject(SubjectId(9999)),
            &[first]
        )),
        CatalogRefusal::UnknownSubject(SubjectId(9999))
    ));
    assert!(matches!(
        refusal(unlink(&store, LinkedAuthority::Subject(rio), &[])),
        CatalogRefusal::NothingToUnlink
    ));
    assert!(matches!(
        refusal(unlink(
            &store,
            LinkedAuthority::Subject(rio),
            &[WorkId(9999)]
        )),
        CatalogRefusal::UnknownWork(WorkId(9999))
    ));
    let stale = submit(
        &store,
        CatalogCommand::UnlinkAuthority(Box::new(AuthorityUnlink {
            authority: LinkedAuthority::Subject(rio),
            works: vec![UnlinkedWork {
                work: first,
                version: before - 1,
            }],
            editions: Vec::new(),
        })),
    );
    assert!(matches!(
        refusal(stale),
        CatalogRefusal::Stale { read, current } if read == before - 1 && current == before
    ));
    assert_eq!(subjects(&store, first).len(), 2);
}

#[test]
fn the_dialog_reads_the_works_that_name_the_authority_in_the_order_asked() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (first, _) = add(&store, "Dom Casmurro");
    let (second, _) = add(&store, "Quincas Borba");
    let translator = agent(&store, "Smith, John");
    unlink(&store, LinkedAuthority::Agent(translator), &[first]).unwrap();
    let rio = subject_id(&store, "Rio de Janeiro");

    let shown = store
        .unlinking(
            LinkedAuthority::Agent(translator),
            &[first, WorkId(9999), second, second],
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        shown.works.iter().map(|w| w.work).collect::<Vec<_>>(),
        vec![second]
    );
    assert_eq!(shown.works[0].title, "Quincas Borba");
    assert_eq!(shown.works[0].version, work_version(&store, second));
    assert!(!shown.works[0].main);

    let shown = store
        .unlinking(LinkedAuthority::Subject(rio), &[second, first])
        .unwrap()
        .unwrap();
    assert_eq!(
        shown.works.iter().map(|w| w.work).collect::<Vec<_>>(),
        vec![second, first]
    );
    assert!(shown.works.iter().all(|w| w.roles.is_empty() && !w.main));
    assert!(
        store
            .unlinking(LinkedAuthority::Agent(AgentId(9999)), &[first])
            .unwrap()
            .is_none()
    );
}
