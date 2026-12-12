// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.delete_items`: each Item of a list deleted or kept for the first of Koha's
//! reasons, the deleted ones kept in `deleted_items`, each Instance that lost one changed
//! once (docs/specs/catalog/item-batches.md, items 23 to 29). Fictional records only.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_app::item_list::ListRefusal;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A fictional record with one Item for each barcode; FICT-D1 has a public note.
fn record(number: &str, title: &str, barcodes: &[&str]) -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: number.as_bytes().to_vec(),
        },
        data(*b"245", &[(b'a', title)]),
        data(*b"999", &[(b'c', number)]),
    ];
    for barcode in barcodes {
        let mut subfields = vec![
            (b'a', "FICB"),
            (b'b', "FICB"),
            (b'p', *barcode),
            (b'y', "FICL"),
        ];
        if *barcode == "FICT-D1" {
            subfields.push((b'z', "Doação fictícia"));
        }
        fields.push(data(*b"952", &subfields));
    }
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(
    store: &ElzevirStore,
    staff: StaffId,
    command: CatalogCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store
        .submit_as(staff.0, WriteCommand::Catalog(command))
        .unwrap()
        .wait()
}

/// Three fictional records and a cataloguer who may delete Items:
/// - "Registro um" holds FICT-D1 (with a note and a local use) and FICT-D2;
/// - "Registro dois" holds one Item for each reason to keep it;
/// - "Registro três" holds FICT-X1 and FICT-X2 and a hold on the record.
fn library(dir: &Path) -> StaffId {
    let store = open(dir);
    for (table, code) in [(CodeTable::Branch, "FICB"), (CodeTable::ItemType, "FICL")] {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.to_owned(),
                    code: code.to_owned(),
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    for file in [
        record("9640001", "Registro um", &["FICT-D1", "FICT-D2"]),
        record(
            "9640002",
            "Registro dois",
            &["FICT-L1", "FICT-H1", "FICT-I1", "FICT-K1", "FICT-T1"],
        ),
        record("9640003", "Registro três", &["FICT-X1", "FICT-X2"]),
    ] {
        let report = import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
        assert!(report.failures.is_empty() && report.item_failures.is_empty());
    }
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "catalogo".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::DeleteItems]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    drop(store);
    let connection = Connection::open(dir.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 SELECT 5, 'L-5', 'Fictícia', id, 1, '2026-01-01', '2027-01-01'
                 FROM branches LIMIT 1;
             -- On loan, and asked for by a hold too: the loan is the reason (Koha's order).
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, 5, home_branch, '2026-12-01', '2026-12-15', 0
                 FROM items WHERE barcode = 'FICT-L1';
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, item_level)
                 SELECT 5, instance_id, id, home_branch, 1, '2026-12-01', '2026-12-01', 1
                 FROM items WHERE barcode = 'FICT-L1';
             -- Set aside for a hold, waiting at the pickup branch.
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found, waiting_since)
                 SELECT 5, instance_id, id, home_branch, 0, '2026-12-01', '2026-12-01', 'W',
                        '2026-12-02'
                 FROM items WHERE barcode = 'FICT-H1';
             -- Asked for by a hold on the Item, not yet filled.
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, item_level)
                 SELECT 5, instance_id, id, home_branch, 2, '2026-12-01', '2026-12-01', 1
                 FROM items WHERE barcode = 'FICT-I1';
             -- In transit between branches.
             INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
                 SELECT id, home_branch, home_branch, 'Manual', '2026-12-10T10:00:00-03:00'
                 FROM items WHERE barcode = 'FICT-T1';
             -- A hold on the record, with no Item.
             INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                created_at)
                 SELECT 5, instance_id, home_branch, 1, '2026-12-01', '2026-12-01'
                 FROM items WHERE barcode = 'FICT-X1';
             -- Another description names FICT-K1.
             INSERT INTO statements (subject_kind, subject_id, position, property, entity_kind,
                                     entity_id)
                 SELECT 3, x.instance_id, 99, (SELECT id FROM ontology_names LIMIT 1), 4, k.id
                 FROM items x, items k WHERE x.barcode = 'FICT-X1' AND k.barcode = 'FICT-K1';
             INSERT INTO local_uses (item_id, branch_id, used_at)
                 SELECT id, home_branch, '2026-12-09' FROM items WHERE barcode = 'FICT-D1';",
        )
        .unwrap();
    staff
}

