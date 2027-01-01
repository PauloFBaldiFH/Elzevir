// SPDX-License-Identifier: GPL-3.0-or-later
//! The public sees what the database allows, before and after the index catches up
//! (docs/specs/catalog/opac-visibility.md, items 7 to 13; evolution roadmap items W1-1 and
//! W3-16). This is the Pass 1 probe `p1_j2` with its findings turned into assertions.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::field_search::{FieldQuery, FieldSearch};
use elzevir_app::item_status::{ItemStatusChange, StatusKind};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::opac_rules::{ItemRule, OpacRulesCommand, OpacRulesStore, RuleStatus};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_domain::catalog::InstanceId;
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

use common::imported;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

const WORDS: &str = "anuario estatistico";

fn options() -> IndexOptions {
    IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    }
}

/// An index that follows the database, as the server opens it.
fn following(store: &Arc<ElzevirStore>) -> Arc<TantivyIndex> {
    let mut index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    index.follow_visibility(Arc::clone(store) as _);
    Arc::new(index)
}

fn app(store: &Arc<ElzevirStore>, index: &Arc<TantivyIndex>) -> Router {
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

/// One request, on a runtime of its own: the store's writer is waited for synchronously,
/// which cannot happen inside a runtime, so the tests stay synchronous.
fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    })
}

fn set_hidden(store: &ElzevirStore, instance: InstanceId, hidden: bool) {
    let version = store.instance(instance).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version: version,
                changes: vec![InstanceChange::OpacHidden(hidden)],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

/// The yearbook the probe hides: the only Instance of its family that the words find.
fn yearbook(index: &TantivyIndex) -> InstanceId {
    let found = index
        .search(&SearchQuery::words(WORDS), SearchScope::Staff, 0, 10)
        .unwrap();
    assert_eq!(found.total, 1, "the probe needs one Instance for the words");
    found.hits.first().unwrap().instance
}

/// What every public surface says about `instance`, which the words find alone.
#[derive(Debug, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each field is one independent observation of a public surface"
)]
struct Public {
    page_links_it: bool,
    page_says_no_results: bool,
    api_total: String,
    api_names_it: bool,
    live_count: String,
    index_total: usize,
    facet_families: usize,
    every_record_total: usize,
    by_field_names_it: bool,
    record_page: StatusCode,
    record_api: StatusCode,
    guided_search_names_it: bool,
}

fn public(
    app: &Router,
    index: &TantivyIndex,
    store: &ElzevirStore,
    instance: InstanceId,
) -> Public {
    let (status, page) = get(app, "/search?q=anuario+estatistico");
    assert_eq!(status, StatusCode::OK);
    let (status, json) = get(app, "/api/v1/search?q=anuario+estatistico");
    assert_eq!(status, StatusCode::OK);
    let (status, live) = get(app, "/search/contagem?q=anuario+estatistico");
    assert_eq!(status, StatusCode::OK);
    let words = SearchQuery::words(WORDS);
    let by_field = index
        .search_fields(&FieldQuery::Everything, SearchScope::Public, 0, 500)
        .unwrap();
    Public {
        page_links_it: page.contains(&format!("href=\"/record/{}\"", instance.0)),
        page_says_no_results: page.contains("Nothing found for"),
        api_total: number_after(&json, "\"total\":"),
        api_names_it: json.contains(&format!("\"instance\":{}", instance.0)),
        live_count: number_after(&live, "\"families\":"),
        index_total: index
            .search(&words, SearchScope::Public, 0, 10)
            .unwrap()
            .total,
        facet_families: index.facets(&words, SearchScope::Public).unwrap().families,
        every_record_total: by_field.total,
        by_field_names_it: by_field.hits.iter().any(|hit| hit.instance == instance),
        record_page: get(app, &format!("/record/{}", instance.0)).0,
        record_api: get(app, &format!("/api/v1/instances/{}", instance.0)).0,
        guided_search_names_it: elzevir_app::discovery::clues::candidates(index, store, WORDS)
            .unwrap()
            .iter()
            .any(|hit| hit.instance == instance),
    }
}

