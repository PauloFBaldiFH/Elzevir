// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.delete_items` against Koha's batch deletion of Items, recorded on the oracle
//! by `tools/koha-parity/item_batch_delete.pl` (docs/specs/catalog/item-batches.md,
//! items 23 to 25). Each scenario is a fictional record with the same Items, loans, holds
//! and transfers as the recorder makes, and the same list: Elzevir deletes and refuses
//! what Koha did, for the same reason, in the same order. The one difference is the Item
//! in transit, which Elzevir keeps (DEV-0006).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_domain::catalog::ItemId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::{Connection, params};

/// The recorder's scenarios: name, each Item's barcode and what it has. As in
/// `item_batch_delete.pl`: `loan`, `hold` (an Item-level hold not filled), `waiting` or
/// `transit` (a hold the Item fills), `transfer` (an open transfer), and `record-hold` on
/// the first Item for a hold on the record.
const SCENARIOS: &[(&str, &[(&str, &str)])] = &[
    ("free", &[("FICT-E01", "")]),
    ("on loan", &[("FICT-E02", "loan")]),
    ("on loan, waiting", &[("FICT-E03", "loan waiting")]),
    ("waiting", &[("FICT-E04", "waiting")]),
    ("hold in transit", &[("FICT-E05", "transit")]),
    ("item hold", &[("FICT-E06", "hold"), ("FICT-E07", "")]),
    ("last item", &[("FICT-E08", "record-hold")]),
    (
        "both, listed backwards",
        &[("FICT-E09", "record-hold"), ("FICT-E10", "")],
    ),
    (
        "one of two",
        &[("FICT-E11", "record-hold"), ("FICT-E12", "")],
    ),
    ("in transfer", &[("FICT-E13", "transfer")]),
    (
        "hold on the other",
        &[("FICT-E14", ""), ("FICT-E15", "hold")],
    ),
    (
        "all reasons in one list",
        &[
            ("FICT-E16", "record-hold"),
            ("FICT-E17", "loan"),
            ("FICT-E18", "hold"),
            ("FICT-E19", ""),
        ],
    ),
];

/// What Koha did with one job.
#[derive(Debug, Default)]
struct Job {
    listed: Vec<String>,
    deleted: Vec<String>,
    refused: Vec<(String, String)>,
    left: Vec<String>,
    kept: usize,
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn recording() -> BTreeMap<String, Job> {
    let mut jobs: BTreeMap<String, Job> = BTreeMap::new();
    for line in include_str!("data/koha-item-batch-delete-oracle.tsv").lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (kind, rest) = fields.split_first().unwrap();
        if *kind == "pref" {
            continue;
        }
        let job = jobs.entry(rest.first().unwrap().to_string()).or_default();
        let value = rest.get(1).copied().unwrap_or_default();
        match *kind {
            "job" => job.listed = words(value),
            "deleted" => job.deleted.push(value.to_owned()),
            "refused" => job
                .refused
                .push((value.to_owned(), rest.get(2).unwrap().to_string())),
            "left" => job.left = words(value),
            "kept" => job.kept = value.parse().unwrap(),
            other => panic!("unknown line {other}"),
        }
    }
    jobs
}

/// Koha's reason, in Elzevir's words.
fn koha_reason(refusal: DeleteRefusal) -> &'static str {
    match refusal {
        DeleteRefusal::OnLoan => "book_on_loan",
        DeleteRefusal::OtherBranch => "not_same_branch",
        DeleteRefusal::FillsHold => "book_reserved",
        DeleteRefusal::HasHolds => "item_has_holds",
        DeleteRefusal::Linked => "linked_analytics",
        DeleteRefusal::LastItemForHold => "last_item_for_hold",
        DeleteRefusal::InTransit => "in_transit",
        DeleteRefusal::Booked => "booked",
        DeleteRefusal::OfPartner => "of_partner",
        DeleteRefusal::InKit => "in_kit",
    }
}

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

/// One fictional record per scenario, its Items in the recorder's order.
fn records() -> Vec<u8> {
    let mut out = Vec::new();
    for (number, (name, items)) in (9_650_001..).zip(SCENARIOS) {
        let number = number.to_string();
        let mut fields = vec![
            Field::Control {
                tag: Tag::new(*b"001"),
                value: number.as_bytes().to_vec(),
            },
            data(*b"245", &[(b'a', &format!("Registro fictício ({name})"))]),
            data(*b"999", &[(b'c', &number)]),
        ];
        for (barcode, _) in *items {
            fields.push(data(
                *b"952",
                &[
                    (b'a', "FICA"),
                    (b'b', "FICA"),
                    (b'p', barcode),
                    (b'y', "FICL"),
                ],
            ));
        }
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        }
        .write_iso2709(&mut out)
        .unwrap();
    }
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

