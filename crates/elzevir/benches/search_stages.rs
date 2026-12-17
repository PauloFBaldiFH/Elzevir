// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the time and the allocations of a public search go, stage by stage
//! (docs/performance/2026-12-otimizacao.md): the index search, the facet counts, the code
//! tables, the rows read from the store, and the whole request through the router. Run with
//! `cargo bench -p elzevir --bench search_stages` for times under mimalloc, as the server
//! runs, and with `--features alloc-count` for the bytes and allocations of each request
//! (times are then those of the counting system allocator). The catalog is the one of the
//! `opac` bench, with the same variables: `ELZEVIR_BENCH_DIR`, `ELZEVIR_BENCH_RECORDS` and
//! `ELZEVIR_BENCH_TERMS`; a data directory of a server (a copy of it, never the one in
//! use) opens the same way. Prints Markdown tables; it asserts nothing, because speed
//! depends on the machine.
#![expect(
    clippy::unwrap_used,
    clippy::print_stdout,
    clippy::float_arithmetic,
    clippy::cast_precision_loss,
    reason = "benchmark binary: fails loudly and prints its measurements"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::opac::{self, OpacSearch, Refined};
use elzevir_app::search::{Facet, Filter, SearchIndex, SearchQuery, SearchScope};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web_templates::url_encode;
use http_body_util::BodyExt;
use tantivy::schema::FieldType;
use tower::ServiceExt;

mod catalog;

#[cfg(feature = "alloc-count")]
#[global_allocator]
static GLOBAL: &stats_alloc::StatsAlloc<std::alloc::System> = &stats_alloc::INSTRUMENTED_SYSTEM;

#[cfg(not(feature = "alloc-count"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

const NARROW: &str = include_str!("../tests/data/koha-opac-search.tsv");
/// Words in most titles: a search for one matches a large share of the catalog.
const BROAD: [&str; 3] = ["a", "de", "o"];
/// Most runs of a stage, and the fewest once a stage has used its [`BUDGET`].
const REQUESTS: usize = 300;
const FEWEST: usize = 20;
/// Time after which a slow stage stops at [`FEWEST`] runs.
const BUDGET: Duration = Duration::from_secs(8);

fn main() {
    // `cargo bench` passes `--bench`; test runners that list every target get nothing.
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    let temporary = tempfile::tempdir().unwrap();
    let kept = catalog::kept_directory();
    let directory = kept.as_deref().unwrap_or(temporary.path());
    let (store, index, _) = catalog::open_or_build(
        directory,
        catalog::records_asked(),
        catalog::Terms::from_env(),
    );
    let store = Arc::new(store);
    let index = Arc::new(index);
    shape(&directory.join("index"));
    let app = catalog::app(&store, &index);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let narrow: Vec<&str> = NARROW
        .lines()
        .filter_map(|line| line.split('\t').next())
        .collect();
    let portuguese = [Filter {
        facet: Facet::Language,
        value: "por".to_owned(),
    }];
    let cases: [(&str, &[&str], &[Filter]); 5] = [
        ("broad words", &BROAD, &[]),
        ("narrow words", &narrow, &[]),
        ("no words (whole catalog)", &[""], &[]),
        ("filter alone (language)", &[""], &portuguese),
        ("broad words and a filter", &BROAD, &portuguese),
    ];
    println!();
    println!(
        "| Case | Stage | Matches | Runs | p50 ms | p95 ms | KB allocated | Allocations | Answer KB |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for (case, queries, filters) in cases {
        measure_case(&runtime, &app, (&store, &index), case, queries, filters);
    }
}

/// The rows of one case: each stage called apart, then whole requests.
fn measure_case(
    runtime: &tokio::runtime::Runtime,
    app: &Router,
    (store, index): (&ElzevirStore, &TantivyIndex),
    case: &str,
    queries: &[&str],
    filters: &[Filter],
) {
    let query = |n: usize| *queries.get(n % queries.len()).unwrap();
    let asked = |n: usize| SearchQuery {
        filters,
        ..SearchQuery::words(query(n))
    };
    let total = index
        .search(&asked(0), SearchScope::Public, 0, 20)
        .unwrap()
        .total;
    let row = |stage: &str, samples: Vec<Sample>| report(case, stage, total, samples);
    row(
        "index search, 20 hits",
        measured(|n| {
            index.search(&asked(n), SearchScope::Public, 0, 20).unwrap();
            0
        }),
    );
    row(
        "facet counts",
        measured(|n| {
            index.facets(&asked(n), SearchScope::Public).unwrap();
            0
        }),
    );
    row(
        "code tables",
        measured(|_| {
            store.codes().unwrap();
            0
        }),
    );
    row(
        "search and rows from the store",
        measured(|n| {
            let asked = OpacSearch {
                text: query(n),
                page: 1,
                refined: Refined {
                    filters,
                    ..Refined::default()
                },
                ..OpacSearch::default()
            };
            opac::search(index, store, None, &asked).unwrap();
            0
        }),
    );
    let filter = if filters.is_empty() {
        ""
    } else {
        "&f=language%3Apor"
    };
    let requests: [(&str, &str, &str, bool); 4] = [
        ("GET /search, page 1", "/search", "", false),
        ("GET /search, page 2", "/search", "&page=2", false),
        ("GET /search, page 1, htmx", "/search", "", true),
        ("GET /search/contagem", "/search/contagem", "", false),
    ];
    for (stage, path, page, htmx) in requests {
        row(
            stage,
            measured(|n| {
                let uri = format!("{path}?q={}{filter}{page}", url_encode(query(n)));
                runtime.block_on(get(app, &uri, htmx))
            }),
        );
    }
}