/// The number that follows `key` in a JSON body.
fn number_after(json: &str, key: &str) -> String {
    json.split(key)
        .nth(1)
        .and_then(|rest| rest.split([',', '}']).next())
        .unwrap()
        .to_owned()
}

fn shown(every_record_total: usize) -> Public {
    Public {
        page_links_it: true,
        page_says_no_results: false,
        api_total: "1".to_owned(),
        api_names_it: true,
        live_count: "1".to_owned(),
        index_total: 1,
        facet_families: 1,
        every_record_total,
        by_field_names_it: true,
        record_page: StatusCode::OK,
        record_api: StatusCode::OK,
        guided_search_names_it: true,
    }
}

fn gone(every_record_total: usize) -> Public {
    Public {
        page_links_it: false,
        page_says_no_results: true,
        api_total: "0".to_owned(),
        api_names_it: false,
        live_count: "0".to_owned(),
        index_total: 0,
        facet_families: 0,
        every_record_total: every_record_total - 1,
        by_field_names_it: false,
        record_page: StatusCode::NOT_FOUND,
        record_api: StatusCode::NOT_FOUND,
        guided_search_names_it: false,
    }
}

#[test]
fn a_hidden_instance_leaves_every_public_surface_before_the_index_knows() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = yearbook(&index);
    let all = index
        .search_fields(&FieldQuery::Everything, SearchScope::Public, 0, 0)
        .unwrap()
        .total;
    assert_eq!(public(&app, &index, &store, instance), shown(all));

    set_hidden(&store, instance, true);
    // The index still marks the document public: the database decides.
    assert_eq!(public(&app, &index, &store, instance), gone(all), "pending");
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    assert_eq!(public(&app, &index, &store, instance), gone(all), "indexed");

    // The staff still find it, before and after.
    let staff = index
        .search(&SearchQuery::words(WORDS), SearchScope::Staff, 0, 10)
        .unwrap();
    assert_eq!(staff.total, 1);

    // Shown again: the index's flag keeps it out until the indexer runs, which never
    // shows what the staff hid; then it is back everywhere.
    set_hidden(&store, instance, false);
    assert_eq!(public(&app, &index, &store, instance).index_total, 0);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    assert_eq!(public(&app, &index, &store, instance), shown(all));
}

#[test]
fn hidden_and_shown_again_before_the_index_runs_stays_public() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = yearbook(&index);
    let all = index
        .search_fields(&FieldQuery::Everything, SearchScope::Public, 0, 0)
        .unwrap()
        .total;
    set_hidden(&store, instance, true);
    set_hidden(&store, instance, false);
    assert_eq!(public(&app, &index, &store, instance), shown(all));
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    assert_eq!(public(&app, &index, &store, instance), shown(all));
}

#[test]
fn a_page_of_every_record_stays_full_and_its_total_true() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let every = SearchQuery::words("");
    let before = index.search(&every, SearchScope::Public, 0, 22).unwrap();
    // The fifth of the first page, hidden while the index is pending.
    let instance = before.hits.get(4).unwrap().instance;
    set_hidden(&store, instance, true);
    let after = index.search(&every, SearchScope::Public, 0, 20).unwrap();
    assert_eq!(after.total, before.total - 1);
    let expected: Vec<InstanceId> = before
        .hits
        .iter()
        .take(21)
        .map(|hit| hit.instance)
        .filter(|id| *id != instance)
        .collect();
    let found: Vec<InstanceId> = after.hits.iter().map(|hit| hit.instance).collect();
    assert_eq!(found, expected);
    // The next page starts where this one ends: no row lost between them.
    let next = index.search(&every, SearchScope::Public, 20, 1).unwrap();
    assert_eq!(
        next.hits.first().unwrap().instance,
        before.hits.get(21).unwrap().instance
    );
    // Browsing the whole catalogue's facets counts it out too.
    let facets = index.facets(&every, SearchScope::Public).unwrap();
    let staff = index.facets(&every, SearchScope::Staff).unwrap();
    assert!(facets.families < staff.families);
}

