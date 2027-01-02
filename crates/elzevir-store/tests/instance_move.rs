// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.move_instance` on the real store (docs/specs/catalog/moving.md, §4).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal, ItemData, ItemNotes, ItemStatus,
    NewContribution, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::editing::Edit;
use elzevir_app::expression::NewWorkKind;
use elzevir_app::instance_move::{EmptiedWork, InstanceMove, Removed};
use elzevir_app::listing::FamilyHead;
use elzevir_app::worklist::SavedListChange;
use elzevir_domain::catalog::{AgentKind, HubId, InstanceId, WorkId};
use elzevir_domain::statement::{Description, Statement, Value};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::params;

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        catalog(
            &store,
            CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }]),
        );
    }
    store
}

fn submit(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(WriteCommand::Catalog(command)).unwrap().wait()
}

fn catalog(store: &ElzevirStore, command: CatalogCommand) -> CatalogOutput {
    match submit(store, command) {
        Ok(WriteOutput::Catalog(output)) => output,
        other => panic!("{other:?}"),
    }
}

fn new_record(title: &str, author: &str) -> NewRecord {
    NewRecord {
        work_title: title.to_owned(),
        // A statement and a class of the Work, which go with it when it is removed.
        work_description: Description {
            classes: vec!["Text".to_owned()],
            statements: vec![Statement {
                property: "originDate".to_owned(),
                value: Value::Literal {
                    text: "1899".to_owned(),
                    language: None,
                },
            }],
        },
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: vec![NewContribution {
            kind: AgentKind::Person,
            heading: author.to_owned(),
            role: Some("aut".to_owned()),
            role_term: None,
            primary: true,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }],
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    }
}

fn add(store: &ElzevirStore, title: &str, author: &str) -> (WorkId, InstanceId) {
    match catalog(
        store,
        CatalogCommand::AddRecord(Box::new(new_record(title, author))),
    ) {
        CatalogOutput::Record { work, instance, .. } => (work, instance),
        other => panic!("{other:?}"),
    }
}

fn beside(store: &ElzevirStore, kind: NewWorkKind, of: WorkId, title: &str) -> CatalogOutput {
    let command = match kind.edit(of, new_record(title, "Assis, Machado de")) {
        Edit::NewExpression(new) => CatalogCommand::AddExpression(new),
        Edit::NewRelatedWork(new) => CatalogCommand::AddRelatedWork(new),
        other => panic!("{other:?}"),
    };
    catalog(store, command)
}

fn item(store: &ElzevirStore, instance: InstanceId) {
    let item = ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: Some("000123".to_owned()),
        inventory_number: None,
        home_branch: "B1".to_owned(),
        holding_branch: "B1".to_owned(),
        item_type: "P1".to_owned(),
        call_number: Some("869 A1".to_owned()),
        location: None,
        collection: None,
        price: None,
        replacement_price: None,
        copy_number: None,
        status: ItemStatus::default(),
        acquired_on: None,
        notes: ItemNotes::default(),
        origin: elzevir_app::catalog::ItemOrigin::default(),
    };
    catalog(
        store,
        CatalogCommand::AddItem(Box::new(NewItem { instance, item })),
    );
}

fn version(store: &ElzevirStore, instance: InstanceId) -> i64 {
    count(
        store,
        &format!(
            "SELECT row_version FROM instances WHERE id = {}",
            instance.0
        ),
    )
}

fn count(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

fn movement(
    store: &ElzevirStore,
    instance: InstanceId,
    to: WorkId,
    emptied: EmptiedWork,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    submit(
        store,
        CatalogCommand::MoveInstance(InstanceMove {
            instance,
            version: version(store, instance),
            to,
            emptied,
        }),
    )
}

fn moved(store: &ElzevirStore, instance: InstanceId, to: WorkId, emptied: EmptiedWork) -> Removed {
    match movement(store, instance, to, emptied) {
        Ok(WriteOutput::Catalog(CatalogOutput::InstanceMoved { removed, .. })) => removed,
        other => panic!("{other:?}"),
    }
}

fn refusal(result: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> CatalogRefusal {
    match result {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(refusal))) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_instance_moves_with_its_items_and_the_emptied_work_stays_when_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (wrong, instance) = add(&store, "Dom Casmurro", "Desconhecido");
    let (right, _) = add(&store, "Dom Casmurro", "Assis, Machado de");
    item(&store, instance);
    let before = version(&store, instance);

    assert_eq!(
        moved(&store, instance, right, EmptiedWork::Keep),
        Removed::Nothing
    );

    // Items 14 and 16: the Instance follows the Work, with a new version and its Item.
    let view = store.instance(instance).unwrap().unwrap();
    assert_eq!(view.work, right);
    assert_eq!(version(&store, instance), before + 1);
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM items WHERE instance_id = {}",
                instance.0
            )
        ),
        1
    );
    // Item 15: kept, the Work stays without Instances.
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM works w WHERE id = {} AND NOT EXISTS
                 (SELECT 1 FROM instances WHERE work_id = w.id)",
                wrong.0
            )
        ),
        1
    );
    // Item 17: the history of the Instance and of both Works names the move.
    for (kind, id) in [(3, instance.0), (2, wrong.0), (2, right.0)] {
        let logged: String = store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT a.command FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                     WHERE e.entity_kind = ?1 AND e.entity_id = ?2 ORDER BY a.seq DESC LIMIT 1",
                    params![kind, id],
                    |row| row.get(0),
                )
            })
            .unwrap();
        assert!(logged.contains("MoveInstance"), "{kind} {id}: {logged}");
    }
}

