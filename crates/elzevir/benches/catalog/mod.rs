// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalogs the benches measure: the staff export repeated up to a size, kept in a
//! directory between runs (`ELZEVIR_BENCH_DIR`), with the headings of the export or with
//! distinct ones ([`Terms`]).

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_marc::{Field, Limits, MarcReader, Record};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;

pub(crate) const STAFF_EXPORT: &[u8] =
    include_bytes!("../../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

/// Records of the export, the size of one copy.
const EXPORT_RECORDS: usize = 200;

/// Commits of one copy each that end a catalog with distinct terms, as a server that
/// receives edits a few at a time leaves small segments beside the large ones.
const SMALL_COMMITS: usize = 24;

/// Which headings the copies of the export carry.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Terms {
    /// The export's own: a million records share some four hundred subjects and two
    /// hundred names, so every facet's dictionary stays small.
    Repeated,
    /// Names, subjects and series drawn from pools that grow with the catalog (a fifth,
    /// a tenth and a fiftieth of its records: 200 000 names, 100 000 subjects and 20 000
    /// series in a million), a few of them common and most of them rare, as in a real
    /// catalog. The facets' dictionaries then grow with the catalog, which is what the
    /// cost of counting depends on (docs/performance/2026-12-otimizacao.md).
    Distinct,
    /// Distinct headings, every other text a random draw of words from the export, each as
    /// often as the export uses it, and random digits in the numbers and call numbers. No
    /// phrase repeats from one record to another, so the size of the export, 200 records,
    /// leaves no trace for a compressor to find.
    Varied,
}

impl Terms {
    /// `ELZEVIR_BENCH_TERMS=distinct` asks for distinct headings.
    pub(crate) fn from_env() -> Self {
        match std::env::var("ELZEVIR_BENCH_TERMS").as_deref() {
            Ok("distinct") => Self::Distinct,
            _ => Self::Repeated,
        }
    }
}

/// The catalog size asked for with `ELZEVIR_BENCH_RECORDS` (default 1 000 000).
pub(crate) fn records_asked() -> usize {
    std::env::var("ELZEVIR_BENCH_RECORDS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1_000_000)
}

/// The directory `ELZEVIR_BENCH_DIR` keeps the catalog in, if set.
pub(crate) fn kept_directory() -> Option<PathBuf> {
    std::env::var_os("ELZEVIR_BENCH_DIR").map(PathBuf::from)
}

/// The catalog in `directory`: the one a previous run kept there, or a new one of
/// `records` records. Whether it was already there.
pub(crate) fn open_or_build(
    directory: &Path,
    records: usize,
    terms: Terms,
) -> (ElzevirStore, TantivyIndex, bool) {
    std::fs::create_dir_all(directory).unwrap();
    let reused = directory.join("elzevir.db").exists();
    let (store, index) = if reused {
        reopened(directory)
    } else {
        catalog(directory, records, terms)
    };
    (store, index, reused)
}

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "mimalloc",
            counters: None,
        }
    }
}