/// The records, then the loans, holds and transfers as raw rows, as the recorder makes
/// them; the Item numbers by barcode.
fn library(dir: &Path) -> HashMap<String, i64> {
    let store = open(dir);
    for (table, code) in [
        (CodeTable::Branch, "FICA"),
        (CodeTable::Branch, "FICB"),
        (CodeTable::ItemType, "FICL"),
    ] {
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
    let report = import_marc21(records().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
    drop(store);
    let connection = Connection::open(dir.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Leitores', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 SELECT 5, 'FICT-P1', 'Fictícia', id, 1, '2026-01-31', '2027-01-31'
                 FROM branches WHERE name = 'FICA';",
        )
        .unwrap();
    for (_, items) in SCENARIOS {
        for (barcode, has) in *items {
            for what in has.split_whitespace() {
                set_up(&connection, barcode, what);
            }
        }
    }
    connection
        .prepare("SELECT barcode, id FROM items")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn set_up(connection: &Connection, barcode: &str, what: &str) {
    let sql = match what {
        "loan" => {
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, 5, home_branch, '2026-12-01', '2026-12-20', 0 FROM items WHERE barcode = ?1"
        }
        "waiting" => {
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found, waiting_since)
             SELECT 5, instance_id, id, home_branch, 0, '2026-12-01', '2026-12-01', 'W', '2026-12-02'
             FROM items WHERE barcode = ?1"
        }
        "transit" => {
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found)
             SELECT 5, instance_id, id, home_branch, 0, '2026-12-01', '2026-12-01', 'T'
             FROM items WHERE barcode = ?1"
        }
        "hold" => {
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, item_level)
             SELECT 5, instance_id, id, home_branch, 1, '2026-12-01', '2026-12-01', 1
             FROM items WHERE barcode = ?1"
        }
        "record-hold" => {
            "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
             SELECT 5, instance_id, home_branch, 1, '2026-12-01', '2026-12-01'
             FROM items WHERE barcode = ?1"
        }
        "transfer" => {
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             SELECT id, home_branch, (SELECT id FROM branches WHERE name = 'FICB'), 'Manual',
                    '2026-12-10T10:00:00-03:00'
             FROM items WHERE barcode = ?1"
        }
        other => panic!("unknown setup {other}"),
    };
    assert_eq!(
        connection.execute(sql, params![barcode]).unwrap(),
        1,
        "{what} {barcode}"
    );
}

#[test]
fn the_deletions_match_the_oracle() {
    let jobs = recording();
    assert_eq!(jobs.len(), SCENARIOS.len());
    let dir = tempfile::tempdir().unwrap();
    let numbers = library(dir.path());
    let barcode_of: HashMap<i64, &str> = numbers
        .iter()
        .map(|(barcode, id)| (*id, barcode.as_str()))
        .collect();
    let store = open(dir.path());
    for (name, items) in SCENARIOS {
        let koha = jobs.get(*name).unwrap();
        // The list as Koha's job got it: the order is the list's, not the Items'.
        let listed: Vec<ItemId> = koha
            .listed
            .iter()
            .map(|barcode| ItemId(numbers[barcode]))
            .collect();
        let output = store
            .submit(WriteCommand::Catalog(CatalogCommand::DeleteItems(
                ItemDeletion::new(listed).unwrap(),
            )))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(answer)) = output else {
            panic!("expected the deletion, got {output:?}")
        };
        let outcomes = answer.items;
        let mut deleted = Vec::new();
        let mut refused = Vec::new();
        for outcome in &outcomes {
            let barcode = barcode_of[&outcome.item.0].to_owned();
            match outcome.result {
                DeletedResult::Deleted => deleted.push(barcode),
                DeletedResult::Refused(reason) => {
                    refused.push((barcode, koha_reason(reason).to_owned()));
                }
                DeletedResult::Gone => panic!("{name}: {barcode} gone"),
            }
        }
        let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
        let left = left_of(&connection, items);
        if *name == "in transfer" {
            // DEV-0006: Koha deletes an Item in transit with its transfer; Elzevir keeps it.
            assert_eq!(koha.deleted, ["FICT-E13"]);
            assert_eq!(refused, [("FICT-E13".to_owned(), "in_transit".to_owned())]);
            assert_eq!(left, ["FICT-E13"]);
            continue;
        }
        assert_eq!(deleted, koha.deleted, "{name}: deleted");
        assert_eq!(refused, koha.refused, "{name}: refused");
        assert_eq!(left, koha.left, "{name}: left");
        assert_eq!(
            kept(&connection, &deleted, &numbers),
            koha.kept,
            "{name}: kept"
        );
    }
}

/// The scenario's Items the store still has, by Item number.
fn left_of(connection: &Connection, items: &[(&str, &str)]) -> Vec<String> {
    let mut left: Vec<(i64, String)> = items
        .iter()
        .filter_map(|(barcode, _)| {
            connection
                .query_row(
                    "SELECT id FROM items WHERE barcode = ?1",
                    [barcode],
                    |row| row.get(0),
                )
                .ok()
                .map(|id| (id, (*barcode).to_owned()))
        })
        .collect();
    left.sort_unstable();
    left.into_iter().map(|(_, barcode)| barcode).collect()
}

/// How many of `deleted` the store keeps in `deleted_items`.
fn kept(connection: &Connection, deleted: &[String], numbers: &HashMap<String, i64>) -> usize {
    deleted
        .iter()
        .filter(|barcode| {
            connection
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM deleted_items WHERE id = ?1)",
                    [numbers[*barcode]],
                    |row| row.get::<_, bool>(0),
                )
                .unwrap()
        })
        .count()
}
