// SPDX-License-Identifier: GPL-3.0-or-later
//! A serial that changed its name twice, through the whole loop: import, the outbox, the
//! indexer and the search; and the same for records stored before the catalog read their
//! linking entries (docs/specs/catalog/linking-entries.md, items 11 and 12).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::path::Path;

use elzevir_app::catalog::{CatalogReader, InstanceView};
use elzevir_app::export::{ExportOptions, RecordFormat, export_marc21, export_record};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// Takes a catalog back to the version before: no description says a relation.
const FORGET: &str = "DELETE FROM statements WHERE parent IS NULL
        AND property = (SELECT id FROM ontology_names WHERE name = 'relation');
    PRAGMA user_version = 239;";

fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn serial(title: &str, links: Vec<Field>) -> Record {
    let mut fields = vec![data(*b"245", *b"00", &[(b'a', title)])];
    fields.extend(links);
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields,
    }
}

/// The bulletin (1) became a review (2), which became a journal (3); the journal has a
/// supplement that is not in the catalog. All fictional.
fn chain() -> Vec<u8> {
    let records = [
        serial(
            "Boletim do Farol",
            vec![data(
                *b"785",
                *b"10",
                &[(b't', "Revista da Costa"), (b'7', "cnas")],
            )],
        ),
        serial(
            "Revista da Costa",
            vec![
                data(*b"780", *b"00", &[(b't', "Boletim do Farol")]),
                data(*b"785", *b"00", &[(b't', "Jornal das Marés")]),
            ],
        ),
        serial(
            "Jornal das Marés",
            vec![
                data(*b"770", *b"0 ", &[(b't', "Suplemento infantil")]),
                data(*b"780", *b"00", &[(b't', "Revista da Costa")]),
            ],
        ),
    ];
    let mut file = Vec::new();
    for record in records {
        record.write_iso2709(&mut file).unwrap();
    }
    file
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn indexed(store: &ElzevirStore, index: &TantivyIndex) {
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(64).unwrap(),
    };
    index_pending(store, store, index, &options).unwrap();
}

fn found(index: &TantivyIndex, text: &str) -> Vec<i64> {
    let query = SearchQuery {
        text,
        rows: None,
        filters: &[],
        years: None,
        sort: None,
        acquired: None,
        within: None,
    };
    let hits: BTreeSet<i64> = index
        .search(&query, SearchScope::Staff, 0, 50)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance.0)
        .collect();
    hits.into_iter().collect()
}

fn exported(store: &ElzevirStore) -> Vec<u8> {
    let mut out = Vec::new();
    export_marc21(store, &mut out, &ExportOptions::default()).unwrap();
    out
}

fn view(store: &ElzevirStore, id: i64) -> InstanceView {
    store.instance(InstanceId(id)).unwrap().unwrap()
}

#[test]
fn a_serial_is_found_by_the_titles_before_and_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import_marc21(chain().as_slice(), &store, &ImportOptions::default()).unwrap();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    indexed(&store, &index);
    assert_eq!(found(&index, "boletim farol"), [1, 2]);
    assert_eq!(found(&index, "revista costa"), [1, 2, 3]);
    // A supplement is another resource, not another title of this one.
    assert!(found(&index, "suplemento infantil").is_empty());
    // The other titles shown are the record's own.
    assert!(view(&store, 2).other_titles.is_empty());
    assert_eq!(exported(&store), chain());
}

/// Records stored by the version before: their descriptions say nothing of the fields.
#[test]
fn the_pass_gives_stored_records_their_relations_and_loses_no_field() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import_marc21(chain().as_slice(), &store, &ImportOptions::default()).unwrap();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    indexed(&store, &index);
    let before = view(&store, 2);
    drop(store);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(FORGET)
        .unwrap();

    let store = open(dir.path());
    let after = view(&store, 2);
    assert_eq!(after.chain_titles, ["Boletim do Farol", "Jornal das Marés"]);
    assert_eq!(after.chain_titles, before.chain_titles);
    // A new version, so the cached pages and the harvesters see it, and a place in the
    // index queue.
    assert!(after.version > before.version);
    indexed(&store, &index);
    assert_eq!(found(&index, "boletim farol"), [1, 2]);
    assert_eq!(exported(&store), chain());
    drop(store);

    // Run again, the pass finds nothing to add.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("PRAGMA user_version = 239;")
        .unwrap();
    let store = open(dir.path());
    assert_eq!(view(&store, 2).version, after.version);
    assert_eq!(view(&store, 2).chain_titles, after.chain_titles);
}

