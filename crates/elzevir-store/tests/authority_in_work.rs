// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.name_in_work` on the real store (docs/specs/catalog/authorities.md, items 49
//! to 54).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authority_in_work::NameInWork;
use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedWork};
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

fn name(
    store: &ElzevirStore,
    authority: LinkedAuthority,
    work: WorkId,
    heading: &str,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let version = work_version(store, work);
    submit(
        store,
        CatalogCommand::NameInWork(Box::new(NameInWork {
            authority,
            work: UnlinkedWork { work, version },
            heading: heading.to_owned(),
        })),
    )
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

/// Every version and link outside `work`, to tell that nothing else moved.
fn elsewhere(store: &ElzevirStore, work: WorkId) -> Vec<String> {
    store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT 'work ' || id || ' v' || row_version FROM works WHERE id <> ?1
                 UNION ALL SELECT 'instance ' || id || ' v' || row_version FROM instances
                           WHERE work_id <> ?1
                 UNION ALL SELECT 'agent ' || id || ' v' || row_version || ' ' || heading
                           FROM agents
                 UNION ALL SELECT 'subject ' || id || ' v' || row_version || ' ' || heading
                           FROM subjects
                 UNION ALL SELECT 'by ' || work_id || ' ' || position || ' ' || agent_id
                           FROM contributions WHERE work_id <> ?1
                 UNION ALL SELECT 'about ' || work_id || ' ' || position || ' ' || subject_id
                           FROM work_subjects WHERE work_id <> ?1
                 UNION ALL SELECT 'id ' || work_id || ' ' || contribution || ' ' || value
                           FROM contribution_identifiers WHERE work_id <> ?1
                 ORDER BY 1",
            )?;
            statement.query_map([work.0], |row| row.get(0))?.collect()
        })
        .unwrap()
}

#[test]
fn one_work_goes_to_a_new_authority_and_nothing_else_moves() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, instance) = add(&store, "Dom Casmurro");
    add(&store, "Quincas Borba");
    add(&store, "Esau e Jaco");
    let illustrator = agent(&store, "Portinari, Candido");
    let before = elsewhere(&store, work);
    let versions = (
        work_version(&store, work),
        instance_version(&store, instance),
    );

    let output = name(
        &store,
        LinkedAuthority::Agent(illustrator),
        work,
        "Portinari, Joao Candido",
    )
    .unwrap();

    assert_eq!(
        output,
        WriteOutput::Catalog(CatalogOutput::WorkUpdated {
            work,
            row_version: versions.0 + 1
        })
    );
    assert_eq!(instance_version(&store, instance), versions.1 + 1);
    assert_eq!(
        headings(&store, work),
        vec![
            ("Assis, Machado de".to_owned(), true),
            ("Portinari, Joao Candido".to_owned(), false),
            ("Smith, John".to_owned(), false)
        ],
        "in place"
    );
    let role: String = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT t.code FROM contributions c JOIN terms t ON t.id = c.role
                 WHERE c.work_id = ?1 AND c.position = 1",
                [work.0],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(role, "ill");
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM contribution_identifiers WHERE work_id = ?1",
            work.0
        ),
        0,
        "the VIAF of the other person"
    );
    let mut after = elsewhere(&store, work);
    after.retain(|line| !line.ends_with("Portinari, Joao Candido"));
    assert_eq!(after, before);

    let entity = EntityRef {
        entity: EntityKind::Work,
        id: work.0,
    };
    let last = store
        .history(entity, 10)
        .unwrap()
        .into_iter()
        .next()
        .map(entry);
    assert_eq!(
        last.unwrap().change,
        Change::Edited(vec![Part::Field("Contributions".to_owned())])
    );
}

#[test]
fn the_main_entry_stays_and_a_name_that_exists_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, _) = add(&store, "Dom Casmurro");
    add(&store, "Quincas Borba");
    let (assis, smith) = (
        agent(&store, "Assis, Machado de"),
        agent(&store, "Smith, John"),
    );
    let agents = number(&store, "SELECT count(*) FROM agents WHERE id > ?1", 0);

    name(&store, LinkedAuthority::Agent(assis), work, "Smith, John").unwrap();

    assert_eq!(
        headings(&store, work),
        vec![
            ("Smith, John".to_owned(), true),
            ("Portinari, Candido".to_owned(), false),
            ("Smith, John".to_owned(), false)
        ],
        "author and translator are two roles"
    );
    assert_eq!(
        number(&store, "SELECT count(*) FROM agents WHERE id > ?1", 0),
        agents
    );
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM contributions WHERE agent_id = ?1",
            smith.0
        ),
        3
    );
}

