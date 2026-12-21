// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.delete_items` with `delete_empty`: each Instance the list leaves without
//! Items deleted, or kept for the first reason that applies, a deleted one kept in
//! `deleted_instances` with its MARC, and its Work deleted when nothing else is left of
//! it (docs/specs/catalog/item-batches.md, items 31 to 33). Fictional records only.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::{DeletedResult, ItemDeletion, KeepRecord, RecordResult};
use elzevir_app::loans::LoanDesk;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
use elzevir_domain::patron::PatronId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::{Connection, params};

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

/// A fictional record with one Item for each barcode.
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
        fields.push(data(
            *b"952",
            &[
                (b'a', "FICB"),
                (b'b', "FICB"),
                (b'p', barcode),
                (b'y', "FICL"),
            ],
        ));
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

/// The records, each with the Items named, in import order (so in Item number order).
const RECORDS: [(&str, &str, &[&str]); 12] = [
    ("9650001", "Registro livre", &["FICT-E1"]),
    ("9650002", "Registro irmão", &["FICT-E2"]),
    ("9650003", "Registro que fica", &["FICT-E3"]),
    ("9650004", "Registro relacionado", &["FICT-E4"]),
    ("9650005", "Registro com assinatura", &["FICT-E5"]),
    ("9650006", "Registro hospedeiro", &["FICT-E6"]),
    ("9650007", "Registro parte", &["FICT-E7"]),
    ("9650008", "Registro depositado", &["FICT-E8"]),
    ("9650009", "Registro ligado", &["FICT-E9"]),
    ("9650010", "Registro com dois", &["FICT-F1", "FICT-F2"]),
    ("9650011", "Registro emprestado", &["FICT-G1"]),
    ("9650012", "Registro encomendado", &["FICT-H1"]),
];

