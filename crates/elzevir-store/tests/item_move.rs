// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.move_item` on the real store (docs/specs/catalog/moving.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal, ItemData, ItemNotes, ItemStatus,
    NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::item_move::ItemMove;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::params;

const AT: &str = "2026-11-20T10:00:00-03:00[America/Sao_Paulo]";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn catalog(store: &ElzevirStore, command: CatalogCommand) -> CatalogOutput {
    match submit(store, WriteCommand::Catalog(command)) {
        Ok(WriteOutput::Catalog(output)) => output,
        other => panic!("{other:?}"),
    }
}

fn record(store: &ElzevirStore, title: &str) -> InstanceId {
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
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    };
    match catalog(store, CatalogCommand::AddRecord(Box::new(record))) {
        CatalogOutput::Record { instance, .. } => instance,
        other => panic!("{other:?}"),
    }
}

fn item(store: &ElzevirStore, instance: InstanceId, barcode: &str) -> ItemId {
    let item = ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: Some(barcode.to_owned()),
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
    match catalog(
        store,
        CatalogCommand::AddItem(Box::new(NewItem { instance, item })),
    ) {
        CatalogOutput::Item(item) => item,
        other => panic!("{other:?}"),
    }
}

struct Library {
    store: ElzevirStore,
    branch: BranchId,
    patron: PatronId,
    source: InstanceId,
    destination: InstanceId,
}

fn library(dir: &tempfile::TempDir) -> Library {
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
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "1".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    let values = [
        ("reservesallowed", "5"),
        // Items on the shelf may be held, as at the oracle's MAIN (holds.md, item 4.8).
        ("onshelfholds", "1"),
        ("holds_per_record", "2"),
        ("maxissueqty", "5"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    )
    .unwrap();
    let source = record(&store, "Dom Casmurro");
    let destination = record(&store, "Dom Casmurro (2a ed.)");
    Library {
        store,
        branch,
        patron,
        source,
        destination,
    }
}

impl Library {
    fn hold(&self, barcode: &str, level: HoldLevel) {
        let request = HoldRequest {
            exception: None,
            patron: self.patron,
            barcode: barcode.to_owned(),
            level,
            pickup: self.branch,
            from: None,
            until: None,
            note: None,
            at: AT.parse().unwrap(),
            send: None,
            by_patron: false,
        };
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(request)),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(_))) => {}
            other => panic!("{other:?}"),
        }
    }

    fn value(&self, sql: &str, id: i64) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, params![id], |row| row.get(0)))
            .unwrap()
    }

    fn version(&self, item: ItemId) -> i64 {
        self.value("SELECT row_version FROM items WHERE id = ?1", item.0)
    }

    fn move_item(&self, item: ItemId, to: InstanceId) -> Result<WriteOutput, WriteRefusal> {
        let movement = ItemMove {
            item,
            version: self.version(item),
            to,
        };
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::MoveItem(movement)),
        )
        .map_err(|failed| match failed {
            CommandFailed::Rejected(refusal) => refusal,
            other => panic!("{other:?}"),
        })
    }
}

#[test]
fn an_item_moves_with_its_own_holds_and_both_records_change() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let moved = item(&library.store, library.source, "0001");
    let stays = item(&library.store, library.source, "0002");
    library.hold("0001", HoldLevel::Item);
    library.hold("0002", HoldLevel::Record);
    let instance_version =
        |id: InstanceId| library.value("SELECT row_version FROM instances WHERE id = ?1", id.0);
    let before = (
        instance_version(library.source),
        instance_version(library.destination),
        library.version(moved),
    );
    let output = library.move_item(moved, library.destination).unwrap();
    assert_eq!(
        output,
        WriteOutput::Catalog(CatalogOutput::ItemMoved {
            item: moved,
            from: library.source,
            to: library.destination,
            holds: 1,
        })
    );
    let instance_of = |item: ItemId| {
        InstanceId(library.value("SELECT instance_id FROM items WHERE id = ?1", item.0))
    };
    assert_eq!(instance_of(moved), library.destination);
    assert_eq!(instance_of(stays), library.source);
    // The item-level hold follows the Item; the record-level hold stays (item 2).
    let holds_on = |instance: InstanceId| {
        library.value(
            "SELECT count(*) FROM holds WHERE instance_id = ?1",
            instance.0,
        )
    };
    assert_eq!(holds_on(library.destination), 1);
    assert_eq!(holds_on(library.source), 1);
    assert_eq!(
        library.value("SELECT instance_id FROM holds WHERE item_id = ?1", moved.0),
        library.destination.0
    );
    // Both records and the Item get new versions (items 1 and 3).
    assert_eq!(instance_version(library.source), before.0 + 1);
    assert_eq!(instance_version(library.destination), before.1 + 1);
    assert_eq!(library.version(moved), before.2 + 1);
    // The history of the Item and of both Instances names the move (item 4).
    for (kind, id) in [
        (4, moved.0),
        (3, library.source.0),
        (3, library.destination.0),
    ] {
        let logged = library
            .store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT a.command FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
                     WHERE e.entity_kind = ?1 AND e.entity_id = ?2 ORDER BY a.seq DESC LIMIT 1",
                    params![kind, id],
                    |row| row.get::<_, String>(0),
                )
            })
            .unwrap();
        assert!(logged.contains("MoveItem"), "{kind} {id}: {logged}");
    }
}

#[test]
fn a_move_is_refused_with_nothing_written() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let item_id = item(&library.store, library.source, "0001");
    let refusal = |refusal| WriteRefusal::Catalog(refusal);
    assert_eq!(
        library.move_item(item_id, library.source),
        Err(refusal(CatalogRefusal::ItemAlreadyThere(library.source)))
    );
    assert_eq!(
        library.move_item(item_id, InstanceId(999)),
        Err(refusal(CatalogRefusal::UnknownInstance(InstanceId(999))))
    );
    let unknown = ItemMove {
        item: ItemId(999),
        version: 1,
        to: library.destination,
    };
    assert_eq!(
        submit(
            &library.store,
            WriteCommand::Catalog(CatalogCommand::MoveItem(unknown))
        ),
        Err(CommandFailed::Rejected(refusal(
            CatalogRefusal::UnknownItem(ItemId(999))
        )))
    );
    let stale = ItemMove {
        item: item_id,
        version: library.version(item_id) - 1,
        to: library.destination,
    };
    assert!(matches!(
        submit(
            &library.store,
            WriteCommand::Catalog(CatalogCommand::MoveItem(stale))
        ),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::Stale { .. }
        )))
    ));
    assert_eq!(
        library.value("SELECT instance_id FROM items WHERE id = ?1", item_id.0),
        library.source.0
    );
}
