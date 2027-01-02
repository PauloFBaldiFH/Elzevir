// SPDX-License-Identifier: GPL-3.0-or-later
//! The "available now" filter follows circulation: every command that changes whether an
//! Item can be lent reindexes its Instance in the same transaction
//! (docs/specs/catalog/advanced-search.md, items 32 and 33).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn read(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

/// The reindex effects of `instance` written so far.
fn reindexed(store: &ElzevirStore, instance: InstanceId) -> i64 {
    read(
        store,
        &format!(
            "SELECT count(*) FROM effect_outbox WHERE kind = 'catalog.reindex_instance'
             AND json_extract(payload, '$.instance') = {}",
            instance.0
        ),
    )
}

fn at(time: &str) -> Zoned {
    format!("{time}[America/Sao_Paulo]").parse().unwrap()
}

struct Library {
    store: ElzevirStore,
    branch: BranchId,
    patron: PatronId,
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
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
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
            cardnumber: "000123".to_owned(),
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
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [("maxissueqty", "5"), ("issuelength", "14")]
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    )
    .unwrap();
    Library {
        store,
        branch,
        patron,
    }
}

impl Library {
    /// A fictional record with one Item of `barcode`.
    fn record(&self, title: &str, barcode: &str) -> InstanceId {
        let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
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
            }))),
        ) else {
            panic!("no record");
        };
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "B1".to_owned(),
                    holding_branch: "B1".to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
        instance
    }

    fn lend(&self, barcode: &str) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: self.patron,
                barcode: barcode.to_owned(),
                desk: self.branch,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: at("2026-11-19T10:00:00-03:00"),
            })),
        )
    }

    fn give_back(&self, barcode: &str) {
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.branch,
                at: at("2026-11-20T10:00:00-03:00"),
                returned: None,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        );
        assert!(
            matches!(
                done,
                Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(_)))
            ),
            "{done:?}"
        );
    }

    fn set_status(&self, barcode: &str, kind: StatusKind, from: i64, to: i64) {
        let item = read(
            &self.store,
            &format!("SELECT id FROM items WHERE barcode = '{barcode}'"),
        );
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetItemStatus(ItemStatusChange {
                desk: None,
                item: ItemId(item),
                kind,
                from,
                to,
                at: at("2026-11-21T10:00:00-03:00"),
                price: None,
            })),
        )
        .unwrap();
    }

    fn notes(&self) -> i64 {
        read(&self.store, "SELECT count(*) FROM availability_changes")
    }
}

#[test]
fn checkout_checkin_and_status_reindex_the_items_instance_once() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let lent = library.record("O farol de vidro", "0001");
    let other = library.record("Cartas do cais", "0002");
    let other_before = reindexed(&library.store, other);

    let before = reindexed(&library.store, lent);
    assert!(matches!(
        library.lend("0001"),
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_)))
    ));
    assert_eq!(reindexed(&library.store, lent), before + 1, "checkout");
    assert_eq!(library.notes(), 0, "the notes are emptied by the command");

    let before = reindexed(&library.store, lent);
    library.give_back("0001");
    assert_eq!(reindexed(&library.store, lent), before + 1, "check-in");
    assert_eq!(library.notes(), 0);

    let before = reindexed(&library.store, lent);
    library.set_status("0001", StatusKind::Damaged, 0, 1);
    assert_eq!(reindexed(&library.store, lent), before + 1, "damaged");
    library.set_status("0001", StatusKind::Damaged, 1, 0);
    assert_eq!(reindexed(&library.store, lent), before + 2, "repaired");
    assert_eq!(library.notes(), 0);

    // The other record's Item never moved.
    assert_eq!(reindexed(&library.store, other), other_before);
}

#[test]
fn a_refused_checkout_leaves_no_reindex_and_no_note() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let instance = library.record("O farol de vidro", "0001");
    // A withdrawn Item cannot be lent at all (Koha: `IsWithdrawn`).
    library.set_status("0001", StatusKind::Withdrawn, 0, 1);
    let before = reindexed(&library.store, instance);
    let refused = library.lend("0001");
    assert!(
        matches!(refused, Err(CommandFailed::Rejected(_))),
        "{refused:?}"
    );
    assert_eq!(reindexed(&library.store, instance), before);
    assert_eq!(library.notes(), 0);
}
