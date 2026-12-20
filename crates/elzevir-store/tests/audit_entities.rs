// SPDX-License-Identifier: GPL-3.0-or-later
//! Every command of a desk script shows in the history of what it touched
//! (docs/specs/catalog/history.md, section 4).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, ItemData, NewInstance, NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, RenewRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn at(time: &str) -> Zoned {
    format!("{time}[America/Sao_Paulo]").parse().unwrap()
}

fn patron_fields(category: elzevir_domain::patron::PatronCategoryId) -> PatronFields {
    PatronFields {
        cardnumber: "000123".to_owned(),
        surname: "Silva".to_owned(),
        first_name: Some("Ana".to_owned()),
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: elzevir_domain::catalog::BranchId(1),
        category,
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    }
}

fn record() -> NewRecord {
    NewRecord {
        work_title: "Dom Casmurro".to_owned(),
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
            title: "Dom Casmurro".to_owned(),
            ..NewInstance::default()
        },
    }
}

/// How many `audit_log` entries the history of `entity` holds.
fn history_rows(store: &ElzevirStore, entity: AuditEntity, id: i64) -> i64 {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM audit_entities WHERE entity_kind = ?1 AND entity_id = ?2",
                [entity.number(), id],
                |row| row.get(0),
            )
        })
        .unwrap()
}

/// A store with a branch, an item type, a category, a patron and an Item `0042`: the
/// category, the patron, the record and the Item are four commands in some history.
struct Desk {
    store: ElzevirStore,
    category: elzevir_domain::patron::PatronCategoryId,
    patron: PatronId,
    item: elzevir_domain::catalog::ItemId,
}

fn desk(dir: &tempfile::TempDir) -> Desk {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // The codes touch no entity with a history: the script starts after them.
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
        );
    }
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2026, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(patron_fields(category)))),
    ) else {
        panic!("no patron");
    };
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record()))),
    ) else {
        panic!("no record");
    };
    let WriteOutput::Catalog(CatalogOutput::Item(item)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                barcode: Some("0042".to_owned()),
                ..ItemData::new("B1", "P1")
            },
        }))),
    ) else {
        panic!("no item");
    };
    Desk {
        store,
        category,
        patron,
        item,
    }
}

#[test]
fn every_command_of_a_desk_script_is_in_some_history() {
    let dir = tempfile::tempdir().unwrap();
    let Desk {
        store,
        category,
        patron,
        item,
    } = desk(&dir);
    let script = [
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [
                ("maxissueqty", "5"),
                ("issuelength", "14"),
                ("renewalsallowed", "2"),
            ]
            .iter()
            .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
            .collect(),
        })),
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron,
            barcode: "0042".to_owned(),
            desk: elzevir_domain::catalog::BranchId(1),
            on_site: false,
            confirmed: false,
            at: at("2026-03-02T10:00:00"),
        })),
        WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
            barcode: "0042".to_owned(),
            override_limit: false,
            at: at("2026-03-05T10:00:00"),
            by_patron: None,
            base: RenewalBase::DueDate,
        })),
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0042".to_owned(),
            desk: elzevir_domain::catalog::BranchId(1),
            at: at("2026-03-10T10:00:00"),
            record_local_use: false,
        })),
        WriteCommand::Patrons(PatronCommand::View(patron)),
    ];
    for command in script {
        submit(&store, command);
    }
    // Every command after the codes is in at least one history, and no history holds
    // anything else.
    let (commands, in_histories): (i64, i64) = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT (SELECT count(*) FROM audit_log WHERE kind <> 'catalog.name_codes'),
                        (SELECT count(DISTINCT audit_seq) FROM audit_entities)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap();
    assert_eq!(commands, 9);
    assert_eq!(in_histories, commands);
    // The patron's: added, lent, renewed, returned, opened.
    assert_eq!(history_rows(&store, AuditEntity::Patron, patron.0), 5);
    // The Item's: added, lent, renewed, returned.
    assert_eq!(history_rows(&store, AuditEntity::Item, item.0), 4);
    assert_eq!(
        history_rows(&store, AuditEntity::PatronCategory, category.0),
        1
    );
    assert_eq!(
        history_rows(
            &store,
            AuditEntity::CirculationRules,
            elzevir_app::audit_entities::RULES
        ),
        1
    );
    // A patron that does not exist has no history.
    assert_eq!(history_rows(&store, AuditEntity::Patron, PatronId(99).0), 0);
}
