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
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::holds::{HoldCancellation, HoldId, HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, RenewRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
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
        preferred_name: None,
        second_email: None,
        external_id: None,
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

/// The number of a hold `patron` places on the Item, and nothing after it.
fn hold(desk: &Desk, patron: PatronId, time: &str) -> HoldId {
    let WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed)) = submit(
        &desk.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            patron,
            barcode: "0042".to_owned(),
            level: HoldLevel::Record,
            pickup: elzevir_domain::catalog::BranchId(1),
            from: None,
            until: None,
            note: None,
            at: at(time),
            send: None,
            by_patron: false,
            exception: None,
        })),
    ) else {
        panic!("no hold");
    };
    placed.hold
}

/// B10 of the code audit: the hold of a second patron got the number of the ended hold of the
/// first, and its History showed what had been done to the other one.
#[test]
fn a_new_hold_never_gets_the_number_of_an_ended_one() {
    let dir = tempfile::tempdir().unwrap();
    let desk = desk(&dir);
    let rules = [
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
        ("onshelfholds", "1"),
    ];
    submit(
        &desk.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: rules
                .iter()
                .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
                .collect(),
        })),
    );
    let WriteOutput::Patrons(PatronOutput::Added(other)) = submit(
        &desk.store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000124".to_owned(),
            ..patron_fields(desk.category)
        }))),
    ) else {
        panic!("no second patron");
    };
    let first = hold(&desk, desk.patron, "2026-03-02T10:00:00");
    submit(
        &desk.store,
        WriteCommand::Circulation(CirculationCommand::CancelHold(HoldCancellation {
            patron: desk.patron,
            hold: first,
            at: at("2026-03-02T11:00:00"),
            by_patron: false,
            reason: None,
        })),
    );
    let second = hold(&desk, other, "2026-03-02T12:00:00");
    assert_ne!(second, first);
    assert_eq!(history_rows(&desk.store, AuditEntity::Hold, second.0), 1);
    assert_eq!(history_rows(&desk.store, AuditEntity::Hold, first.0), 2);
}

