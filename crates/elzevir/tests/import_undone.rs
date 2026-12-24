// SPDX-License-Identifier: GPL-3.0-or-later
//! Importing 1,000 records and undoing it, in the database and in the index
//! (docs/specs/catalog/undoing-an-import.md, items 15 to 24): the acceptance of `W3-06`.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::undoing::undo_import;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BatchId;
use elzevir_marc::{Field, Limits, MarcReader, Record};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use jiff::Timestamp;

use common::{STAFF_EXPORT, imported};

/// Who imports and undoes.
const CATALOGER: StaffId = StaffId(1);

/// Words the records have, common and rare.
const WORDS: [&str; 5] = ["historia", "brasil", "medici", "de", "anuario estatistico"];

/// The export without `952$p`, so that its copies do not collide on barcodes.
fn without_barcodes() -> Vec<u8> {
    let mut out = Vec::new();
    let mut reader = MarcReader::new(STAFF_EXPORT, Limits::default());
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        for field in &mut record.fields {
            if let Field::Data { tag, subfields, .. } = field
                && tag.as_bytes() == b"952"
            {
                subfields.retain(|subfield| subfield.code != b'p');
            }
        }
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

fn import_a_thousand(store: &ElzevirStore) -> BatchId {
    let file = without_barcodes().repeat(5);
    let source = ImportSource::new(ImportWay::File, None, None);
    let at = Timestamp::UNIX_EPOCH;
    let numbered = store.open_import(None, source, at).unwrap();
    let report = import_marc21(file.as_slice(), &numbered, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1_000);
    numbered.close(report.read, at).unwrap().unwrap()
}

/// How many Hubs, Works, Instances, Items, agents and subjects there are.
fn counts(db: &rusqlite::Connection) -> [i64; 6] {
    ["hubs", "works", "instances", "items", "agents", "subjects"].map(|table| {
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    })
}

/// Brings the index up to date: how many records it finds for each of [`WORDS`].
fn found(store: &ElzevirStore, index: &TantivyIndex) -> [usize; 5] {
    index_pending(store, store, index, &IndexOptions::default()).unwrap();
    WORDS.map(|word| {
        index
            .search(&SearchQuery::words(word), SearchScope::Staff, 0, 0)
            .unwrap()
            .total
    })
}

#[test]
fn a_thousand_records_undone_leave_the_database_and_the_index_as_before() {
    let (dir, store) = imported();
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'fixture');
         INSERT INTO staff_permissions VALUES (1, 'staff_interface'), (1, 'delete_records');",
    )
    .unwrap();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let before = (counts(&db), found(&store, &index));
    assert!(before.1.iter().all(|found| *found > 0), "{before:?}");

    let batch = import_a_thousand(&store);
    let filled = found(&store, &index);
    // Five copies of each record beside the one that was there.
    assert_eq!(filled, before.1.map(|found| found * 6));
    let done = undo_import(&store, CATALOGER, batch, Timestamp::UNIX_EPOCH).unwrap();
    assert_eq!((done.back, done.left), (1_000, 0));
    assert_eq!((counts(&db), found(&store, &index)), before);

    // Again, with one Item on loan: 999 go and that one stays, listed with its reason.
    let batch = import_a_thousand(&store);
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (5, 'Leitores', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
             SELECT 5, 'L-5', 'Fictícia', min(id), 5, '2026-01-01', '2099-01-01' FROM branches;
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             SELECT id, 5, home_branch, '2026-12-01', '2026-12-20', 0
             FROM items ORDER BY id DESC LIMIT 1;",
    )
    .unwrap();
    let done = undo_import(&store, CATALOGER, batch, Timestamp::UNIX_EPOCH).unwrap();
    assert_eq!((done.back, done.left), (999, 1));
    assert_eq!(counts(&db)[2], before.0[2] + 1);
    let stayed: Vec<(i64, String)> = db
        .prepare(
            "SELECT entity_id, obstacle FROM import_batch_rows
             WHERE batch_id = ?1 AND state = 2 AND entity_kind = 3",
        )
        .unwrap()
        .query_map([batch.0], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let lent: i64 = db
        .query_row(
            "SELECT i.instance_id FROM loans l JOIN items i ON i.id = l.item_id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stayed, [(lent, "item:on-loan".to_owned())]);
}
