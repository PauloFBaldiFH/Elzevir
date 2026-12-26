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
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore,
    OptionName,
};
use elzevir_app::commands::WriteCommand;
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
    let (dir, _store, app) = opac_and_store();
    (dir, app)
}

fn opac_and_store() -> (tempfile::TempDir, Arc<ElzevirStore>, Router) {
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
    let app = router(
        AppState::new(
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
        )
        .with_circulation_settings(Arc::clone(&store) as _),
    );
    (dir, store, app)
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
    listed_in_order(page).into_iter().collect()
}

/// The same, as the page orders them.
fn listed_in_order(page: &str) -> Vec<i64> {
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
    // The staff's item status and acquisition range are not read either
    // (docs/specs/catalog/advanced-search.md, items 45 and 47).
    let staff = get(
        &app,
        &format!(
            "{}&f=item_status%3Alost&acquired_from=2030-01-01",
            address(query("title"))
        ),
    );
    assert_eq!(listed(&staff), plain);
    let shown = get(&app, &address(query("title")));
    assert_eq!(
        links(&staff, "chip chip-filter").len(),
        links(&shown, "chip chip-filter").len()
    );
    assert!(!staff.contains("acquired_from"));
    assert!(!get(&app, "/search?advanced=1").contains(r#"data-facet="item_status""#));
    // A staff order keeps the OPAC's default and is offered nowhere (items 49 and 50).
    let ordered = get(
        &app,
        &format!("{}&sort=call-number", address(query("title"))),
    );
    assert_eq!(listed(&ordered), plain);
    // (`call-number` is also a row field's name, so the order is checked by its label.)
    assert!(!ordered.contains("sort=call-number"));
    assert!(!ordered.contains("Call number (shelf order)"));
    assert!(!get(&app, "/search?advanced=1").contains(r#"value="acquired""#));
}

#[test]
fn the_panel_opens_under_the_opac_bar_with_public_fields_only() {
    let (_dir, app) = opac();
    // Every OPAC page's bar leads to the panel.
    let home = get(&app, "/");
    assert!(home.contains(r#"<a class="search-filter" href="/search?advanced=1" data-advanced aria-keyshortcuts="Alt+K""#));
    let page = get(&app, "/search?advanced=1");
    assert!(page.contains(
        r#"<section class="advanced-panel" id="advanced-panel" aria-labelledby="advanced-title">"#
    ));
    assert!(page.contains(r##"action="/search" method="get" role="search" data-count-url="/search/contagem" data-bar="#opac-bar" data-scopes="acervo""##));
    assert!(page.contains(r#"<option value="title">"#));
    for staff in ["barcode", "inventory", "record"] {
        assert!(
            !page.contains(&format!(r#"<option value="{staff}">"#)),
            "{staff}"
        );
    }
    // The groups count the whole public catalog: Spanish is offered.
    assert!(page.contains(r#"data-facet="language""#));
    assert!(page.contains(r#"value="language:spa""#));
    assert!(page.contains("/static/elzevir-advanced.js"));
    // After a search the panel is closed, holds the search, and the bar carries the rows
    // beyond its own text.
    let searched = get(&app, &address(query("title and author")));
    assert!(searched.contains(r#"id="advanced-panel" aria-labelledby="advanced-title" hidden>"#));
    assert!(searched.contains(r#"<input type="hidden" name="in" value="title">"#));
    assert!(searched.contains(r#"<input type="hidden" name="q2" value="campos">"#));
}

#[test]
fn the_live_count_answers_without_a_sign_in() {
    let (_dir, app) = opac();
    let answer: serde_json::Value = serde_json::from_str(&get(
        &app,
        "/search/contagem?q=&f=language%3Aspa&f=language%3Afre",
    ))
    .unwrap();
    let families = answer["families"].as_u64().unwrap();
    assert!(families > 0 && families <= 37, "{answer}");
    // A group's own filters leave its counts: French and Spanish both counted, and more.
    assert!(answer["facets"]["language"]["spa"].as_u64().unwrap() > 0);
    assert!(answer["facets"]["language"]["por"].as_u64().unwrap() > 0);
    assert_eq!(answer["families_text"], format!("{families} families"));
}

/// The headings of a browse page: each one's text, link (unescaped) and records.
fn headings(page: &str) -> Vec<(String, String, usize)> {
    let (_, list) = page.split_once("class=\"browse-list\"").unwrap();
    let (list, _) = list.split_once("</ol>").unwrap();
    list.split("<li><a href=\"")
        .skip(1)
        .map(|rest| {
            let (href, rest) = rest.split_once("\">").unwrap();
            let (text, rest) = rest.split_once("</a>").unwrap();
            let (_, count) = rest.split_once("muted\">").unwrap();
            let records = count.split(' ').next().unwrap().parse().unwrap();
            let href = href.replace("&amp;", "&").replace("&#38;", "&");
            (text.to_owned(), href, records)
        })
        .collect()
}

/// The records a results page says it found.
fn total(page: &str) -> usize {
    page.split("<p class=\"muted\">")
        .skip(1)
        .find_map(|rest| {
            let (number, words) = rest.split_once(' ')?;
            words
                .starts_with("result")
                .then(|| number.parse().ok())
                .flatten()
        })
        .unwrap()
}

/// The page's "Previous" link, unescaped.
fn previous(page: &str) -> Option<String> {
    let (before, _) = page.split_once("\" rel=\"prev\"")?;
    let (_, href) = before.rsplit_once("href=\"")?;
    Some(href.replace("&amp;", "&").replace("&#38;", "&"))
}

#[test]
fn browsing_lists_each_subject_with_what_its_exact_search_finds() {
    let (_dir, app) = opac();
    let page = get(&app, "/search?q=&in=subject&m=browse");
    let found = headings(&page);
    let texts: Vec<&str> = found.iter().map(|(text, _, _)| text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Astronomia",
            "Botânica",
            "Educação",
            "Ficção brasileira",
            "Geografia",
            "Música popular",
            "Navegação",
            "Poesia brasileira"
        ]
    );
    for (text, href, records) in &found {
        assert!(href.contains("in=subject&m=exact"), "{href}");
        assert_eq!(total(&get(&app, href)), *records, "{text}");
    }
    assert!(previous(&page).is_none() && next(&page).is_none());
}

#[test]
fn browsing_titles_pages_forward_and_back_from_the_typed_text() {
    let (_dir, app) = opac();
    let first = get(&app, "/search?q=&in=title&m=browse");
    let shown = headings(&first);
    assert_eq!(shown.len(), 20);
    assert!(previous(&first).is_none());
    let second = get(&app, &next(&first).unwrap());
    let after = headings(&second);
    assert!(
        after[0].0 > shown[19].0,
        "{} after {}",
        after[0].0,
        shown[19].0
    );
    assert_eq!(headings(&get(&app, &previous(&second).unwrap())), shown);
    // The typed text starts the page; a heading's records are what its search finds.
    let typed = get(&app, "/search?q=Ponte&in=title&m=browse");
    let (text, href, records) = headings(&typed).into_iter().next().unwrap();
    assert!(text.starts_with("Ponte"), "{text}");
    assert_eq!(total(&get(&app, &href)), records);
    assert!(previous(&typed).is_some());
}

/// The "Did you mean" link of a page, unescaped, and its words.
fn did_you_mean(page: &str) -> Option<(String, String)> {
    let (_, rest) = page.split_once("<p class=\"did-you-mean\">")?;
    let (_, rest) = rest.split_once("href=\"")?;
    let (href, rest) = rest.split_once("\">")?;
    let (text, _) = rest.split_once("</a>")?;
    Some((
        href.replace("&amp;", "&").replace("&#38;", "&"),
        text.to_owned(),
    ))
}

#[test]
fn a_search_that_finds_nothing_offers_the_nearest_words_the_catalog_holds() {
    let (_dir, app) = opac();
    // A typing error in the search box.
    let typo = get(&app, "/search?q=lanterma%20azul");
    assert_eq!(total_or_zero(&typo), 0);
    let (href, text) = did_you_mean(&typo).unwrap();
    assert_eq!(text, "lanterna azul");
    assert!(total(&get(&app, &href)) > 0, "{href}");
    // In a row's field, with its field kept: the author is corrected, the title is not.
    let rows = get(
        &app,
        "/search?q=Farol&in=title&q2=Duartte&in2=author&op2=and",
    );
    let (href, text) = did_you_mean(&rows).unwrap();
    assert_eq!(text, "Farol · duarte");
    assert!(href.contains("in2=author"), "{href}");
    assert!(total(&get(&app, &href)) > 0, "{href}");
    // Nothing near, or a search that finds something, offers nothing.
    assert!(did_you_mean(&get(&app, "/search?q=xyzzyx")).is_none());
    assert!(did_you_mean(&get(&app, "/search?q=lanterna")).is_none());
}

/// The records a results page says it found, 0 when it found none.
fn total_or_zero(page: &str) -> usize {
    if page.contains("result-title") {
        total(page)
    } else {
        0
    }
}

/// The Instances the API finds for `parameters`, every page read.
fn api_found(app: &Router, parameters: &str) -> BTreeSet<i64> {
    let search = address(parameters).replacen("/search?", "/api/v1/search?", 1);
    let mut found = BTreeSet::new();
    for page in 1.. {
        let body: serde_json::Value =
            serde_json::from_str(&get(app, &format!("{search}&page={page}"))).unwrap();
        found.extend(
            body.get("results")
                .and_then(serde_json::Value::as_array)
                .unwrap()
                .iter()
                .map(|result| result.get("instance").unwrap().as_i64().unwrap()),
        );
        if body.get("has_next") != Some(&serde_json::Value::Bool(true)) {
            break;
        }
    }
    found
}

#[test]
fn the_api_reads_the_advanced_parameters_as_the_opac_does() {
    let (_dir, app) = opac();
    // Rows, modes, operators, filters, years: the same Instances as Koha.
    for name in [
        "title or title",
        "three rows",
        "author and language",
        "keyword and years",
        "title years language",
        "years alone",
        "two languages",
        "two words",
    ] {
        assert_eq!(api_found(&app, query(name)), recorded(name), "{name}");
    }
    // The order is the OPAC's: title order lists the same first page in the same order.
    let ordered = format!("{}&sort=title", query("two languages"));
    let api: serde_json::Value = serde_json::from_str(&get(
        &app,
        &address(&ordered).replacen("/search?", "/api/v1/search?", 1),
    ))
    .unwrap();
    let titles: Vec<&str> = api
        .get("results")
        .and_then(serde_json::Value::as_array)
        .unwrap()
        .iter()
        .map(|result| result.get("title").unwrap().as_str().unwrap())
        .collect();
    let page = get(&app, &address(&ordered));
    let shown: Vec<&str> = page
        .split("class=\"result-title\" href=\"/record/")
        .skip(1)
        .map(|rest| {
            rest.split_once("\">")
                .unwrap()
                .1
                .split("</a>")
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(titles.len(), 20);
    assert_eq!(titles, shown);
    // Staff-only filters, fields and orders are ignored, as on the OPAC.
    let plain = api_found(&app, query("title"));
    assert_eq!(plain, recorded("title"));
    for staff in [
        "&f=item_status%3Alost",
        "&acquired_from=2030-01-01",
        "&sort=call-number",
    ] {
        let parameters = format!("{}{staff}", query("title"));
        assert_eq!(api_found(&app, &parameters), plain, "{staff}");
    }
    assert!(!api_found(&app, "q=5&in=record").contains(&5));
}

/// docs/specs/catalog/advanced-search.md, item 10a.
#[test]
fn the_search_starts_in_the_order_the_library_chose_and_no_address_changes() {
    let (_dir, store, app) = opac_and_store();
    let asked = query("two languages");
    let sorted = |by: &str| listed_in_order(&get(&app, &address(&format!("{asked}{by}"))));
    let (before, by_title) = (sorted(""), sorted("&sort=title-desc"));
    // Filters alone list by title until the library chooses.
    assert_eq!(before, sorted("&sort=title"));
    assert_ne!(before, by_title);

    let command = WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
        choice: Choice(ChoiceKey::OpacSearchOrder),
        value: ChoiceValue::Option(OptionName("title-desc")),
        row_version: store.rows().unwrap().version(ChoiceKey::OpacSearchOrder),
        reason: None,
    });
    store.submit(command).unwrap().wait().unwrap();
    let page = get(&app, &address(asked));
    assert_eq!(listed_in_order(&page), by_title);
    assert!(!page.contains("sort=title-desc"), "{page}");
    // What the visitor asks for wins, and with words too the order is the library's.
    assert_eq!(sorted("&sort=title"), before);
    let words = query("two words");
    let ordered = |by: &str| listed_in_order(&get(&app, &address(&format!("{words}{by}"))));
    assert_eq!(ordered(""), ordered("&sort=title-desc"));
    // A search that asks nothing still lists nothing.
    assert!(listed_in_order(&get(&app, "/search")).is_empty());
}