#[test]
fn a_subject_goes_the_same_way_and_a_repeated_entry_is_joined() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, _) = add(&store, "Dom Casmurro");
    let (other, _) = add(&store, "Quincas Borba");
    let fiction = subject_id(&store, "Brazilian fiction");

    name(
        &store,
        LinkedAuthority::Subject(fiction),
        work,
        "Brazilian fiction, 1900-",
    )
    .unwrap();
    assert_eq!(
        subjects(&store, work),
        vec!["Brazilian fiction, 1900-", "Rio de Janeiro"]
    );
    let thesauri = number(
        &store,
        "SELECT count(DISTINCT coalesce(thesaurus, 0)) FROM subjects WHERE id > ?1",
        0,
    );
    assert_eq!(thesauri, 1, "the new subject is of the same thesaurus");

    let new = subject_id(&store, "Brazilian fiction, 1900-");
    name(
        &store,
        LinkedAuthority::Subject(new),
        work,
        "Rio de Janeiro",
    )
    .unwrap();
    assert_eq!(subjects(&store, work), vec!["Rio de Janeiro"]);
    assert_eq!(
        subjects(&store, other),
        vec!["Brazilian fiction", "Rio de Janeiro"]
    );
}

#[test]
fn homonyms_are_told_apart_or_left_to_the_cataloger() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, _) = add(&store, "Dom Casmurro");
    add(&store, "Quincas Borba");
    let smith = agent(&store, "Smith, John");
    let homonym = |identity: &str| {
        let path = dir.path().join("elzevir.db");
        rusqlite::Connection::open(path)
            .unwrap()
            .execute(
                "INSERT INTO agents (kind, heading, identity) VALUES
                 ((SELECT kind FROM agents WHERE id = ?1), 'Smith, John', ?2)",
                rusqlite::params![smith.0, identity],
            )
            .unwrap();
    };

    assert_eq!(
        refusal(name(
            &store,
            LinkedAuthority::Agent(smith),
            work,
            "Smith, John"
        )),
        CatalogRefusal::SameName("Smith, John".to_owned())
    );

    // One other John Smith: the Work goes to that one.
    homonym("one");
    name(&store, LinkedAuthority::Agent(smith), work, "Smith, John").unwrap();
    assert_eq!(
        number(
            &store,
            "SELECT agent_id FROM contributions WHERE work_id = ?1 AND position = 2",
            work.0
        ),
        number(&store, "SELECT max(id) FROM agents WHERE id > ?1", 0)
    );

    // Two others: which one is not for the command to say.
    homonym("two");
    let assis = agent(&store, "Assis, Machado de");
    let version = work_version(&store, work);
    assert_eq!(
        refusal(name(
            &store,
            LinkedAuthority::Agent(assis),
            work,
            "Smith, John"
        )),
        CatalogRefusal::SeveralNamed("Smith, John".to_owned())
    );
    assert_eq!(work_version(&store, work), version);
}

#[test]
fn a_work_that_changed_or_does_not_name_it_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (work, _) = add(&store, "Dom Casmurro");
    let assis = LinkedAuthority::Agent(agent(&store, "Assis, Machado de"));
    let version = work_version(&store, work);
    let stale = submit(
        &store,
        CatalogCommand::NameInWork(Box::new(NameInWork {
            authority: assis,
            work: UnlinkedWork {
                work,
                version: version + 1,
            },
            heading: "Assis, Joaquim".to_owned(),
        })),
    );
    assert_eq!(
        refusal(stale),
        CatalogRefusal::Stale {
            read: version + 1,
            current: version
        }
    );
    assert_eq!(
        refusal(name(
            &store,
            LinkedAuthority::Agent(AgentId(999)),
            work,
            "Assis, Joaquim"
        )),
        CatalogRefusal::UnknownAgent(AgentId(999))
    );
    name(&store, assis, work, "Assis, Joaquim").unwrap();
    assert_eq!(
        refusal(name(&store, assis, work, "Assis, Joaquim")),
        CatalogRefusal::NotLinked(work)
    );
    assert_eq!(
        number(
            &store,
            "SELECT count(*) FROM agents WHERE heading = 'Assis, Joaquim' AND id > ?1",
            0
        ),
        1,
        "a refused command creates nobody"
    );
}
