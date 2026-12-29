// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.delete_items` with `delete_empty` against Koha's batch deletion with "Delete
//! bibliographic records if no items remain", recorded on the oracle by
//! `tools/koha-parity/item_batch_delete_records.pl` (docs/specs/catalog/item-batches.md,
//! items 31 and 32). Each scenario makes the same fictional records, Items, loans and
//! ended holds as the recorder, and the same list: Elzevir deletes and keeps the records
//! Koha did, in the same order, with the record's MARC kept and its ended hold naming it.
//! The differences are the ones of section 5: Elzevir keeps a record with a subscription,
//! and a host of a part, which Koha deletes.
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
use elzevir_app::item_deletion::{
    DeleteRefusal, DeletedResult, ItemDeletion, KeepRecord, RecordResult,
};
use elzevir_domain::catalog::ItemId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::{Connection, params};

/// A record of a scenario: its title's suffix, what it has (`ended-hold`, `subscription`,
/// or `host` when the scenario's next record is its part), its Items (barcode, `loan` or
/// nothing).
type Made = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// The recorder's scenarios: name and records, as in `item_batch_delete_records.pl`.
const SCENARIOS: &[(&str, &[Made])] = &[
    ("free record", &[("", "ended-hold", &[("FICT-R01", "")])]),
    (
        "one of two listed",
        &[("", "", &[("FICT-R02", ""), ("FICT-R03", "")])],
    ),
    (
        "both listed",
        &[("", "", &[("FICT-R04", ""), ("FICT-R05", "")])],
    ),
    (
        "one refused",
        &[("", "", &[("FICT-R06", "loan"), ("FICT-R07", "")])],
    ),
    (
        "two records, listed backwards",
        &[
            (" X", "", &[("FICT-R08", "")]),
            (" Y", "", &[("FICT-R09", "")]),
        ],
    ),
    (
        "with a subscription",
        &[("", "subscription", &[("FICT-R10", "")])],
    ),
    (
        "host of a part",
        &[
            (" host", "host", &[("FICT-R11", "")]),
            (" part", "", &[("FICT-R12", "")]),
        ],
    ),
    ("not asked", &[("", "", &[("FICT-R13", "")])]),
];

/// What Koha did with one job.
#[derive(Debug, Default)]
struct Job {
    listed: Vec<String>,
    delete_empty: bool,
    deleted: Vec<String>,
    refused: Vec<(String, String)>,
    /// Each record's title and whether it was deleted.
    records: Vec<(String, bool)>,
    /// The records deleted, in the order the job deleted them.
    gone: Vec<String>,
    /// The 245$a kept for each deleted record.
    metadata: Vec<(String, String)>,
    /// Each ended hold's record, whether it lost it, and whether it names it as deleted.
    ended: Vec<(String, bool, bool)>,
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn recording() -> BTreeMap<String, Job> {
    let mut jobs: BTreeMap<String, Job> = BTreeMap::new();
    for line in include_str!("data/koha-item-batch-delete-records-oracle.tsv").lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (kind, rest) = fields.split_first().unwrap();
        if *kind == "pref" {
            continue;
        }
        let job = jobs.entry(rest.first().unwrap().to_string()).or_default();
        let field = |at: usize| rest.get(at).copied().unwrap_or_default().to_owned();
        match *kind {
            "job" => {
                job.listed = words(&field(1));
                job.delete_empty = field(2) == "1";
            }
            "deleted" => job.deleted.push(field(1)),
            "refused" => job.refused.push((field(1), field(2))),
            "record" => job.records.push((field(1), field(2) == "deleted")),
            "gone" => job.gone.push(field(1)),
            "metadata" => job.metadata.push((field(1), field(2))),
            "ended" => job.ended.push((field(1), field(2) == "1", field(3) == "1")),
            other => panic!("unknown line {other}"),
        }
    }
    jobs
}