fn items(connection: &Connection) -> HashMap<String, (i64, i64)> {
    connection
        .prepare("SELECT barcode, id, instance_id FROM items")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, row.get(2)?))))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn versions(connection: &Connection) -> HashMap<String, i64> {
    connection
        .prepare("SELECT title, row_version FROM instances")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn each_item_is_deleted_or_kept_for_the_first_of_kohas_reasons() {
    let dir = tempfile::tempdir().unwrap();
    let staff = library(dir.path());
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let before = items(&connection);
    let versions_before = versions(&connection);
    drop(connection);
    let number = |barcode: &str| ItemId(before[barcode].0);
    let order = [
        "FICT-D1", "", "FICT-L1", "FICT-H1", "FICT-I1", "FICT-K1", "FICT-T1", "FICT-X1", "FICT-X2",
        "FICT-D2",
    ];
    let listed: Vec<ItemId> = order
        .iter()
        .map(|barcode| {
            if barcode.is_empty() {
                ItemId(99_999)
            } else {
                number(barcode)
            }
        })
        .collect();
    let store = open(dir.path());
    let output = submit(
        &store,
        staff,
        CatalogCommand::DeleteItems(ItemDeletion::new(listed.clone()).unwrap()),
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(deleted)) = output else {
        panic!("expected the deletion, got {output:?}")
    };
    // Without the box, no record is looked at (item 31).
    assert!(deleted.records.is_empty());
    let outcomes = deleted.items;
    let results: Vec<(String, DeletedResult)> = outcomes
        .iter()
        .map(|outcome| (outcome.label.clone(), outcome.result))
        .collect();
    let refused = DeletedResult::Refused;
    assert_eq!(
        results,
        // By Item number, whatever the list's order, as Koha's job goes (item 25).
        vec![
            ("FICT-D1".to_owned(), DeletedResult::Deleted),
            ("FICT-D2".to_owned(), DeletedResult::Deleted),
            ("FICT-L1".to_owned(), refused(DeleteRefusal::OnLoan)),
            ("FICT-H1".to_owned(), refused(DeleteRefusal::FillsHold)),
            ("FICT-I1".to_owned(), refused(DeleteRefusal::HasHolds)),
            ("FICT-K1".to_owned(), refused(DeleteRefusal::Linked)),
            ("FICT-T1".to_owned(), refused(DeleteRefusal::InTransit)),
            ("FICT-X1".to_owned(), DeletedResult::Deleted),
            // The list already deleted FICT-X1: FICT-X2 is now the record's last Item
            // and the record has a hold (item 25).
            (
                "FICT-X2".to_owned(),
                refused(DeleteRefusal::LastItemForHold)
            ),
            ("99999".to_owned(), DeletedResult::Gone),
        ]
    );
    drop(store);

    check_what_was_kept(dir.path(), &before, &versions_before, staff);
    let store = open(dir.path());
    check_histories(&store, &before);

    // The same list again: what was deleted is gone, the rest is refused again.
    let again = submit(
        &store,
        staff,
        CatalogCommand::DeleteItems(ItemDeletion::new(listed).unwrap()),
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(deleted)) = again else {
        panic!("expected the deletion, got {again:?}")
    };
    let outcomes = deleted.items;
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| outcome.result == DeletedResult::Gone)
            .count(),
        4
    );
    assert!(
        outcomes
            .iter()
            .all(|outcome| outcome.result != DeletedResult::Deleted)
    );
}