/// An upgrade that stops half way, here at the last record, leaves the version and the
/// records of before, and the next start does it all.
#[test]
fn an_interrupted_pass_leaves_the_catalog_at_the_version_before() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = open(dir.path());
    import_marc21(chain().as_slice(), &store, &ImportOptions::default()).unwrap();
    drop(store);
    let state = || -> (i64, i64, i64) {
        rusqlite::Connection::open(&path)
            .unwrap()
            .query_row(
                "SELECT (SELECT user_version FROM pragma_user_version),
                        (SELECT count(*) FROM statements), (SELECT sum(row_version) FROM works)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
    };
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection.execute_batch(FORGET).unwrap();
    connection
        .execute_batch(
            "CREATE TRIGGER stop BEFORE UPDATE ON works WHEN NEW.id = 3
             BEGIN SELECT RAISE(ABORT, 'stopped'); END;",
        )
        .unwrap();
    let before = state();
    assert_eq!(before.0, 239);
    let stopped = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler);
    assert!(stopped.is_err());
    assert_eq!(state(), before);

    connection.execute_batch("DROP TRIGGER stop").unwrap();
    drop(connection);
    let store = open(dir.path());
    assert_eq!(view(&store, 3).chain_titles, ["Revista da Costa"]);
    assert_eq!(exported(&store), chain());
}

/// A record read from UNIMARC keeps its MARC21 projection too: the pass completes it, and
/// the record still goes out as it came.
#[test]
fn the_pass_reads_the_entries_of_a_unimarc_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut original = Vec::new();
    Record {
        leader: *b"00000nas  2200000   4500",
        fields: vec![
            data(*b"200", *b"1 ", &[(b'a', "Revista da Costa")]),
            data(
                *b"430",
                *b" 1",
                &[(b'1', "2001 "), (b'a', "Boletim do Farol")],
            ),
        ],
    }
    .write_iso2709(&mut original)
    .unwrap();
    import_marc21(original.as_slice(), &store, &ImportOptions::default()).unwrap();
    let out = |store: &ElzevirStore| {
        let limits = Limits::default();
        export_record(store, InstanceId(1), RecordFormat::Unimarc, &limits)
            .unwrap()
            .unwrap()
    };
    let before = out(&store);
    assert_eq!(view(&store, 1).chain_titles, ["Boletim do Farol"]);
    drop(store);

    // As the version before kept it: the projection without the entry.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let projection: Vec<u8> = connection
        .query_row("SELECT record FROM source_records", [], |row| row.get(0))
        .unwrap();
    let mut without = Record::from_ref(&RecordRef::parse(&projection, &Limits::default()).unwrap());
    without
        .fields
        .retain(|field| *field.tag().as_bytes() != *b"780");
    let mut bytes = Vec::new();
    without.write_iso2709(&mut bytes).unwrap();
    assert!(bytes.len() < projection.len());
    connection
        .execute("UPDATE source_records SET record = ?1", [&bytes])
        .unwrap();
    connection.execute_batch(FORGET).unwrap();
    drop(connection);

    let store = open(dir.path());
    assert_eq!(view(&store, 1).chain_titles, ["Boletim do Farol"]);
    assert_eq!(out(&store), before);
    assert_eq!(before, original);
}

/// The time, the memory and the disk the upgrade takes in a library of 300,000 serials that all changed
/// their name, the worst case: a record without linking entries is only read.
#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn measure_the_pass_over_a_large_catalog() {
    const RECORDS: i64 = 300_000;
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut file = Vec::new();
    for number in 0..RECORDS {
        serial(
            &format!("Revista {number}"),
            vec![data(
                *b"780",
                *b"00",
                &[(b't', "Boletim do Farol"), (b'w', "(XX-Ficticia)70001")],
            )],
        )
        .write_iso2709(&mut file)
        .unwrap();
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    drop(store);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(FORGET)
        .unwrap();
    drop(file);
    let megabytes = |file: &str| {
        std::fs::metadata(dir.path().join(file)).map_or(0, |found| found.len()) / 1_000_000
    };
    let (memory, database) = (resident(), megabytes("elzevir.db"));
    let start = std::time::Instant::now();
    let store = open(dir.path());
    let elapsed = start.elapsed();
    println!(
        "pass over {RECORDS} records: {elapsed:?}; memory {memory}, then {}; database \
         {database} MB, then {} MB and a log of {} MB",
        resident(),
        megabytes("elzevir.db"),
        megabytes("elzevir.db-wal"),
    );
    assert_eq!(view(&store, RECORDS).chain_titles, ["Boletim do Farol"]);
}

/// What Linux says of this process's memory: now, and at its highest since it was reset.
fn resident() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    // Resets the highest mark for the next reading.
    std::fs::write("/proc/self/clear_refs", "5").ok();
    status
        .lines()
        .filter(|line| line.starts_with("VmHWM") || line.starts_with("VmRSS"))
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join(", ")
}
