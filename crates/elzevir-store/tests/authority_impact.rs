// SPDX-License-Identifier: GPL-3.0-or-later
//! What renaming an authority changes, before and after it is saved (docs/specs/catalog/
//! authorities.md, items 42 to 49; evolution roadmap item W3-08). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::authorities::AuthorityReader;
use elzevir_app::authority_impact::{AuthorityImpact, IMPACT_SAMPLE, ImpactRoleName, ImpactScope};
use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::{
    AgentChange, AgentUpdate, CatalogCommand, CatalogRefusal, NewContribution, NewInstance,
    NewRecord, NewSubject, RecordItems, SubjectUpdate,
};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectId, SubjectKind};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const PEOPLE: usize = 100;

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn sql(dir: &tempfile::TempDir, statements: &str) {
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(statements)
        .unwrap();
}

fn name(person: usize) -> String {
    format!("Pessoa {person:03}")
}

fn contribution(person: usize, role: Option<&str>) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: name(person),
        role: role.map(str::to_owned),
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn about(person: usize) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Person,
        heading: name(person),
        thesaurus: None,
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
            ..NewInstance::default()
        },
    };
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap();
}

/// 150 Works, each with three people in roles that change from Work to Work and one of
/// them, or another, as its subject. Half of the people have a record that joins the agent
/// and the subject of their name.
fn library(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = open(dir);
    let roles = [Some("aut"), Some("ill"), Some("trl"), None];
    for work in 0..150 {
        let person = |step: usize| (work * step + step) % PEOPLE;
        let people = [person(1), person(7), person(7)];
        let contributions = people
            .iter()
            .enumerate()
            .map(|(at, person)| {
                let role = roles.iter().cycle().nth(work + at).unwrap();
                contribution(*person, *role)
            })
            .collect();
        let subject = if work % 3 == 0 { person(1) } else { person(11) };
        add(
            &store,
            &format!("Obra {work:03}"),
            contributions,
            vec![about(subject)],
        );
    }
    store.shutdown().unwrap();
    sql(
        dir,
        "INSERT INTO authority_nodes (origin, agency, external_id, subject_id, agent_id,
                                      projection, subject_version, agent_version)
         SELECT 'marc21', 'XX-Ficticia', a.id, s.id, a.id, '{}', s.row_version, a.row_version
         FROM agents a JOIN subjects s ON s.heading = a.heading WHERE a.id % 2 = 0;
         INSERT INTO instances (work_id, title)
         SELECT id, title || ', 2. ed.' FROM works WHERE id % 5 = 0;",
    );
    open(dir)
}

/// The version of every row of `table`.
fn versions(store: &ElzevirStore, table: &str) -> BTreeMap<i64, i64> {
    store
        .readers()
        .read(|c| {
            c.prepare(&format!("SELECT id, row_version FROM {table}"))?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<Result<_, rusqlite::Error>>()
        })
        .unwrap()
}

fn changed(before: &BTreeMap<i64, i64>, after: &BTreeMap<i64, i64>) -> usize {
    after
        .iter()
        .filter(|(id, version)| before.get(id) != Some(version))
        .count()
}

fn authorities(store: &ElzevirStore, table: &str) -> Vec<(i64, i64)> {
    versions(store, table).into_iter().collect()
}

fn impact(store: &ElzevirStore, authority: LinkedAuthority) -> AuthorityImpact {
    AuthorityReader::impact(store, authority, ImpactScope::Correction)
        .unwrap()
        .unwrap()
}

fn rename(
    authority: LinkedAuthority,
    row_version: i64,
    changes: Vec<AgentChange>,
    works: Option<usize>,
) -> WriteCommand {
    WriteCommand::Catalog(match authority {
        LinkedAuthority::Agent(agent) => CatalogCommand::UpdateAgent(Box::new(AgentUpdate {
            agent,
            row_version,
            changes,
            works,
        })),
        LinkedAuthority::Subject(subject) => {
            CatalogCommand::UpdateSubject(Box::new(SubjectUpdate {
                subject,
                row_version,
                changes,
                works,
            }))
        }
    })
}