#[test]
fn removing_the_emptied_work_keeps_its_authorities_and_forgets_its_statements_and_lists() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (wrong, instance) = add(&store, "Dom Casmurro", "Desconhecido");
    let (right, _) = add(&store, "Dom Casmurro", "Assis, Machado de");
    catalog(
        &store,
        CatalogCommand::ChangeSavedList(SavedListChange::Create {
            name: "Revisar".to_owned(),
            heads: vec![FamilyHead::Work(wrong), FamilyHead::Work(right)],
        }),
    );
    let of_work = |sql: &str| count(&store, &sql.replace("{w}", &wrong.0.to_string()));
    assert_eq!(
        of_work("SELECT count(*) FROM statements WHERE subject_kind = 2 AND subject_id = {w}"),
        1
    );

    assert_eq!(
        moved(&store, instance, right, EmptiedWork::Remove),
        Removed::Work
    );

    assert_eq!(of_work("SELECT count(*) FROM works WHERE id = {w}"), 0);
    assert_eq!(
        of_work("SELECT count(*) FROM contributions WHERE work_id = {w}"),
        0
    );
    assert_eq!(
        of_work("SELECT count(*) FROM statements WHERE subject_kind = 2 AND subject_id = {w}"),
        0
    );
    assert_eq!(
        of_work("SELECT count(*) FROM entity_classes WHERE subject_kind = 2 AND subject_id = {w}"),
        0
    );
    assert_eq!(
        of_work("SELECT count(*) FROM saved_list_families WHERE head = 'w{w}'"),
        0
    );
    assert_eq!(count(&store, "SELECT count(*) FROM saved_list_families"), 1);
    // The agent stays, without Works: authorities are shared.
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM agents WHERE heading = 'Desconhecido'"
        ),
        1
    );
}

#[test]
fn the_hub_goes_with_its_last_work() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (original, first) = add(&store, "Dom Casmurro", "Assis, Machado de");
    let CatalogOutput::ExpressionAdded {
        hub,
        work: expression,
        instance: second,
        ..
    } = beside(
        &store,
        NewWorkKind::Expression,
        original,
        "Dom Casmurro (revisto)",
    )
    else {
        panic!("not an expression");
    };
    let (elsewhere, _) = add(&store, "Memórias póstumas", "Assis, Machado de");

    // One Work of two leaves: the Hub stays with the other.
    assert_eq!(
        moved(&store, second, elsewhere, EmptiedWork::Remove),
        Removed::Work
    );
    assert_eq!(
        count(
            &store,
            &format!("SELECT count(*) FROM works WHERE id = {}", expression.0)
        ),
        0
    );
    // The last one: the Hub goes too.
    assert_eq!(
        moved(&store, first, elsewhere, EmptiedWork::Remove),
        Removed::WorkAndHub(HubId(hub.0))
    );
    assert_eq!(
        count(
            &store,
            &format!("SELECT count(*) FROM hubs WHERE id = {}", hub.0)
        ),
        0
    );
}

#[test]
fn remove_is_ignored_while_the_work_keeps_other_instances() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (wrong, instance) = add(&store, "Dom Casmurro", "Desconhecido");
    let (right, _) = add(&store, "Dom Casmurro", "Assis, Machado de");
    let CatalogOutput::InstanceAdded { .. } = catalog(
        &store,
        CatalogCommand::AddInstance(Box::new(elzevir_app::catalog::NewInstanceOfWork {
            work: wrong,
            instance: NewInstance {
                title: "Dom Casmurro (2a ed.)".to_owned(),
                ..NewInstance::default()
            },
            source: None,
        })),
    ) else {
        panic!("no instance");
    };

    assert_eq!(
        moved(&store, instance, right, EmptiedWork::Remove),
        Removed::Nothing
    );
    assert_eq!(
        count(
            &store,
            &format!("SELECT count(*) FROM works WHERE id = {}", wrong.0)
        ),
        1
    );
}

#[test]
fn refusals_write_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (original, instance) = add(&store, "Dom Casmurro", "Assis, Machado de");
    let (other, _) = add(&store, "Memórias póstumas", "Assis, Machado de");
    // A translation names the original (bf:translationOf), so the original cannot go.
    beside(
        &store,
        NewWorkKind::Translation,
        original,
        "Dom Casmurro (English)",
    );
    let before = version(&store, instance);

    assert_eq!(
        refusal(movement(&store, instance, original, EmptiedWork::Keep)),
        CatalogRefusal::InstanceAlreadyThere(original)
    );
    assert_eq!(
        refusal(movement(&store, instance, WorkId(999), EmptiedWork::Keep)),
        CatalogRefusal::UnknownWork(WorkId(999))
    );
    assert_eq!(
        refusal(submit(
            &store,
            CatalogCommand::MoveInstance(InstanceMove {
                instance: InstanceId(999),
                version: 1,
                to: other,
                emptied: EmptiedWork::Keep,
            }),
        )),
        CatalogRefusal::UnknownInstance(InstanceId(999))
    );
    assert_eq!(
        refusal(submit(
            &store,
            CatalogCommand::MoveInstance(InstanceMove {
                instance,
                version: before - 1,
                to: other,
                emptied: EmptiedWork::Keep,
            }),
        )),
        CatalogRefusal::Stale {
            read: before - 1,
            current: before
        }
    );
    assert_eq!(
        refusal(movement(&store, instance, other, EmptiedWork::Remove)),
        CatalogRefusal::WorkStillRelated(original)
    );
    assert_eq!(store.instance(instance).unwrap().unwrap().work, original);
    assert_eq!(version(&store, instance), before);

    // The dialog reads why "Yes" is disabled (item 25).
    let moving = store.moving_instance(instance).unwrap().unwrap();
    assert!(moving.last && moving.related);
    assert_eq!(moving.from.agent.as_deref(), Some("Assis, Machado de"));
    assert_eq!(moving.items, 0);
}
