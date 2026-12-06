// SPDX-License-Identifier: GPL-3.0-or-later
//! The OPAC's search reads the advanced search (docs/specs/catalog/advanced-search.md,
//! items 35 to 37), over the fictional catalog of step a4 and what Koha found there.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, index_pending};
use elzevir_search::TantivyIndex;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::{I18n, url_encode};
use http_body_util::BodyExt;
use tower::ServiceExt;

/// The fictional catalog, written by `tools/advanced-search-recorder/fictional.py`.
const FICTIONAL: &[u8] = include_bytes!("data/advanced-search-fictional.mrc");
/// The queries: name, Koha's parameters, Elzevir's parameters.
const QUERIES: &str = include_str!("../../../tools/advanced-search-recorder/queries.tsv");
/// What Koha found: name, positions in the file from 1, which are the Instance numbers.
const RECORDED: &str = include_str!("data/koha-advanced-search.tsv");

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// The OPAC over the fictional catalog, imported and indexed.
fn opac() -> (tempfile::TempDir, Router) {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(
        ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let report = import_marc21(FICTIONAL, &*store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 160);
    let index = Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap());
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&*store, &*store, &*index, &options).unwrap();
    let app = router(AppState::new(
        Arc::clone(&store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(&store) as _,
            index: Arc::clone(&index) as _,
        },
        StaffPorts {
            listing: Arc::clone(&store) as _,
            records: Arc::clone(&store) as _,
            editor: Arc::clone(&store) as _,
            suggestions: Arc::clone(&store) as _,
            items: Arc::clone(&store) as _,
            statements: Arc::clone(&store) as _,
            history: Arc::clone(&store) as _,
            authorities: Arc::clone(&store) as _,
            work_lists: Arc::clone(&store) as _,
        },
        I18n::english().unwrap(),
        WebConfig::default(),
    ));
    (dir, app)
}

/// One request, on a runtime of its own (the store's writer is waited for synchronously).
fn get(app: &Router, uri: &str) -> String {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        String::from_utf8(bytes.to_vec()).unwrap()
    })
}

/// The OPAC address of a query's parameters, each value encoded.
fn address(parameters: &str) -> String {
    let encoded: Vec<String> = parameters
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| format!("{name}={}", url_encode(value)))
        .collect();
    format!("/search?{}", encoded.join("&"))
}

/// Elzevir's parameters of the query called `name`.
fn query(name: &str) -> &'static str {
    QUERIES
        .lines()
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| {
            let mut columns = line.split('\t');
            (columns.next() == Some(name)).then(|| columns.nth(1).unwrap())
        })
        .unwrap()
}

/// What Koha found for the query called `name`.
fn recorded(name: &str) -> BTreeSet<i64> {
    RECORDED
        .lines()
        .find_map(|line| line.strip_prefix(name)?.strip_prefix('\t'))
        .unwrap()
        .split(',')
        .filter(|position| !position.is_empty())
        .map(|position| position.parse().unwrap())
        .collect()
}

/// The Instances a results page lists.
fn listed(page: &str) -> BTreeSet<i64> {
    page.split("class=\"result-title\" href=\"/record/")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect()
}

/// Every link of the page with `class`, with `&` unescaped as a browser reads it.
fn links(page: &str, class: &str) -> Vec<String> {
    let marker = format!("class=\"{class}\" href=\"");
    page.split(marker.as_str())
        .skip(1)
        .map(|rest| {
            rest.split('"')
                .next()
                .unwrap()
                .replace("&amp;", "&")
                .replace("&#38;", "&")
        })
        .collect()
}

/// The page's "Next" link, unescaped.
fn next(page: &str) -> Option<String> {
    let (before, _) = page.split_once("\" rel=\"next\"")?;
    let (_, href) = before.rsplit_once("href=\"")?;
    Some(href.replace("&amp;", "&").replace("&#38;", "&"))
}

#[test]
fn rows_filters_and_ranges_find_what_koha_finds() {
    let (_dir, app) = opac();
    for name in [
        "title or title",
        "three rows",
        "author and language",
        "keyword and years",
        "title years language",
        "years alone",
    ] {
        let page = get(&app, &address(query(name)));
        assert_eq!(listed(&page), recorded(name), "{name}");
    }
    // Words alone are the plain search, as before.
    assert_eq!(
        listed(&get(&app, &address(query("two words")))),
        recorded("two words")
    );
    // Nothing asked lists nothing.
    assert!(listed(&get(&app, "/search")).is_empty());
}

#[test]
fn the_next_page_keeps_the_whole_search() {
    let (_dir, app) = opac();
    let first = get(&app, &address(query("two languages")));
    assert_eq!(listed(&first).len(), 20);
    let link = next(&first).unwrap();
    assert!(link.contains("f=language%3Aspa"), "{link}");
    let second = get(&app, &link);
    let both: BTreeSet<i64> = listed(&first).union(&listed(&second)).copied().collect();
    assert_eq!(both, recorded("two languages"));
    assert!(next(&second).is_none());
}

#[test]
fn each_chip_drops_itself_and_keeps_the_rest() {
    let (_dir, app) = opac();
    let page = get(&app, &address(query("title years language")));
    let chips = links(&page, "chip chip-filter");
    // The title row, the language and the range.
    assert_eq!(chips.len(), 3, "{chips:?}");
    assert!(
        page.contains("Title: rio"),
        "the row's chip names its field"
    );
    let language = chips
        .iter()
        .find(|chip| !chip.contains("language"))
        .unwrap();
    assert!(language.contains("in=title") && language.contains("year_from=2000"));
    let range = chips.iter().find(|chip| !chip.contains("year_")).unwrap();
    assert!(range.contains("f=language%3Apor"));
    // "Clear" keeps the words only.
    let clear = links(&page, "facet-clear");
    assert_eq!(clear, ["/search?q=rio"]);
    // Dropping the range finds more, as Koha's title and language would.
    assert!(listed(&get(&app, range)).len() > recorded("title years language").len());
}

#[test]
fn staff_fields_and_repository_filters_do_not_reach_the_public_catalog() {
    let (_dir, app) = opac();
    // `record` is staff only: it reads as words, so no chip names it and no Instance is
    // found by its number.
    let page = get(&app, "/search?q=5&in=record");
    assert!(links(&page, "chip chip-filter").is_empty());
    assert!(!listed(&page).contains(&5));
    // A deposit filter belongs to the Repository scope and leaves the catalog as it is.
    let plain = listed(&get(&app, &address(query("title"))));
    let typed = listed(&get(
        &app,
        &format!("{}&f=deposit%3Adraft", address(query("title"))),
    ));
    assert_eq!(plain, recorded("title"));
    assert_eq!(typed, plain);
}