/// The records and a cataloguer who may delete Items and records, with:
/// - "Registro livre" in a Hub, a saved list and a library list, with a statement, a
///   class and a patron's ended hold;
/// - "Registro irmão" sharing its Work with "Registro que fica";
/// - "Registro relacionado", whose Work "Registro que fica"'s Work relates to;
/// - "Registro com assinatura" with a subscription, and hosting "Registro que fica";
/// - "Registro hospedeiro" hosting "Registro parte";
/// - "Registro depositado" with a deposit in the repository;
/// - "Registro ligado" named by a statement of "Registro que fica";
/// - "Registro encomendado" bought by an order line, and "Registro livre" by a cancelled
///   one;
/// - "Registro emprestado" with its Item on loan.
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
    for (number, title, barcodes) in RECORDS {
        let file = record(number, title, barcodes);
        let report = import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
        assert!(report.failures.is_empty() && report.item_failures.is_empty());
    }
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "catalogo".to_owned(),
            password_hash: String::new(),
            // Deleting the records left without Items has a permission of its own (item 31).
            permissions: BTreeSet::from([
                Permission::StaffInterface,
                Permission::DeleteItems,
                Permission::DeleteRecords,
            ]),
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
             CREATE TEMP VIEW n AS SELECT title, id, work_id FROM instances;
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                  expires, reading_history)
                 SELECT 5, 'L-5', 'Fictícia', id, 1, '2026-01-01', '2027-01-01', 1
                 FROM branches LIMIT 1;
             INSERT INTO hubs (id, title) VALUES (70, 'Hub fictício');
             UPDATE works SET hub_id = 70
                 WHERE id = (SELECT work_id FROM n WHERE title = 'Registro livre');
             INSERT INTO statements (subject_kind, subject_id, position, property, literal)
                 SELECT 3, id, 99, (SELECT id FROM ontology_names LIMIT 1), 'Nota fictícia'
                 FROM n WHERE title = 'Registro livre';
             INSERT INTO entity_classes (subject_kind, subject_id, position, class)
                 SELECT 3, id, 99, (SELECT id FROM ontology_names LIMIT 1)
                 FROM n WHERE title = 'Registro livre';
             INSERT INTO saved_lists (id, name) VALUES (1, 'Lista fictícia');
             INSERT INTO saved_list_families (list_id, head, added)
                 SELECT 1, 'w' || work_id, 1 FROM n WHERE title = 'Registro livre';
             INSERT INTO record_lists (id, name, sort, created_at, changed_at)
                 VALUES (1, 'Lista da biblioteca', 'title', 1, 1);
             INSERT INTO record_list_entries (list_id, instance_id, added_at)
                 SELECT 1, id, 1 FROM n WHERE title = 'Registro livre';
             INSERT INTO ended_holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                      ended_at, outcome)
                 SELECT 5, i.instance_id, i.id, i.home_branch, '2026-11-01',
                        '2026-11-05T10:00:00-03:00[America/Sao_Paulo]', 'FILLED'
                 FROM items i WHERE barcode = 'FICT-E1';
             UPDATE instances SET work_id = (SELECT work_id FROM n WHERE title = 'Registro irmão')
                 WHERE title = 'Registro que fica';
             INSERT INTO work_relations (work_id, position, kind, related_work_id)
                 SELECT f.work_id, 0, 1, r.work_id FROM n f, n r
                 WHERE f.title = 'Registro que fica' AND r.title = 'Registro relacionado';
             INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
                 SELECT 1, n.id, (SELECT id FROM branches LIMIT 1), 7, 1, 1, 0, 0, 0, 0, 0,
                        '2026-01-15', '2026-01-15'
                 FROM n WHERE title = 'Registro com assinatura';
             INSERT INTO instance_hosts (part_id, entry, host_id)
                 SELECT p.id, 0, h.id FROM n p, n h
                 WHERE p.title = 'Registro que fica' AND h.title = 'Registro com assinatura';
             INSERT INTO instance_hosts (part_id, entry, host_id)
                 SELECT p.id, 0, h.id FROM n p, n h
                 WHERE p.title = 'Registro parte' AND h.title = 'Registro hospedeiro';
             INSERT INTO repo_deposits (id, instance_id, state, created_at)
                 SELECT zeroblob(16), id, 'draft', 1 FROM n WHERE title = 'Registro depositado';
             INSERT INTO statements (subject_kind, subject_id, position, property, entity_kind,
                                     entity_id)
                 SELECT 3, f.id, 98, (SELECT id FROM ontology_names LIMIT 1), 3, l.id
                 FROM n f, n l WHERE f.title = 'Registro que fica' AND l.title = 'Registro ligado';
             -- A statement of the record naming itself does not keep it.
             INSERT INTO statements (subject_kind, subject_id, position, property, entity_kind,
                                     entity_id)
                 SELECT 3, id, 97, (SELECT id FROM ontology_names LIMIT 1), 3, id
                 FROM n WHERE title = 'Registro livre';
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, 5, home_branch, '2026-12-01', '2026-12-15', 0
                 FROM items WHERE barcode = 'FICT-G1';",
        )
        .unwrap();
    with_order_lines(&connection, staff)
}

/// Adds a basket with a new line for "Registro encomendado" and a cancelled one for
/// "Registro livre"; `staff` again.
fn with_order_lines(connection: &Connection, staff: StaffId) -> StaffId {
    connection
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (1, 'Livraria Fictícia', 1, '');
             INSERT INTO budgets (id, description, first_day, last_day, active, locked)
                 VALUES (1, 'Livros 2027', '2027-01-01', '2027-12-31', 1, 0);
             INSERT INTO funds (id, budget_id, code, code_key, name, allocated, access)
                 VALUES (1, 1, 'LIV', 'liv', 'Livros', 0, 'anyone');
             INSERT INTO baskets (id, vendor_id, name, created_on)
                 VALUES (1, 1, 'Cesta fictícia', '2027-01-05');
             INSERT INTO order_lines (basket_id, instance_id, fund_id, quantity, rate,
                 list_includes_tax, list_price, discount, tax_rate, retail, replacement,
                 estimated, unit, retail_tax_included, retail_tax_excluded,
                 estimated_tax_included, estimated_tax_excluded, unit_tax_included,
                 unit_tax_excluded, tax_value, status, created_on)
                 SELECT 1, id, 1, 1, 100000, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                        CASE title WHEN 'Registro livre' THEN 'cancelled' ELSE 'new' END,
                        '2027-01-05'
                 FROM n WHERE title IN ('Registro encomendado', 'Registro livre');",
        )
        .unwrap();
    staff
}