/// One request: how long it took, what it allocated and the size of its answer.
struct Sample {
    took: Duration,
    bytes: usize,
    allocations: usize,
    answer: usize,
}

/// Up to [`REQUESTS`] runs of `request`, which gives its answer's size, after one warm-up
/// run; a stage past its [`BUDGET`] stops at [`FEWEST`].
fn measured(mut request: impl FnMut(usize) -> usize) -> Vec<Sample> {
    request(0);
    let begun = Instant::now();
    let mut samples = Vec::with_capacity(REQUESTS);
    for n in 0..REQUESTS {
        if n >= FEWEST && begun.elapsed() > BUDGET {
            break;
        }
        let before = allocated();
        let started = Instant::now();
        let answer = request(n);
        let took = started.elapsed();
        let after = allocated();
        samples.push(Sample {
            took,
            bytes: after.0 - before.0,
            allocations: after.1 - before.1,
            answer,
        });
    }
    samples
}

/// Bytes and allocations asked of the allocator so far, on every thread.
#[cfg(feature = "alloc-count")]
fn allocated() -> (usize, usize) {
    let stats = GLOBAL.stats();
    (
        stats.bytes_allocated + stats.bytes_reallocated.max(0).unsigned_abs(),
        stats.allocations + stats.reallocations,
    )
}

#[cfg(not(feature = "alloc-count"))]
fn allocated() -> (usize, usize) {
    (0, 0)
}

async fn get(app: &Router, uri: &str, htmx: bool) -> usize {
    let mut request = Request::get(uri);
    if htmx {
        request = request.header("hx-request", "true");
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "{uri}");
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .len()
}

fn report(case: &str, stage: &str, matches: usize, mut samples: Vec<Sample>) {
    samples.sort_by_key(|sample| sample.took);
    // Nearest rank: the sample below which `percent` of the samples fall.
    let at = |percent: usize| {
        let rank = (samples.len() * percent).div_ceil(100).max(1);
        samples.get(rank - 1).unwrap().took.as_secs_f64() * 1000.0
    };
    let mean = |of: fn(&Sample) -> usize| {
        samples.iter().map(of).sum::<usize>() as f64 / samples.len() as f64
    };
    let counted = |value: f64| {
        if cfg!(feature = "alloc-count") {
            format!("{value:.0}")
        } else {
            "-".to_owned()
        }
    };
    println!(
        "| {case} | {stage} | {matches} | {} | {:.2} | {:.2} | {} | {} | {:.1} |",
        samples.len(),
        at(50),
        at(95),
        counted(mean(|sample| sample.bytes) / 1024.0),
        counted(mean(|sample| sample.allocations)),
        mean(|sample| sample.answer) / 1024.0,
    );
}

/// Prints the index's segments and, for each text column the facets count, how many
/// distinct terms its dictionaries hold: a count allocates by the size of a dictionary.
fn shape(directory: &Path) {
    // A second reader of the same directory; only writers lock it.
    let index = tantivy::Index::open_in_dir(directory).unwrap();
    let searcher = index.reader().unwrap().searcher();
    let segments = searcher.segment_readers();
    let mut docs: Vec<u32> = segments
        .iter()
        .map(tantivy::SegmentReader::num_docs)
        .collect();
    docs.sort_unstable_by(|a, b| b.cmp(a));
    println!(
        "{} documents in {} segments: {docs:?}",
        searcher.num_docs(),
        segments.len()
    );
    let mut terms: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    let schema = index.schema();
    for (_, entry) in schema.fields() {
        if !entry.is_fast() || !matches!(entry.field_type(), FieldType::Str(_)) {
            continue;
        }
        for segment in segments {
            let count = segment
                .fast_fields()
                .str(entry.name())
                .unwrap()
                .map_or(0, |column| column.num_terms());
            let (sum, largest) = terms.entry(entry.name()).or_default();
            *sum += count;
            *largest = (*largest).max(count);
        }
    }
    println!();
    println!("| Text column | Terms, all segments | Terms, largest segment |");
    println!("|---|---|---|");
    for (name, (sum, largest)) in terms {
        println!("| {name} | {sum} | {largest} |");
    }
}
