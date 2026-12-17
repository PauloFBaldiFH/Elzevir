// SPDX-License-Identifier: GPL-3.0-or-later
//! "+ Work" as another expression in a Hub (docs/specs/catalog/record-creation.md, items
//! 23 to 28).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, NewContribution, NewInstance, NewRecord,
    NewSubject,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::editing::Edit;
use elzevir_app::expression::NewWorkKind;
use elzevir_app::listing::{FamilyHead, browse};
use elzevir_app::reports::{ReportReader, studio::Cell};
use elzevir_domain::catalog::{AgentKind, SubjectKind};
use elzevir_domain::catalog::{InstanceId, WorkId, WorkRelationKind};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::params;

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

fn record(title: &str) -> NewRecord {
    NewRecord {
        work_title: title.to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: elzevir_app::catalog::RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    }
}

fn add(store: &ElzevirStore, title: &str) -> (WorkId, InstanceId) {
    match submit(store, CatalogCommand::AddRecord(Box::new(record(title)))) {
        Ok(WriteOutput::Catalog(CatalogOutput::Record { work, instance, .. })) => (work, instance),
        other => panic!("unexpected {other:?}"),
    }
}

/// Submits what the screen would for `kind` beside `of`.
fn beside(store: &ElzevirStore, kind: NewWorkKind, of: WorkId, title: &str) -> CatalogOutput {
    let command = match kind.edit(of, record(title)) {
        Edit::NewExpression(new) => CatalogCommand::AddExpression(new),
        Edit::NewRelatedWork(new) => CatalogCommand::AddRelatedWork(new),
        other => panic!("unexpected {other:?}"),
    };
    match submit(store, command) {
        Ok(WriteOutput::Catalog(output)) => output,
        other => panic!("unexpected {other:?}"),
    }
}

fn versions(store: &ElzevirStore, work: WorkId, instance: InstanceId) -> (i64, i64) {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT works.row_version, instances.row_version FROM works
                 JOIN instances ON instances.work_id = works.id
                 WHERE works.id = ?1 AND instances.id = ?2",
                params![work.0, instance.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap()
}

fn count(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

#[test]
fn a_first_expression_creates_the_hub_and_the_stored_work_joins_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (original, instance) = add(&store, "Mistress of the game");
    let before = versions(&store, original, instance);

    let CatalogOutput::ExpressionAdded {
        hub,
        hub_title,
        work,
        ..
    } = beside(
        &store,
        NewWorkKind::Translation,
        original,
        "A senhora do jogo",
    )
    else {
        panic!("not an expression");
    };
    // The Hub takes the stored Work's title.
    assert_eq!(hub_title, "Mistress of the game");
    let after = versions(&store, original, instance);
    assert_eq!((after.0, after.1), (before.0 + 1, before.1 + 1));

    // One family, the Hub's, holding both Works; the stored one first.
    let page = browse(&store, None).unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].cursor.head, FamilyHead::Hub(hub));
    let works: Vec<WorkId> = page.rows[0].works.iter().map(|w| w.id).collect();
    assert_eq!(works, [original, work]);

    // The translation names its original (bf:translationOf).
    let relation: (i64, i64) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT kind, related_work_id FROM work_relations WHERE work_id = ?1",
                params![work.0],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!(
        relation,
        (
            i64::from(WorkRelationKind::TranslationOf.code()),
            original.0
        )
    );
    let report = store.inventory_preview(
        "SELECT work_id,relation_property,related_work_id FROM work_relations_v1 ORDER BY work_id,relation_position",0
    ).unwrap();
    assert_eq!(
        report.rows,
        [vec![
            Some(Cell::Integer(work.0)),
            Some(Cell::Text("translationOf".into())),
            Some(Cell::Integer(original.0)),
        ]]
    );
    let by_target =
        "SELECT work_id FROM works_v1 WHERE has_any_related_work(work_id,:value) ORDER BY work_id";
    assert_eq!(
        store.inventory_preview(by_target, original.0).unwrap().rows,
        [vec![Some(Cell::Integer(work.0))]]
    );
    assert!(
        store
            .inventory_preview(by_target, work.0)
            .unwrap()
            .rows
            .is_empty()
    );
    let by_kind = format!(
        "SELECT work_id FROM works_v1 WHERE has_work_relation(work_id,{},:value) ORDER BY work_id",
        original.0
    );
    assert_eq!(
        store.inventory_preview(&by_kind, 1).unwrap().rows,
        [vec![Some(Cell::Integer(work.0))]]
    );
    assert!(
        store
            .inventory_preview(&by_kind, 3)
            .unwrap()
            .rows
            .is_empty()
    );
}