/// The whole router over `store` and `index`, with the default configuration.
pub(crate) fn app(store: &Arc<ElzevirStore>, index: &Arc<TantivyIndex>) -> axum::Router {
    router(AppState::new(
        Arc::clone(store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(store) as _,
            index: Arc::clone(index) as _,
        },
        StaffPorts {
            listing: Arc::clone(store) as _,
            records: Arc::clone(store) as _,
            editor: Arc::clone(store) as _,
            suggestions: Arc::clone(store) as _,
            items: Arc::clone(store) as _,
            statements: Arc::clone(store) as _,
            history: Arc::clone(store) as _,
            authorities: Arc::clone(store) as _,
            work_lists: Arc::clone(store) as _,
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    ))
}

/// A catalog a previous run kept, as it was left.
fn reopened(directory: &Path) -> (ElzevirStore, TantivyIndex) {
    let store = ElzevirStore::open(
        &directory.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    // A removed index is built again from the kept database.
    let fresh = !directory.join("index").exists();
    if fresh {
        std::fs::create_dir(directory.join("index")).unwrap();
    }
    let index = TantivyIndex::open(&directory.join("index"), Parallelism::Threads(cores)).unwrap();
    if fresh {
        index_all(&store, &index, cores);
    }
    (store, index)
}

/// A store and an index with `records` records.
fn catalog(directory: &Path, records: usize, terms: Terms) -> (ElzevirStore, TantivyIndex) {
    let store = ElzevirStore::open(
        &directory.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let file = without_barcodes(STAFF_EXPORT);
    create_codes(&store, &file);
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let options = ImportOptions {
        parallelism: Parallelism::Threads(cores),
        ..ImportOptions::default()
    };
    // The last copies come after the first indexing, one small commit each.
    let late = match terms {
        Terms::Distinct | Terms::Varied => SMALL_COMMITS.min(records / EXPORT_RECORDS / 2),
        Terms::Repeated => 0,
    };
    let pools = Pools::of(records);
    let started = Instant::now();
    let mut imported = 0;
    let mut copy = 0;
    let import = |copies: usize, copy: &mut usize| {
        let mut input = numbered_copies(&file, *copy, copies);
        if terms != Terms::Repeated {
            input = with_distinct_terms(&input, *copy, &pools);
        }
        if terms == Terms::Varied {
            input = with_drawn_words(&input, *copy);
        }
        *copy += copies;
        usize::try_from(
            import_marc21(input.as_slice(), &store, &options)
                .unwrap()
                .imported,
        )
        .unwrap()
    };
    // A thousand copies at a time keeps the input in memory small.
    let early = records.saturating_sub(late * EXPORT_RECORDS);
    while imported < early {
        let copies = (early - imported).div_ceil(EXPORT_RECORDS).min(1000);
        imported += import(copies, &mut copy);
    }
    println!(
        "imported {imported} records in {:.0} s",
        started.elapsed().as_secs_f64()
    );
    std::fs::create_dir(directory.join("index")).unwrap();
    let index = TantivyIndex::open(&directory.join("index"), Parallelism::Threads(cores)).unwrap();
    index_all(&store, &index, cores);
    for _ in 0..late {
        import(1, &mut copy);
        index_all(&store, &index, cores);
    }
    (store, index)
}

/// Indexes what the store holds and the index lacks.
fn index_all(store: &ElzevirStore, index: &TantivyIndex, cores: NonZeroUsize) {
    let started = Instant::now();
    let report = index_pending(
        store,
        store,
        index,
        &IndexOptions {
            parallelism: Parallelism::Threads(cores),
            batch: NonZeroUsize::new(50_000).unwrap(),
        },
    )
    .unwrap();
    println!(
        "indexed {} records in {:.0} s",
        report.indexed,
        started.elapsed().as_secs_f64()
    );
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

/// `count` copies of the export, numbered from `first`. Each copy's uniform titles
/// (`130` and `240 $a`) end with its number, such as ` c42`, so that every copy of a
/// record with a uniform title expresses a Hub of its own. Copied as they are, the 15
/// uniform titles of the export would gather all their copies in 15 Hubs (5,000 Works
/// each in a million records), and a page that shows one of those Works loads the whole
/// family: that was the bench's tail, not the search's. A real catalog has few Works
/// per Hub. The number is a word no query of the bench asks for.
fn numbered_copies(file: &[u8], first: usize, count: usize) -> Vec<u8> {
    let mut records = Vec::new();
    let mut reader = MarcReader::new(file, Limits::default());
    while let Some(record) = reader.next_record() {
        records.push(Record::from_ref(&record.unwrap()));
    }
    let mut out = Vec::with_capacity(file.len() * count);
    for copy in first..first + count {
        let suffix = format!(" c{copy}");
        for record in &records {
            let mut record = record.clone();
            for field in &mut record.fields {
                if let Field::Data { tag, subfields, .. } = field
                    && matches!(tag.as_bytes(), b"130" | b"240")
                {
                    for subfield in subfields
                        .iter_mut()
                        .filter(|subfield| subfield.code == b'a')
                    {
                        subfield.value.extend_from_slice(suffix.as_bytes());
                    }
                }
            }
            record.write_iso2709(&mut out).unwrap();
        }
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
    let commands = branches
        .into_iter()
        .map(|code| {
            CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                name: code.clone(),
                code,
            }])
        })
        .chain(item_types.into_iter().map(|code| {
            CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::ItemType,
                name: code.clone(),
                code,
            }])
        }));
    for command in commands {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
}