fn variants(store: &ElzevirStore, authority: LinkedAuthority) -> Vec<String> {
    let (sql, id) = match authority {
        LinkedAuthority::Agent(id) => (
            "SELECT heading FROM agent_variants WHERE agent_id = ?1 ORDER BY position",
            id.0,
        ),
        LinkedAuthority::Subject(id) => (
            "SELECT heading FROM subject_variants WHERE subject_id = ?1 ORDER BY position",
            id.0,
        ),
    };
    store
        .readers()
        .read(|c| {
            c.prepare(sql)?
                .query_map([id], |row| row.get(0))?
                .collect::<Result<_, rusqlite::Error>>()
        })
        .unwrap()
}

#[test]
fn the_preview_counts_what_the_save_changes_for_a_hundred_authorities_of_mixed_roles() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let people = authorities(&store, "agents");
    assert_eq!(people.len(), PEOPLE);
    let subjects = authorities(&store, "subjects");
    let all = people
        .iter()
        .map(|(id, _)| LinkedAuthority::Agent(AgentId(*id)))
        .chain(
            subjects
                .iter()
                .map(|(id, _)| LinkedAuthority::Subject(SubjectId(*id))),
        );
    let mut on_both_sides = 0;
    for (at, authority) in all.enumerate() {
        let told = impact(&store, authority);
        let (works, instances) = (versions(&store, "works"), versions(&store, "instances"));
        // A joined name changed from the other side meanwhile: the version of now.
        let version = match authority {
            LinkedAuthority::Agent(id) => versions(&store, "agents")[&id.0],
            LinkedAuthority::Subject(id) => versions(&store, "subjects")[&id.0],
        };
        let heading = vec![AgentChange::Heading(format!("Nome corrigido {at:03}"))];
        store
            .submit(rename(authority, version, heading, Some(told.works)))
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(
            (told.works, told.instances),
            (
                changed(&works, &versions(&store, "works")),
                changed(&instances, &versions(&store, "instances")),
            ),
            "{authority:?}"
        );
        // Every Work is in a role, and the sample is of those Works.
        assert!(told.roles.iter().map(|role| role.works).sum::<usize>() >= told.works);
        assert!(told.roles.iter().all(|role| role.works <= told.works));
        assert_eq!(told.sample.len(), told.works.min(IMPACT_SAMPLE));
        assert!(told.sample.iter().all(|work| !work.roles.is_empty()));
        let subject =
            |role: &elzevir_app::authority_impact::ImpactRole| role.role == ImpactRoleName::Subject;
        on_both_sides +=
            usize::from(told.roles.iter().any(subject) && !told.roles.iter().all(subject));
    }
    assert!(on_both_sides > 20, "{on_both_sides} names on both sides");
}

#[test]
fn the_old_form_becomes_a_variant_on_both_sides_unless_it_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    // Person 2 is an even agent, so its record joins both sides.
    let (agent, subject) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT agent_id, subject_id FROM authority_nodes ORDER BY agent_id LIMIT 1",
                [],
                |row| Ok((AgentId(row.get(0)?), SubjectId(row.get(1)?))),
            )
        })
        .unwrap();
    let id = agent;
    let (agent, subject) = (
        LinkedAuthority::Agent(agent),
        LinkedAuthority::Subject(subject),
    );
    let heading = |c: &ElzevirStore| -> (String, i64) {
        let agent = AuthorityReader::agent(c, id).unwrap().unwrap();
        (agent.heading, agent.version)
    };
    let save = |changes: Vec<AgentChange>| {
        let (_, version) = heading(&store);
        store
            .submit(rename(agent, version, changes, None))
            .unwrap()
            .wait()
            .unwrap();
    };
    let (first, _) = heading(&store);
    save(vec![AgentChange::Heading("Andrade, Lucia".to_owned())]);
    for side in [agent, subject] {
        assert_eq!(variants(&store, side), std::slice::from_ref(&first));
    }
    // A form that is only a typing mistake can be forgotten.
    save(vec![
        AgentChange::Heading("Andrade, Lúcia Ferraz".to_owned()),
        AgentChange::DropOldForm(true),
    ]);
    assert_eq!(variants(&store, agent), std::slice::from_ref(&first));
    // Back to a form it had: a name is not a variant of itself, and none is repeated.
    save(vec![AgentChange::Heading(first.clone())]);
    assert_eq!(variants(&store, agent), ["Andrade, Lúcia Ferraz"]);
    save(vec![AgentChange::Heading(first)]);
    for side in [agent, subject] {
        assert_eq!(variants(&store, side), ["Andrade, Lúcia Ferraz"]);
    }
}