/// Rules, a checkout, a renewal, a check-in and a look at the patron record.
fn script(patron: PatronId) -> Vec<WriteCommand> {
    vec![
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: [
                ("maxissueqty", "5"),
                ("issuelength", "14"),
                ("renewalsallowed", "2"),
                ("renewalperiod", "7"),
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
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: at("2026-03-02T10:00:00"),
        })),
        WriteCommand::Circulation(CirculationCommand::Renew(RenewRequest {
            barcode: "0042".to_owned(),
            override_limit: false,
            exception: None,
            desk: None,
            at: at("2026-03-05T10:00:00"),
            by_patron: None,
            as_shown: None,
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        })),
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0042".to_owned(),
            desk: elzevir_domain::catalog::BranchId(1),
            at: at("2026-03-10T10:00:00"),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
        WriteCommand::Patrons(PatronCommand::View(patron)),
    ]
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
    for command in script(patron) {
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

/// The rows of `audit_entities` for the commands after the first `after`.
fn links_after(path: &std::path::Path, after: i64) -> Vec<(i64, i64, i64)> {
    let connection = rusqlite::Connection::open(path).unwrap();
    let mut statement = connection
        .prepare(
            "SELECT entity_kind, entity_id, audit_seq FROM audit_entities
             WHERE audit_seq > ?1 ORDER BY 1, 2, 3",
        )
        .unwrap();
    statement
        .query_map([after], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// Migration 216 finds in the log what the store links live, and nothing it does not: a
/// database migrated from before every entity had a history gets the same rows, except
/// what only a command's result named (the patron of a check-in or of a renewal at the
/// desk).
/// Patron commands that name the patron by id, each in its own place of the logged JSON.
fn named_by_id(patron: PatronId) -> Vec<WriteCommand> {
    vec![
        WriteCommand::Patrons(PatronCommand::SetReadingHistory {
            patron,
            reading_history: ReadingHistory::Kept,
        }),
        WriteCommand::Patrons(PatronCommand::SetAutoRenew { patron, on: true }),
        WriteCommand::Patrons(PatronCommand::RevealCpf(patron)),
        WriteCommand::Patrons(PatronCommand::Export(patron)),
    ]
}

#[test]
fn migration_216_backfills_from_the_log_what_the_store_links_live() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let Desk {
        store,
        patron,
        item,
        ..
    } = desk(&dir);
    let before: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT max(seq) FROM audit_log", [], |row| row.get(0)))
        .unwrap();
    for command in script(patron).into_iter().chain(named_by_id(patron)) {
        submit(&store, command);
    }
    drop(store);
    let live = links_after(&path, before);
    // As a database from before migration 216: the script's links are not there yet.
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute("DELETE FROM audit_entities WHERE audit_seq > ?1", [before])
        .unwrap();
    connection
        .execute_batch(
            "DELETE FROM due_notice_preferences WHERE kind IN ('REQUEST', 'RECALL');
             PRAGMA user_version = 215;",
        )
        .unwrap();
    drop(connection);
    drop(ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap());
    let backfilled = links_after(&path, before);
    assert!(
        backfilled.iter().all(|link| live.contains(link)),
        "{backfilled:?}"
    );
    let in_history = |entity: AuditEntity, id: i64| {
        backfilled
            .iter()
            .filter(|(kind, entity_id, _)| *kind == entity.number() && *entity_id == id)
            .count()
    };
    // The rules; the Item lent, renewed and returned (by barcode); the patron lent to
    // and whose record was opened. The check-in and desk renewal name the patron only in
    // their result.
    assert_eq!(
        in_history(
            AuditEntity::CirculationRules,
            elzevir_app::audit_entities::RULES
        ),
        1
    );
    assert_eq!(in_history(AuditEntity::Item, item.0), 3);
    assert_eq!(
        in_history(AuditEntity::Patron, patron.0),
        2 + named_by_id(patron).len()
    );
    assert_eq!(live.len() - backfilled.len(), 2);
    // Running it again adds nothing.
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "DELETE FROM due_notice_preferences WHERE kind IN ('REQUEST', 'RECALL');
             PRAGMA user_version = 215;",
        )
        .unwrap();
    drop(connection);
    drop(ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap());
    assert_eq!(links_after(&path, before), backfilled);
}

/// The trail reads a page at a time with its total, and finds the newest command of a
/// kind before a place in the log, past the page (docs/specs/catalog/history.md, section 5).
#[test]
fn the_trail_reads_pages_and_the_latest_command_before_one() {
    use elzevir_app::trail::TrailReader;
    let dir = tempfile::tempdir().unwrap();
    let Desk { store, patron, .. } = desk(&dir);
    for command in named_by_id(patron) {
        submit(&store, command);
    }
    let all = store.trail(AuditEntity::Patron, patron.0, 0, 100).unwrap();
    assert_eq!(all.total, all.entries.len());
    assert_eq!(all.entries.first().unwrap().kind, "patrons.export");
    assert_eq!(all.entries.last().unwrap().kind, "patrons.add");
    let page = store.trail(AuditEntity::Patron, patron.0, 1, 2).unwrap();
    assert_eq!((page.total, page.entries.len()), (all.total, 2));
    assert_eq!(page.entries, all.entries[1..3]);
    let newest = all.entries.first().unwrap().seq;
    let added = store
        .latest_before(
            AuditEntity::Patron,
            patron.0,
            newest,
            &["patrons.add", "patrons.update"],
        )
        .unwrap()
        .unwrap();
    assert_eq!(added.kind, "patrons.add");
    assert!(
        store
            .latest_before(AuditEntity::Patron, patron.0, added.seq, &["patrons.add"])
            .unwrap()
            .is_none()
    );
}

/// The "Recent" section of a hub page reads the records an account's own commands touched,
/// the latest first, each once (interface §22 item 19).
#[test]
fn an_account_reads_the_records_its_own_commands_touched_last() {
    use elzevir_app::staff::StaffId;
    use elzevir_app::trail::TrailReader;
    let dir = tempfile::tempdir().unwrap();
    let Desk {
        store,
        patron,
        item,
        ..
    } = desk(&dir);
    for command in script(patron) {
        store.submit_as(7, command).unwrap().wait().unwrap();
    }
    let kinds = [
        AuditEntity::Item,
        AuditEntity::Patron,
        AuditEntity::CirculationRules,
    ];
    let records = store.recent(StaffId(7), &kinds, 5).unwrap();
    let read: Vec<(AuditEntity, i64)> = records
        .iter()
        .map(|record| (record.entity, record.id))
        .collect();
    // The look at the record, then the check-in, then the rules set first.
    assert_eq!(
        read,
        [
            (AuditEntity::Patron, patron.0),
            (AuditEntity::Item, item.0),
            (
                AuditEntity::CirculationRules,
                elzevir_app::audit_entities::RULES
            ),
        ]
    );
    assert!(records.iter().all(|record| record.at.is_some()));
    // Only the kinds asked for, at most the limit, and only this account's commands.
    let items = store.recent(StaffId(7), &[AuditEntity::Item], 5).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(store.recent(StaffId(7), &kinds, 1).unwrap().len(), 1);
    assert!(store.recent(StaffId(8), &kinds, 5).unwrap().is_empty());
    assert!(store.recent(StaffId(7), &[], 5).unwrap().is_empty());
}