/// How many distinct names, subjects and series a catalog draws from.
struct Pools {
    names: usize,
    subjects: usize,
    series: usize,
}

impl Pools {
    fn of(records: usize) -> Self {
        Self {
            names: (records / 5).max(1),
            subjects: (records / 10).max(1),
            series: (records / 50).max(1),
        }
    }
}

/// `input` with the `$a` of every name (`100`, `700`), topical subject (`650`) and series
/// (`440`, `490`, `830`) replaced by a value drawn from `pools`. `first` is the number of
/// the input's first copy, so that every copy draws its own values and a run always
/// builds the same catalog.
fn with_distinct_terms(input: &[u8], first: usize, pools: &Pools) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut reader = MarcReader::new(input, Limits::default());
    let mut seed = u64::try_from(first)
        .unwrap()
        .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        for field in &mut record.fields {
            let Field::Data { tag, subfields, .. } = field else {
                continue;
            };
            let (label, pool) = match tag.as_bytes() {
                b"100" | b"700" => ("Benchname", pools.names),
                b"650" => ("Benchsubject", pools.subjects),
                b"440" | b"490" | b"830" => ("Benchseries", pools.series),
                _ => continue,
            };
            for subfield in subfields
                .iter_mut()
                .filter(|subfield| subfield.code == b'a')
            {
                seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let value = format!("{label} {:07}", drawn(seed, pool));
                subfield.value = value.into_bytes();
            }
        }
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

/// `input` with its text drawn word by word from the words of the export, but for the
/// headings, which are distinct already, and with random digits in its numbers
/// (`01X` to `09X`) and call numbers (`952 $o`). `first` is the number of the input's
/// first copy, as above.
fn with_drawn_words(input: &[u8], first: usize) -> Vec<u8> {
    let text = |tag: &[u8], code: u8| {
        matches!(tag, [b'1'..=b'8', ..])
            && !(code == b'a' && matches!(tag, b"100" | b"700" | b"650" | b"440" | b"490" | b"830"))
    };
    let mut words: Vec<Vec<u8>> = Vec::new();
    let mut reader = MarcReader::new(STAFF_EXPORT, Limits::default());
    while let Some(record) = reader.next_record() {
        for field in Record::from_ref(&record.unwrap()).fields {
            let Field::Data { tag, subfields, .. } = field else {
                continue;
            };
            for subfield in subfields {
                if text(tag.as_bytes(), subfield.code) {
                    words.extend(subfield.value.split(|b| *b == b' ').map(<[u8]>::to_vec));
                }
            }
        }
    }
    let mut out = Vec::with_capacity(input.len());
    let mut seed = u64::try_from(first).unwrap().wrapping_mul(0x9E37_79B9) | 1;
    let mut below = |limit: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        usize::try_from(seed % limit as u64).unwrap()
    };
    let mut reader = MarcReader::new(input, Limits::default());
    while let Some(record) = reader.next_record() {
        let mut record = Record::from_ref(&record.unwrap());
        for field in &mut record.fields {
            let Field::Data { tag, subfields, .. } = field else {
                continue;
            };
            for subfield in subfields {
                if matches!(
                    (tag.as_bytes(), subfield.code),
                    ([b'0', ..], _) | (b"952", b'o')
                ) {
                    for digit in subfield.value.iter_mut().filter(|b| b.is_ascii_digit()) {
                        *digit = b'0' + u8::try_from(below(10)).unwrap();
                    }
                }
                if !text(tag.as_bytes(), subfield.code) {
                    continue;
                }
                let drawn: Vec<&[u8]> = subfield
                    .value
                    .split(|b| *b == b' ')
                    .map(|_| words.get(below(words.len())).unwrap().as_slice())
                    .collect();
                subfield.value = drawn.join(&b' ');
            }
        }
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

/// A number below `pool` for `seed`: low numbers come often and high ones seldom, each
/// of the highest still about once in a catalog five times the pool.
fn drawn(seed: u64, pool: usize) -> usize {
    // SplitMix64, to spread consecutive seeds over all the bits.
    let mut mixed = seed;
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    mixed ^= mixed >> 31;
    // The square of a uniform share: half of the draws fall in the first quarter.
    let share = u128::from(mixed >> 32);
    let pool = u128::try_from(pool).unwrap();
    usize::try_from((share * share * pool) >> 64).unwrap()
}