#[test]
fn a_later_expression_joins_the_same_hub_and_keeps_its_title() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (original, _) = add(&store, "Mistress of the game");
    let CatalogOutput::ExpressionAdded {
        hub, work: first, ..
    } = beside(
        &store,
        NewWorkKind::Expression,
        original,
        "Mistress of the game (rev.)",
    )
    else {
        panic!("not an expression");
    };
    // Asked from the second Work of the Hub: the same Hub, no other.
    let CatalogOutput::ExpressionAdded {
        hub: again,
        hub_title,
        ..
    } = beside(
        &store,
        NewWorkKind::Translation,
        first,
        "La dueña del juego",
    )
    else {
        panic!("not an expression");
    };
    assert_eq!(again, hub);
    assert_eq!(hub_title, "Mistress of the game");
    assert_eq!(count(&store, "SELECT count(*) FROM hubs"), 1);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM works WHERE hub_id IS NOT NULL"
        ),
        3
    );
    // A plain expression names no relation; only the translation does.
    assert_eq!(count(&store, "SELECT count(*) FROM work_relations"), 1);
}

#[test]
fn a_related_work_is_a_family_of_its_own_with_its_relation() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (original, _) = add(&store, "Mistress of the game");
    let CatalogOutput::Record { work, .. } = beside(
        &store,
        NewWorkKind::Related(WorkRelationKind::ContinuationOf),
        original,
        "Mistress of the game, part two",
    ) else {
        panic!("not a record");
    };
    assert_eq!(count(&store, "SELECT count(*) FROM hubs"), 0);
    let heads: Vec<FamilyHead> = browse(&store, None)
        .unwrap()
        .rows
        .into_iter()
        .map(|row| row.cursor.head)
        .collect();
    assert_eq!(heads, [FamilyHead::Work(original), FamilyHead::Work(work)]);
    assert_eq!(
        count(&store, "SELECT count(*) FROM work_relations WHERE kind = 5"),
        1
    );
}

#[test]
fn an_expression_of_an_unknown_work_is_refused_with_nothing_written() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let missing = WorkId(41);
    let Edit::NewExpression(new) = NewWorkKind::Expression.edit(missing, record("Orphan")) else {
        panic!("an expression goes to the Hub");
    };
    match submit(&store, CatalogCommand::AddExpression(new)) {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::UnknownWork(work)))) => {
            assert_eq!(work, missing);
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(count(&store, "SELECT count(*) FROM hubs"), 0);
    assert_eq!(count(&store, "SELECT count(*) FROM works"), 0);
}

fn with_authorities(title: &str) -> NewRecord {
    let mut record = record(title);
    record.contributions = vec![NewContribution {
        kind: AgentKind::Person,
        heading: "Sheldon, Sidney, 1917-2007".to_owned(),
        role: None,
        role_term: None,
        primary: true,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }];
    record.subjects = vec![NewSubject {
        kind: SubjectKind::Topic,
        heading: "Ficção americana".to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }];
    record
}

#[test]
fn a_new_work_beside_a_stored_one_names_its_same_authorities() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    // Imported, so its headings are agents of their own occurrence.
    let mut stored = with_authorities("Mistress of the game");
    stored.instance.origin = Some("koha".to_owned());
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { work: original, .. })) =
        submit(&store, CatalogCommand::AddRecord(Box::new(stored)))
    else {
        panic!("not stored");
    };
    for kind in [
        NewWorkKind::Translation,
        NewWorkKind::Related(WorkRelationKind::ContinuationOf),
    ] {
        let command = match kind.edit(original, with_authorities("Beside")) {
            Edit::NewExpression(new) => CatalogCommand::AddExpression(new),
            Edit::NewRelatedWork(new) => CatalogCommand::AddRelatedWork(new),
            other => panic!("unexpected {other:?}"),
        };
        submit(&store, command).unwrap();
    }
    // One agent and one subject, named by the three Works.
    assert_eq!(count(&store, "SELECT count(*) FROM agents"), 1);
    assert_eq!(count(&store, "SELECT count(*) FROM subjects"), 1);
    assert_eq!(
        count(&store, "SELECT count(DISTINCT work_id) FROM contributions"),
        3
    );
    // A heading the stored Work does not have is an authority of its own.
    let mut other = with_authorities("Other");
    other.contributions[0].heading = "Bagshawe, Tilly".to_owned();
    let Edit::NewRelatedWork(new) =
        NewWorkKind::Related(WorkRelationKind::PartOf).edit(original, other)
    else {
        panic!("related");
    };
    submit(&store, CatalogCommand::AddRelatedWork(new)).unwrap();
    assert_eq!(count(&store, "SELECT count(*) FROM agents"), 2);
}

#[test]
fn a_related_work_of_an_unknown_work_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let Edit::NewRelatedWork(new) =
        NewWorkKind::Related(WorkRelationKind::PartOf).edit(WorkId(9), record("Part"))
    else {
        panic!("related");
    };
    assert!(matches!(
        submit(&store, CatalogCommand::AddRelatedWork(new)),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::UnknownWork(_)
        )))
    ));
    assert_eq!(count(&store, "SELECT count(*) FROM works"), 0);
}