#[test]
fn a_reach_that_changed_since_the_preview_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let agent = LinkedAuthority::Agent(AgentId(1));
    let told = impact(&store, agent).works;
    let person = store.agent(AgentId(1)).unwrap().unwrap();
    let number = person.heading.rsplit(' ').next().unwrap().parse().unwrap();
    add(
        &store,
        "Obra que chegou depois",
        vec![contribution(number, Some("aut"))],
        Vec::new(),
    );
    let refused = store
        .submit(rename(
            agent,
            person.version,
            vec![AgentChange::Heading("Outro nome".to_owned())],
            Some(told),
        ))
        .unwrap()
        .wait()
        .unwrap_err();
    let expected = CatalogRefusal::ReachChanged {
        read: told,
        current: told + 1,
    };
    assert!(
        format!("{refused:?}").contains(&format!("{expected:?}")),
        "{refused:?}"
    );
    assert_eq!(
        store.agent(AgentId(1)).unwrap().unwrap().heading,
        person.heading
    );
}

#[test]
fn what_else_shows_the_name_is_counted_without_a_patron_s_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let agent = LinkedAuthority::Agent(AgentId(1));
    let none = impact(&store, agent);
    assert_eq!((none.subscriptions, none.orders, none.lists), (0, 0, 0));
    store.shutdown().unwrap();
    sql(
        &dir,
        "PRAGMA foreign_keys = OFF;
         CREATE TEMP TABLE named AS SELECT i.id FROM instances i
             JOIN contributions c ON c.work_id = i.work_id WHERE c.agent_id = 1 LIMIT 1;
         INSERT INTO record_lists (id, patron_id, name, sort, created_at, changed_at)
             VALUES (1, NULL, 'Novidades', 'title', 0, 0), (2, NULL, 'Vazia', 'title', 0, 0),
                    (3, 77, 'De leitura', 'title', 0, 0);
         INSERT INTO record_list_entries (list_id, instance_id, added_at)
             SELECT 1, id, 0 FROM named UNION SELECT 3, id, 0 FROM named;
         INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date,
                 closed)
             SELECT 1, id, 1, 1, 1, 1, 0, 0, 0, 0, 0, '2026-01-01', '2026-01-01', 0 FROM named
             UNION SELECT 2, id, 1, 1, 1, 1, 0, 0, 0, 0, 0, '2026-01-01', '2026-01-01', 1
             FROM named;",
    );
    let store = open(&dir);
    let told = impact(&store, agent);
    assert_eq!((told.subscriptions, told.orders, told.lists), (1, 0, 1));
    assert!(
        AuthorityReader::impact(
            &store,
            LinkedAuthority::Agent(AgentId(9999)),
            ImpactScope::Correction
        )
        .unwrap()
        .is_none()
    );
}

/// A merge moves the links of its own side only, and its preview counts those.
#[test]
fn the_preview_of_a_merge_counts_the_works_whose_links_it_moves() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let named = |id: i64| {
        AuthorityReader::impact(
            &store,
            LinkedAuthority::Agent(AgentId(id)),
            ImpactScope::Merge,
        )
        .unwrap()
        .unwrap()
    };
    // Two agents without a record, so nothing but the links is at stake.
    for (from, into) in [(1, 3), (5, 7), (9, 11)] {
        let told = named(from);
        assert!(
            told.roles
                .iter()
                .all(|role| role.role != ImpactRoleName::Subject)
        );
        let contributions = |id: i64| -> usize {
            store
                .readers()
                .read(|c| {
                    c.query_row(
                        "SELECT count(DISTINCT work_id) FROM contributions WHERE agent_id = ?1",
                        [id],
                        |row| row.get::<_, i64>(0),
                    )
                })
                .map(|n: i64| usize::try_from(n).unwrap())
                .unwrap()
        };
        assert_eq!(told.works, contributions(from));
        let both = store
            .named_by_both(MergedPair::Agents {
                from: AgentId(from),
                into: AgentId(into),
            })
            .unwrap();
        let kept = contributions(into);
        let version = |id: i64| store.agent(AgentId(id)).unwrap().unwrap().version;
        let merge = AuthorityMerge {
            pair: MergedPair::Agents {
                from: AgentId(from),
                into: AgentId(into),
            },
            from_version: version(from),
            into_version: version(into),
        };
        store
            .submit(WriteCommand::Catalog(CatalogCommand::MergeAuthorities(
                Box::new(merge),
            )))
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(contributions(into), kept + told.works - both);
    }
}