/// What the first deletion left: the Items gone and kept in `deleted_items`, their
/// history, and each Instance that lost one changed once (items 27 and 28).
fn check_what_was_kept(
    dir: &Path,
    before: &HashMap<String, (i64, i64)>,
    versions_before: &HashMap<String, i64>,
    staff: StaffId,
) {
    let number = |barcode: &str| ItemId(before.get(barcode).unwrap().0);
    let connection = Connection::open(dir.join("elzevir.db")).unwrap();
    let after = items(&connection);
    for gone in ["FICT-D1", "FICT-X1", "FICT-D2"] {
        assert!(!after.contains_key(gone), "{gone} was deleted");
    }
    assert_eq!(after.len(), before.len() - 3);
    // Each deleted Item is kept, with its title, statements, and who deleted it.
    let (title, statements, by, at): (String, String, Option<i64>, String) = connection
        .query_row(
            "SELECT title, statements, deleted_by, deleted_at FROM deleted_items WHERE id = ?1",
            [number("FICT-D1").0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(title, "Registro um");
    assert!(statements.contains("Doação fictícia"), "{statements}");
    assert_eq!(by, Some(staff.0));
    assert!(at.ends_with('Z'), "{at}");
    let kept: i64 = connection
        .query_row("SELECT count(*) FROM deleted_items", [], |row| row.get(0))
        .unwrap();
    assert_eq!(kept, 3);
    // Its statements went with it; its local use keeps its number (item 27).
    let left: i64 = connection
        .query_row(
            "SELECT count(*) FROM statements WHERE subject_kind = 4 AND subject_id = ?1",
            [number("FICT-D1").0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
    let used: i64 = connection
        .query_row("SELECT item_id FROM local_uses", [], |row| row.get(0))
        .unwrap();
    assert_eq!(used, number("FICT-D1").0);
    // Each Instance that lost an Item moved once; the one that lost none did not (item 28).
    let versions_after = versions(&connection);
    for (title, moved) in [
        ("Registro um", 1),
        ("Registro dois", 0),
        ("Registro três", 1),
    ] {
        assert_eq!(
            versions_after.get(title).unwrap() - versions_before.get(title).unwrap(),
            moved,
            "{title}"
        );
    }
    let (kind, actor): (String, Option<i64>) = connection
        .query_row(
            "SELECT kind, actor FROM audit_log ORDER BY seq DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(
        (kind.as_str(), actor),
        ("catalog.delete_items", Some(staff.0))
    );
    drop(connection);
}

/// The history of each Instance names the Items it lost (item 29).
fn check_histories(store: &ElzevirStore, before: &HashMap<String, (i64, i64)>) {
    let history = |barcode: &str| {
        store
            .history(
                EntityRef {
                    entity: EntityKind::Instance,
                    id: before.get(barcode).unwrap().1,
                },
                10,
            )
            .unwrap()
            .into_iter()
            .map(|logged| entry(logged).change)
            .find(|change| matches!(change, Change::ItemsDeleted(_)))
    };
    assert_eq!(
        history("FICT-D2"),
        Some(Change::ItemsDeleted(vec![
            "FICT-D1".to_owned(),
            "FICT-D2".to_owned()
        ]))
    );
    assert_eq!(
        history("FICT-X2"),
        Some(Change::ItemsDeleted(vec!["FICT-X1".to_owned()]))
    );
    assert_eq!(history("FICT-L1"), None);
}

#[test]
fn a_deletion_made_by_hand_is_checked_again() {
    let dir = tempfile::tempdir().unwrap();
    let staff = library(dir.path());
    let store = open(dir.path());
    let refused = submit(
        &store,
        staff,
        CatalogCommand::DeleteItems(ItemDeletion {
            items: Vec::new(),
            delete_empty: false,
        }),
    );
    assert_eq!(
        refused,
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::ItemList(ListRefusal::Empty)
        )))
    );
    // Without the permission, nothing is read.
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "sem-apagar".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::Cataloguing]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(cataloguer) = created else {
        panic!("expected an account, got {created:?}")
    };
    let refused = submit(
        &store,
        cataloguer,
        CatalogCommand::DeleteItems(ItemDeletion::new(vec![ItemId(1)]).unwrap()),
    );
    assert_eq!(
        refused,
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::DeleteItems
        )))
    );
}

/// A number a deleted Instance had, or its Work, is never given again (item 32).
#[test]
fn a_new_record_takes_numbers_above_the_deleted_instances() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (instance, work): (i64, i64) = connection
        .query_row(
            "SELECT (SELECT max(id) FROM instances), (SELECT max(id) FROM works)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO deleted_instances (id, work_id, title, marcxml, deleted_at)
             VALUES (?1, ?2, 'Registro apagado', '<record/>', '2026-12-12T00:00:00Z')",
            [instance + 5, work + 7],
        )
        .unwrap();
    drop(connection);
    let store = open(dir.path());
    let file = record("9640004", "Registro quatro", &["FICT-N1"]);
    let report = import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty());
    drop(store);
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (new_instance, new_work): (i64, i64) = connection
        .query_row(
            "SELECT id, work_id FROM instances WHERE title = 'Registro quatro'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!((new_instance, new_work), (instance + 6, work + 8));
}