/// Each title's Instance and Work.
fn records(connection: &Connection) -> HashMap<String, (InstanceId, WorkId)> {
    connection
        .prepare("SELECT title, id, work_id FROM instances")
        .unwrap()
        .query_map([], |row| {
            Ok((row.get(0)?, (InstanceId(row.get(1)?), WorkId(row.get(2)?))))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn count(connection: &Connection, sql: &str, id: i64) -> i64 {
    connection
        .query_row(sql, params![id], |row| row.get(0))
        .unwrap()
}

#[test]
fn the_records_left_without_items_go_unless_a_reason_keeps_them() {
    let dir = tempfile::tempdir().unwrap();
    let staff = library(dir.path());
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let before = records(&connection);
    let listed: Vec<ItemId> = connection
        .prepare("SELECT id FROM items WHERE barcode NOT IN ('FICT-E3', 'FICT-E7', 'FICT-F2')")
        .unwrap()
        .query_map([], |row| row.get(0).map(ItemId))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    drop(connection);
    let store = open(dir.path());
    let output = store
        .submit_as(
            staff.0,
            WriteCommand::Catalog(CatalogCommand::DeleteItems(
                ItemDeletion::new(listed.clone()).unwrap().deleting_empty(),
            )),
        )
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(deleted)) = output else {
        panic!("expected the deletion, got {output:?}")
    };
    assert_eq!(
        deleted
            .items
            .iter()
            .filter(|outcome| outcome.result == DeletedResult::Deleted)
            .count(),
        // Every Item listed but FICT-G1, on loan.
        9
    );
    let results: Vec<(InstanceId, &str, RecordResult)> = deleted
        .records
        .iter()
        .map(|record| (record.instance, record.title.as_str(), record.result))
        .collect();
    assert_eq!(results, expected(&before));
    assert_eq!(deleted.records_deleted(), 3);

    // A patron's hold history still names the deleted record and Item (item 32).
    let history = store.hold_history(PatronId(5)).unwrap();
    assert_eq!(history.holds.len(), 1);
    assert_eq!(history.holds[0].title, "Registro livre");
    assert_eq!(history.holds[0].barcode.as_deref(), Some("FICT-E1"));

    // The same list again: every Item is gone, so no record is looked at.
    let again = store
        .submit_as(
            staff.0,
            WriteCommand::Catalog(CatalogCommand::DeleteItems(
                ItemDeletion::new(listed).unwrap().deleting_empty(),
            )),
        )
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(again)) = again else {
        panic!("expected the deletion, got {again:?}")
    };
    assert!(again.records.is_empty());
    drop(store);

    check_what_was_kept(dir.path(), &before, staff);
}

/// What the deletion of every Item but FICT-E3, FICT-E7 and FICT-F2 does to each record
/// it leaves without Items.
fn expected(
    before: &HashMap<String, (InstanceId, WorkId)>,
) -> Vec<(InstanceId, &'static str, RecordResult)> {
    let instance = |title: &str| before[title].0;
    let work = |title: &str| before[title].1;
    let kept = |reason| RecordResult::Kept { reason };
    // By the first deleted Item of each, which is Item number order here; the record
    // that kept an Item and the one whose Item was refused are not looked at.
    vec![
        (
            instance("Registro livre"),
            "Registro livre",
            RecordResult::Deleted {
                work: Some(work("Registro livre")),
            },
        ),
        (
            instance("Registro irmão"),
            "Registro irmão",
            RecordResult::Deleted { work: None },
        ),
        (
            instance("Registro relacionado"),
            "Registro relacionado",
            RecordResult::Deleted { work: None },
        ),
        (
            instance("Registro com assinatura"),
            "Registro com assinatura",
            kept(KeepRecord::Subscription),
        ),
        (
            instance("Registro hospedeiro"),
            "Registro hospedeiro",
            kept(KeepRecord::HostOrPart),
        ),
        (
            instance("Registro depositado"),
            "Registro depositado",
            kept(KeepRecord::Deposit),
        ),
        (
            instance("Registro ligado"),
            "Registro ligado",
            kept(KeepRecord::Linked),
        ),
        (
            instance("Registro encomendado"),
            "Registro encomendado",
            kept(KeepRecord::Order),
        ),
    ]
}

/// What the deletion left: the deleted Instances in `deleted_instances` and gone with
/// what named them, the lone Work gone and its Hub kept, the other Works kept.
fn check_what_was_kept(dir: &Path, before: &HashMap<String, (InstanceId, WorkId)>, staff: StaffId) {
    let connection = Connection::open(dir.join("elzevir.db")).unwrap();
    let after = records(&connection);
    let gone = ["Registro livre", "Registro irmão", "Registro relacionado"];
    for title in before.keys() {
        assert_eq!(
            after.contains_key(title),
            !gone.contains(&title.as_str()),
            "{title}"
        );
    }
    for title in gone {
        let (instance, work) = before[title];
        let (kept_title, kept_work, marcxml, by): (String, i64, String, Option<i64>) = connection
            .query_row(
                "SELECT title, work_id, marcxml, deleted_by FROM deleted_instances WHERE id = ?1",
                params![instance.0],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!((kept_title.as_str(), kept_work), (title, work.0));
        assert_eq!(by, Some(staff.0));
        // The MARC as exported, without the Items that went before it.
        assert!(marcxml.starts_with("<?xml"), "{marcxml}");
        assert!(marcxml.contains(title), "{marcxml}");
        assert!(!marcxml.contains("tag=\"952\""), "{marcxml}");
        for sql in [
            "SELECT count(*) FROM statements WHERE subject_kind = 3 AND subject_id = ?1",
            "SELECT count(*) FROM entity_classes WHERE subject_kind = 3 AND subject_id = ?1",
            "SELECT count(*) FROM record_list_entries WHERE instance_id = ?1",
        ] {
            assert_eq!(count(&connection, sql, instance.0), 0, "{title}: {sql}");
        }
    }
    let (_, lone) = before["Registro livre"];
    assert_eq!(
        count(
            &connection,
            "SELECT count(*) FROM works WHERE id = ?1",
            lone.0
        ),
        0
    );
    assert_eq!(
        count(
            &connection,
            "SELECT count(*) FROM saved_list_families WHERE head = 'w' || ?1",
            lone.0
        ),
        0
    );
    // A Hub is never deleted here, even one left without Works.
    assert_eq!(
        count(&connection, "SELECT count(*) FROM hubs WHERE id = ?1", 70),
        1
    );
    for title in ["Registro irmão", "Registro relacionado"] {
        let (_, work) = before[title];
        assert_eq!(
            count(
                &connection,
                "SELECT count(*) FROM works WHERE id = ?1",
                work.0
            ),
            1,
            "{title}"
        );
    }
    // Its cancelled order line keeps its number, as Koha's `deleted_biblionumber`.
    let cancelled: (Option<i64>, Option<i64>) = connection
        .query_row(
            "SELECT instance_id, deleted_instance_id FROM order_lines WHERE status = 'cancelled'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(cancelled, (None, Some(before["Registro livre"].0.0)));
    // Its ended hold keeps its number.
    assert_eq!(
        count(
            &connection,
            "SELECT count(*) FROM ended_holds WHERE instance_id = ?1",
            before["Registro livre"].0.0
        ),
        1
    );
    // The index is told to read each deleted Instance again, and drops it.
    for title in gone {
        assert!(
            count(
                &connection,
                "SELECT count(*) FROM effect_outbox
                 WHERE kind = 'catalog.reindex_instance' AND json_extract(payload, '$.instance') = ?1",
                before[title].0.0
            ) > 0,
            "{title}"
        );
    }
}

#[test]
fn without_the_box_the_records_left_without_items_stay() {
    let dir = tempfile::tempdir().unwrap();
    let staff = library(dir.path());
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let item: i64 = connection
        .query_row(
            "SELECT id FROM items WHERE barcode = 'FICT-E1'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    drop(connection);
    let store = open(dir.path());
    let output = store
        .submit_as(
            staff.0,
            WriteCommand::Catalog(CatalogCommand::DeleteItems(
                ItemDeletion::new(vec![ItemId(item)]).unwrap(),
            )),
        )
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(deleted)) = output else {
        panic!("expected the deletion, got {output:?}")
    };
    assert!(deleted.records.is_empty());
    drop(store);
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    assert!(records(&connection).contains_key("Registro livre"));
    assert_eq!(
        count(
            &connection,
            "SELECT count(*) FROM deleted_instances WHERE ?1 = ?1",
            0
        ),
        0
    );
}
