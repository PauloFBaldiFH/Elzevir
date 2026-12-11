// SPDX-License-Identifier: GPL-3.0-or-later
//! A deleted Item's number is never given again, since its history keeps it
//! (docs/specs/catalog/item-batches.md, item 27).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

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
fn record(number: &str, barcodes: &[&str]) -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: number.as_bytes().to_vec(),
        },
        data(*b"245", &[(b'a', "Livro fictício")]),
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

fn import(store: &ElzevirStore, file: &[u8]) {
    let report = import_marc21(file, store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
}

fn numbers(store: &ElzevirStore) -> Vec<(String, i64)> {
    store
        .readers()
        .read(|c| {
            c.prepare("SELECT barcode, id FROM items ORDER BY id")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect()
        })
        .unwrap()
}

#[test]
fn a_new_item_never_takes_a_deleted_items_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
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
    import(&store, &record("9620001", &["FICT-D1", "FICT-D2"]));
    let before = numbers(&store);
    let last = before.last().unwrap().1;
    drop(store);
    // The newest Item is deleted, its number kept in `deleted_items`, as the delete
    // command of part b1 does.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(&format!(
            "PRAGMA foreign_keys = ON;
             INSERT INTO deleted_items (id, instance_id, title, barcode, home_branch,
                                        holding_branch, policy_id, not_for_loan, damaged,
                                        lost, withdrawn, restricted, deleted_at)
             SELECT id, instance_id, 'Livro fictício', barcode, home_branch, holding_branch,
                    policy_id, 0, 0, 0, 0, 0, '2026-12-11T15:00:00-03:00'
             FROM items WHERE id = {last};
             INSERT INTO local_uses (item_id, branch_id, used_at)
             SELECT id, home_branch, '2026-12-10' FROM items WHERE id = {last};
             DELETE FROM statements WHERE subject_kind = 4 AND subject_id = {last};
             DELETE FROM items WHERE id = {last};"
        ))
        .unwrap();
    drop(connection);
    let store = open(dir.path());
    import(&store, &record("9620002", &["FICT-D3"]));
    let after = numbers(&store);
    assert_eq!(after.len(), 2);
    let (barcode, number) = after.last().unwrap();
    assert_eq!(barcode, "FICT-D3");
    assert_eq!(*number, last + 1, "the deleted number {last} stays taken");
}