fn koha_reason(refusal: DeleteRefusal) -> &'static str {
    match refusal {
        DeleteRefusal::OnLoan => "book_on_loan",
        other => panic!("not in this recording: {other:?}"),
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

/// A record's title, as the recorder writes it.
fn title(scenario: &str, suffix: &str) -> String {
    format!("Registro ficticio ({scenario}){suffix}")
}

/// Every scenario's records, each with its control number, its Items in the recorder's
/// order, and a part naming its host by the host's control number (`773$w`).
fn records() -> Vec<u8> {
    let mut out = Vec::new();
    let mut number = 9_660_000;
    for (name, made) in SCENARIOS {
        let mut host: Option<String> = None;
        for (suffix, has, items) in *made {
            number += 1;
            let control = number.to_string();
            let mut fields = vec![
                Field::Control {
                    tag: Tag::new(*b"001"),
                    value: control.as_bytes().to_vec(),
                },
                data(*b"245", &[(b'a', &title(name, suffix))]),
            ];
            if let Some(host) = host.take() {
                // Without an agency, the title says whether the number is of the record here
                // (parts-and-host.md, item 8). Koha does not look at it.
                let of = title(name, " host");
                fields.push(data(*b"773", &[(b'w', &host), (b't', &of)]));
            }
            if *has == "host" {
                host = Some(control.clone());
            }
            fields.push(data(*b"999", &[(b'c', &control)]));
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

/// The records, then the loans, ended holds and subscriptions as raw rows, as the
/// recorder makes them; the Item numbers by barcode.
fn library(dir: &Path) -> HashMap<String, i64> {
    let store = open(dir);
    for (table, code) in [(CodeTable::Branch, "FICA"), (CodeTable::ItemType, "FICL")] {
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
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                  expires, reading_history)
                 SELECT 5, 'FICT-P1', 'Fictícia', id, 1, '2026-01-31', '2027-01-31', 1
                 FROM branches WHERE name = 'FICA';",
        )
        .unwrap();
    for (name, made) in SCENARIOS {
        for (suffix, has, items) in *made {
            let (first, _) = items.first().unwrap();
            for (barcode, what) in *items {
                if *what == "loan" {
                    set_up(&connection, "loan", barcode);
                }
            }
            if matches!(*has, "ended-hold" | "subscription") {
                set_up(&connection, has, first);
            }
            if *has == "host" {
                // The import resolved the part's `773$w` to this record.
                let hosts: i64 = connection
                    .query_row(
                        "SELECT count(*) FROM instance_hosts h JOIN instances n ON n.id = h.host_id
                         WHERE n.title = ?1",
                        [title(name, suffix)],
                        |row| row.get(0),
                    )
                    .unwrap();
                assert_eq!(hosts, 1, "{name}: host link");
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

/// One raw row for `what`, on the record of the Item `barcode`.
fn set_up(connection: &Connection, what: &str, barcode: &str) {
    let sql = match what {
        "loan" => {
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, 5, home_branch, '2026-12-01', '2026-12-20', 0 FROM items WHERE barcode = ?1"
        }
        // A hold the Item filled, ended.
        "ended-hold" => {
            "INSERT INTO ended_holds (patron_id, instance_id, item_id, pickup_id, placed_on,
                                      ended_at, outcome)
             SELECT 5, instance_id, id, home_branch, '2026-11-01',
                    '2026-11-05T10:00:00-03:00[America/Sao_Paulo]', 'FILLED'
             FROM items WHERE barcode = ?1"
        }
        "subscription" => {
            "INSERT INTO subscriptions (instance_id, branch_id, frequency_id, pattern_id, value_x,
                 value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date)
             SELECT instance_id, home_branch, 7, 1, 1, 0, 0, 0, 0, 0, '2026-01-15', '2026-01-15'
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
fn the_records_deleted_with_their_items_match_the_oracle() {
    let jobs = recording();
    assert_eq!(jobs.len(), SCENARIOS.len());
    let dir = tempfile::tempdir().unwrap();
    let numbers = library(dir.path());
    let barcode_of: HashMap<i64, &str> = numbers
        .iter()
        .map(|(barcode, id)| (*id, barcode.as_str()))
        .collect();
    let store = open(dir.path());
    for (name, _) in SCENARIOS {
        let koha = &jobs[*name];
        let listed: Vec<ItemId> = koha
            .listed
            .iter()
            .map(|barcode| ItemId(numbers[barcode]))
            .collect();
        let deletion = ItemDeletion::new(listed).unwrap();
        let deletion = if koha.delete_empty {
            deletion.deleting_empty()
        } else {
            deletion
        };
        let output = store
            .submit(WriteCommand::Catalog(CatalogCommand::DeleteItems(deletion)))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::Catalog(CatalogOutput::ItemsDeleted(answer)) = output else {
            panic!("expected the deletion, got {output:?}")
        };
        let mut deleted = Vec::new();
        let mut refused = Vec::new();
        for outcome in &answer.items {
            let barcode = barcode_of[&outcome.item.0].to_owned();
            match outcome.result {
                DeletedResult::Deleted => deleted.push(barcode),
                DeletedResult::Refused(reason) => {
                    refused.push((barcode, koha_reason(reason).to_owned()));
                }
                DeletedResult::Gone => panic!("{name}: {barcode} gone"),
            }
        }
        assert_eq!(deleted, koha.deleted, "{name}: deleted Items");
        assert_eq!(refused, koha.refused, "{name}: refused Items");
        let gone: Vec<String> = answer
            .records
            .iter()
            .filter(|record| matches!(record.result, RecordResult::Deleted { .. }))
            .map(|record| record.title.clone())
            .collect();
        let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
        let records = records_of(&connection, koha);
        match *name {
            // Section 5: Koha deletes a record with a subscription, and a host of a part;
            // Elzevir keeps them, and says why.
            "with a subscription" | "host of a part" => {
                let (title, _) = koha.records.first().unwrap();
                assert_eq!(
                    koha.gone,
                    std::slice::from_ref(title),
                    "{name}: Koha deleted it"
                );
                let reason = if *name == "host of a part" {
                    KeepRecord::HostOrPart
                } else {
                    KeepRecord::Subscription
                };
                let kept: Vec<_> = answer.records.iter().map(|record| record.result).collect();
                assert_eq!(kept, [RecordResult::Kept { reason }], "{name}");
                assert!(gone.is_empty(), "{name}: Elzevir deleted none");
                assert!(records.iter().all(|(_, deleted)| !deleted), "{name}");
            }
            _ => {
                assert_eq!(gone, koha.gone, "{name}: records deleted, in order");
                assert_eq!(records, koha.records, "{name}: records");
                check_kept(&connection, koha);
            }
        }
    }
}

/// Each of the job's records, by its title, and whether the store deleted it.
fn records_of(connection: &Connection, koha: &Job) -> Vec<(String, bool)> {
    koha.records
        .iter()
        .map(|(title, _)| {
            let deleted: bool = connection
                .query_row(
                    "SELECT NOT EXISTS (SELECT 1 FROM instances WHERE title = ?1)",
                    [title],
                    |row| row.get(0),
                )
                .unwrap();
            (title.clone(), deleted)
        })
        .collect()
}

/// What the store kept of each deleted record: its MARC, with the title Koha kept, and its
/// ended hold, still naming it while the record is gone (item 32).
fn check_kept(connection: &Connection, koha: &Job) {
    for (title, kept_title) in &koha.metadata {
        let marcxml: String = connection
            .query_row(
                "SELECT marcxml FROM deleted_instances WHERE title = ?1",
                [title],
                |row| row.get(0),
            )
            .unwrap();
        let field = format!(r#"<subfield code="a">{kept_title}</subfield>"#);
        assert!(marcxml.contains(&field), "{title}: {marcxml}");
    }
    for (title, lost, names) in &koha.ended {
        let (instance_gone, names_deleted): (bool, bool) = connection
            .query_row(
                "SELECT NOT EXISTS (SELECT 1 FROM instances WHERE id = h.instance_id),
                        EXISTS (SELECT 1 FROM deleted_instances d
                                WHERE d.id = h.instance_id AND d.title = ?1)
                 FROM ended_holds h WHERE h.patron_id = 5 AND h.instance_id IN (
                     SELECT id FROM deleted_instances WHERE title = ?1
                     UNION SELECT id FROM instances WHERE title = ?1)",
                [title],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((instance_gone, names_deleted), (*lost, *names), "{title}");
    }
}