#[test]
fn a_rebuilt_index_follows_the_database_from_the_first_batch() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let old = following(&store);
    index_pending(&*store, &*store, &*old, &options()).unwrap();
    let instance = yearbook(&old);
    set_hidden(&store, instance, true);
    // The index is deleted and built again from the outbox.
    drop(old);
    let index = following(&store);
    let app = app(&store, &index);
    assert_eq!(public(&app, &index, &store, instance).index_total, 0);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let all = index
        .search_fields(&FieldQuery::Everything, SearchScope::Staff, 0, 0)
        .unwrap()
        .total;
    assert_eq!(public(&app, &index, &store, instance), gone(all));
}

/// A status number no copy of the export has.
const HIDDEN_NUMBER: i64 = 77;

fn save_rules(store: &ElzevirStore, rules: Vec<ItemRule>) {
    let row_version = store.opac_rules().unwrap().row_version;
    store
        .submit(WriteCommand::OpacRules(OpacRulesCommand::Save {
            rules,
            hide_emptied_records: None,
            exempt_categories: Vec::new(),
            row_version,
        }))
        .unwrap()
        .wait()
        .unwrap();
}

/// Marks the first `count` Items of `instance` as damaged, or as sound again.
fn damage(store: &ElzevirStore, instance: InstanceId, count: usize, on: bool) {
    let (from, to) = if on {
        (0, HIDDEN_NUMBER)
    } else {
        (HIDDEN_NUMBER, 0)
    };
    for item in store.items(instance).unwrap().iter().take(count) {
        store
            .submit(WriteCommand::Circulation(
                CirculationCommand::SetItemStatus(ItemStatusChange {
                    desk: None,
                    item: item.id,
                    kind: StatusKind::Damaged,
                    from,
                    to,
                    at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
                        .parse()
                        .unwrap(),
                    price: None,
                }),
            ))
            .unwrap()
            .wait()
            .unwrap();
    }
}

fn damaged() -> ItemRule {
    ItemRule::Status {
        status: RuleStatus::Damaged,
        number: Some(HIDDEN_NUMBER),
    }
}

#[test]
fn a_record_a_rule_empties_leaves_every_public_surface_before_the_index_knows() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let instance = yearbook(&index);
    let copies = store.items(instance).unwrap().len();
    assert!(copies > 0, "the probe needs a record with copies");
    let all = index
        .search_fields(&FieldQuery::Everything, SearchScope::Public, 0, 0)
        .unwrap()
        .total;
    let catch_up = || index_pending(&*store, &*store, &*index, &options()).unwrap();

    // The rule comes first and the copies match it later, as a loan marks one.
    save_rules(&store, vec![damaged()]);
    assert_eq!(public(&app, &index, &store, instance), shown(all));
    damage(&store, instance, copies, true);
    assert_eq!(public(&app, &index, &store, instance), gone(all), "pending");
    catch_up();
    assert_eq!(public(&app, &index, &store, instance), gone(all), "indexed");
    // The staff still find it.
    let staff = index
        .search(&SearchQuery::words(WORDS), SearchScope::Staff, 0, 10)
        .unwrap();
    assert_eq!(staff.total, 1);
    damage(&store, instance, copies, false);
    catch_up();
    assert_eq!(public(&app, &index, &store, instance), shown(all));

    // The copies are there first and the rule comes later.
    save_rules(&store, Vec::new());
    damage(&store, instance, copies, true);
    catch_up();
    assert_eq!(public(&app, &index, &store, instance), shown(all));
    save_rules(&store, vec![damaged()]);
    assert_eq!(public(&app, &index, &store, instance), gone(all), "rule");
    catch_up();
    assert_eq!(public(&app, &index, &store, instance), gone(all), "rule");
    save_rules(&store, Vec::new());
    catch_up();
    assert_eq!(public(&app, &index, &store, instance), shown(all));
}

