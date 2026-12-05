// SPDX-License-Identifier: GPL-3.0-or-later
//! "+ Work" as another expression in a Hub (docs/specs/catalog/record-creation.md, items
//! 23 to 28).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal, NewInstance, NewRecord};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::editing::Edit;
use elzevir_app::expression::NewWorkKind;
use elzevir_app::listing::{FamilyHead, browse};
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
        Edit::NewRecord(record) => CatalogCommand::AddRecord(record),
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
