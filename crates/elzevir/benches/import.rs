// SPDX-License-Identifier: GPL-3.0-or-later
//! The whole MARC import with the search index (task 9.9 of doc 03; goal in
//! docs/specs/migration/performance.md, section 3): records read, decoded, mapped, written
//! by the writer and indexed alongside, as `elzevir import` does it, on a fresh data
//! directory each time. Run with `cargo bench -p elzevir --bench import`.
//!
//! The catalog is the staff export repeated without barcodes, so its copies do not
//! collide. `import only` stops when the writer has committed the last record, so the two
//! measurements tell the writer's share from the index's. `import under a number` is the same
//! as `import only`, keeping what the import did so that it can be undone
//! (docs/specs/catalog/undoing-an-import.md, item 14).
#![expect(clippy::unwrap_used, reason = "benchmark binary: fails loudly")]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::mpsc;
use std::time::Duration;

use criterion::{BatchSize, Criterion, Throughput, criterion_group};
use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::register::{ImportSource, ImportWay};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, index_alongside};
use elzevir_marc::{Field, Limits, MarcReader, Record};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use tempfile::TempDir;

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
/// Copies of the 200-record export: 20,000 records per run, about the size of the copy
/// the goal is measured on. With fewer, the import ends before the indexer's first run, and
/// the bench measures an index built after the import instead of alongside it.
const COPIES: usize = 100;
/// The pause between index runs of `elzevir import` (`INDEX_INTERVAL` of the binary).
const INDEX_PAUSE: Duration = Duration::from_secs(1);

/// A fresh data directory with the export's codes, its store and an empty index.
struct Fresh {
    store: ElzevirStore,
    index: TantivyIndex,
    // Kept until the run ends: dropping it removes the directory.
    _directory: TempDir,
}

/// The store's settings, with another `bulk_window` when `ELZEVIR_BENCH_WINDOW` gives one:
/// 1024 is the whole queue, as it was before the window.
fn settings() -> StoreConfig {
    let window = std::env::var("ELZEVIR_BENCH_WINDOW")
        .ok()
        .map(|places| places.parse().unwrap());
    let default = StoreConfig::default();
    StoreConfig {
        bulk_window: window.unwrap_or(default.bulk_window),
        ..default
    }
}

fn whole_import(criterion: &mut Criterion) {
    let export = without_barcodes(STAFF_EXPORT);
    let file = export.repeat(COPIES);
    let records = u64::try_from(200 * COPIES).unwrap();
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let options = ImportOptions {
        parallelism: Parallelism::Threads(cores),
        ..ImportOptions::default()
    };
    let mut group = criterion.benchmark_group("marc21 import");
    // Each run takes about ten seconds: ten of them, in two or three minutes.
    group.sample_size(10);
    group.measurement_time(Duration::from_mins(2));
    group.throughput(Throughput::Elements(records));
    group.bench_function("with index", |bench| {
        bench.iter_batched(
            || fresh(&export),
            |fresh| {
                // As `elzevir import` does: the index is built alongside, and the run ends
                // when it holds every record.
                let index_options = IndexOptions {
                    parallelism: Parallelism::Serial,
                    ..IndexOptions::default()
                };
                let (report, indexed) = std::thread::scope(|scope| {
                    let (writing, done) = mpsc::channel::<()>();
                    let (store, index) = (&fresh.store, &fresh.index);
                    let index_options = &index_options;
                    let indexer = scope.spawn(move || {
                        index_alongside(store, store, index, index_options, &done, INDEX_PAUSE)
                    });
                    let report = import_marc21(file.as_slice(), &fresh.store, &options);
                    drop(writing);
                    (report, indexer.join())
                });
                assert_eq!(report.unwrap().imported, records);
                assert_eq!(indexed.unwrap().unwrap().indexed, records);
                fresh
            },
            BatchSize::PerIteration,
        );
    });
    group.bench_function("import only", |bench| {
        bench.iter_batched(
            || fresh(&export),
            |fresh| {
                let report = import_marc21(file.as_slice(), &fresh.store, &options).unwrap();
                assert_eq!(report.imported, records);
                fresh
            },
            BatchSize::PerIteration,
        );
    });
    group.bench_function("import under a number", |bench| {
        bench.iter_batched(
            || fresh(&export),
            |fresh| {
                let source = ImportSource::new(ImportWay::File, None, None);
                let numbered = fresh.store.open_import(None, source, now()).unwrap();
                let report = import_marc21(file.as_slice(), &numbered, &options).unwrap();
                assert_eq!(report.imported, records);
                assert!(numbered.close(report.read, now()).unwrap().is_some());
                fresh
            },
            BatchSize::PerIteration,
        );
    });
    group.finish();
}

/// A fixed time: the bench measures no clock.
fn now() -> jiff::Timestamp {
    jiff::Timestamp::UNIX_EPOCH
}

fn fresh(export: &[u8]) -> Fresh {
    let directory = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &directory.path().join("elzevir.db"),
        &settings(),
        ElzevirHandler,
    )
    .unwrap();
    create_codes(&store, export);
    std::fs::create_dir(directory.path().join("index")).unwrap();
    // On one thread, as `elzevir import` writes it alongside the import.
    let index = TantivyIndex::open(&directory.path().join("index"), Parallelism::Serial).unwrap();
    Fresh {
        store,
        index,
        _directory: directory,
    }
}

/// The export without `952$p`, so that its copies do not collide on barcodes.
fn without_barcodes(file: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut reader = MarcReader::new(file, Limits::default());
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

/// Creates the branches and item types the export refers to.
fn create_codes(store: &ElzevirStore, file: &[u8]) {
    let mut branches = BTreeSet::new();
    let mut item_types = BTreeSet::new();
    let mut reader = MarcReader::new(file, Limits::default());
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        record.marc21_to_utf8();
        for item in marc_to_bibframe(&record, None).unwrap().items.into_marc() {
            branches.insert(item.home_branch);
            branches.insert(item.holding_branch);
            item_types.insert(item.item_type);
        }
    }
    let named = |table: CodeTable| {
        move |code: String| {
            CatalogCommand::NameCodes(vec![NamedCode {
                table,
                name: code.clone(),
                code,
            }])
        }
    };
    let commands = (branches.into_iter().map(named(CodeTable::Branch)))
        .chain(item_types.into_iter().map(named(CodeTable::ItemType)));
    for command in commands {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
}

criterion_group!(benches, whole_import);

fn main() {
    // `cargo bench` passes `--bench`. Test runners that list or run every target get
    // nothing, instead of a minute of imports.
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    benches();
    Criterion::default().configure_from_args().final_summary();
}