#[test]
fn a_copy_a_rule_hides_is_found_and_counted_by_the_staff_alone() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let every = SearchQuery::words("");
    let instance = index
        .search(&every, SearchScope::Staff, 0, 300)
        .unwrap()
        .hits
        .iter()
        .map(|hit| hit.instance)
        .find(|id| {
            let items = store.items(*id).unwrap();
            items.len() > 1 && items.iter().all(|item| item.barcode.is_some())
        })
        .unwrap();
    let barcodes: Vec<String> = store
        .items(instance)
        .unwrap()
        .into_iter()
        .filter_map(|item| item.barcode)
        .collect();
    let (hidden, kept) = (barcodes.first().unwrap(), barcodes.last().unwrap());
    let found = |barcode: &str, scope| -> Vec<InstanceId> {
        let query = SearchQuery::words(barcode);
        let results = index.search(&query, scope, 0, 10).unwrap();
        assert_eq!(results.total, results.hits.len(), "{barcode}");
        results.hits.iter().map(|hit| hit.instance).collect()
    };
    let counted = |scope| {
        let whole = index.search(&every, scope, 0, 0).unwrap().total;
        let facets = index.facets(&every, scope).unwrap();
        (whole, facets)
    };
    let staff_before = counted(SearchScope::Staff);
    let (public_total, _) = counted(SearchScope::Public);

    save_rules(&store, vec![damaged()]);
    damage(&store, instance, 1, true);
    // Waiting for the index: nothing public names the copy.
    assert_eq!(found(hidden, SearchScope::Public), []);
    assert_eq!(found(hidden, SearchScope::Staff), [instance]);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    assert_eq!(found(hidden, SearchScope::Public), []);
    assert_eq!(found(kept, SearchScope::Public), [instance]);
    for barcode in [hidden, kept] {
        assert_eq!(found(barcode, SearchScope::Staff), [instance], "{barcode}");
    }
    // Two documents, and each reader sees the record once.
    assert_eq!(counted(SearchScope::Public).0, public_total);
    let staff = counted(SearchScope::Staff);
    assert_eq!(staff.0, staff_before.0);
    assert_eq!(staff.1.families, staff_before.1.families);

    // A loan or any change that hides nothing keeps the record in the results.
    set_hidden(&store, instance, false);
    assert_eq!(found(kept, SearchScope::Public), [instance], "pending");

    // Shown again: one document once more.
    damage(&store, instance, 1, false);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    for scope in [SearchScope::Public, SearchScope::Staff] {
        assert_eq!(found(hidden, scope), [instance]);
        assert_eq!(counted(scope).0, staff_before.0);
    }
}

/// docs/specs/opac/search-feed.md, items 1, 2, 3 and 5.
#[test]
fn a_search_is_followed_as_a_feed_that_leaves_out_what_the_public_does_not_see() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let hidden = yearbook(&index);
    let asked = "/search/rss?q=anuario%20estatistico";
    let feed = |uri: &str| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        runtime.block_on(async {
            let request = Request::get(uri).header("host", "biblioteca.example");
            let answer = (app.clone())
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(answer.status(), StatusCode::OK);
            let kind = answer.headers()["content-type"].to_str().unwrap();
            assert!(kind.starts_with("application/rss+xml"), "{kind}");
            let bytes = answer.into_body().collect().await.unwrap().to_bytes();
            String::from_utf8(bytes.to_vec()).unwrap()
        })
    };
    let (_, page) = get(&app, "/search?q=anuario+estatistico");
    assert!(page.contains(&format!("href=\"{asked}\"")), "{page}");
    let record = format!("https://biblioteca.example/record/{}</guid>", hidden.0);
    let found = feed(asked);
    assert!(found.contains(&record), "{found}");
    assert!(found.contains(": anuario estatistico</title>"), "{found}");

    let whole = feed("/search/rss");
    assert_eq!(whole.matches("<item>").count(), 50);
    assert!(whole.contains(": new titles</title>"), "{whole}");

    set_hidden(&store, hidden, true);
    assert_eq!(feed(asked).matches("<item>").count(), 0);
    let (_, page) = get(&app, "/search?q=anuario+estatistico");
    assert!(page.contains(&format!("href=\"{asked}\"")), "{page}");
}
