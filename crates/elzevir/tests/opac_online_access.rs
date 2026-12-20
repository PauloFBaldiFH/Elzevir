// SPDX-License-Identifier: GPL-3.0-or-later
//! Online access in the OPAC (docs/specs/opac/search-and-record.md, items 22 to 25;
//! evolution roadmap item W1-12). This is the Pass 2 probe `p2_opac_electronic_locator`
//! with its findings turned into assertions: the public record links the electronic
//! location, the results say it opens online, and the "Available now" filter finds a
//! title that exists only online.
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
use elzevir_app::commands::WriteCommand;
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::memory::{MemoryProbe, MemoryReport};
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

/// The probe's three records, by words that find them and a piece of their `856 $u`. The
/// first `856` is the resource (second indicator blank); the other two are related
/// resources (second indicator `2`), a summary and the text of a law, each with its `$y`.
const PROBED: [(&str, &str); 3] = [
    ("fundamentos esteticos educacao", "pergamumweb/download"),
    ("teoria pratica cambial", "bdjur.stj.jus.br"),
    ("orientacoes acoes educacao relacoes", "lexml.gov.br"),
];

fn first_hit(index: &TantivyIndex, words: &str) -> InstanceId {
    index
        .search(&SearchQuery::words(words), SearchScope::Staff, 0, 1)
        .unwrap()
        .hits[0]
        .instance
}

fn submit(store: &ElzevirStore, command: CatalogCommand) {
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
}

#[test]
fn the_public_record_links_its_electronic_location_and_the_results_open_it() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    for (position, (words, needle)) in PROBED.into_iter().enumerate() {
        let resource = position == 0;
        let instance = first_hit(&index, words);
        let (status, page) = get(&app, &format!("/record/{}", instance.0));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(page.contains("Online access"), resource, "{words}");
        assert_eq!(page.contains("Related resources"), !resource, "{words}");
        let link = page
            .split(r#"<a class="online-link" href=""#)
            .skip(1)
            .find(|rest| rest.split('"').next().unwrap_or_default().contains(needle));
        assert!(link.is_some(), "{words}: no link to {needle}");
        assert!(link.unwrap().contains(r#"rel="noopener noreferrer""#));
        let (_, results) = get(&app, &format!("/search?q={}", words.replace(' ', "+")));
        let line = results
            .split(r#"<li class="result opac-hit">"#)
            .find(|line| line.contains(&format!(r#"href="/record/{}""#, instance.0)))
            .unwrap();
        // Only the resource itself opens online; a related resource is not access to it.
        assert_eq!(line.contains("opac-hit-online"), resource, "{words}");
        assert_eq!(line.contains(needle), resource, "{words}");
    }
    // A related resource keeps its link text as a note.
    let (_, page) = get(&app, &format!("/record/{}", first_hit(&index, PROBED[1].0).0));
    assert!(page.contains("</a> · Sumário"), "{page}");
}

#[test]
fn a_title_that_exists_only_online_is_available_now() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let (words, needle) = PROBED[0];
    let instance = first_hit(&index, words);
    // Its copies go, so only the electronic location is left.
    let items: Vec<_> = store.items(instance).unwrap().iter().map(|item| item.id).collect();
    if !items.is_empty() {
        submit(
            &store,
            CatalogCommand::DeleteItems(ItemDeletion::new(items).unwrap()),
        );
    }
    assert!(store.items(instance).unwrap().is_empty());
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);

    let filtered = format!(
        "/search?q={}&f=availability%3Aavailable",
        words.replace(' ', "+")
    );
    let (status, results) = get(&app, &filtered);
    assert_eq!(status, StatusCode::OK);
    let line = results
        .split(r#"<li class="result opac-hit">"#)
        .find(|line| line.contains(&format!(r#"href="/record/{}""#, instance.0)));
    let line = line.unwrap_or_else(|| panic!("the filter left it out: {results}"));
    assert!(line.contains(r#"<span class="availability available">Available online</span>"#));
    assert!(line.contains(needle));
    let (_, page) = get(&app, &format!("/record/{}", instance.0));
    assert!(page.contains("Available online: see"));
    assert!(!page.contains("This record has no copies."));

    // Hidden from the public, it shows neither its page nor its link, and the filter does
    // not find it (item 25).
    let version = store.instance(instance).unwrap().unwrap().version;
    submit(
        &store,
        CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance,
            row_version: version,
            changes: vec![InstanceChange::OpacHidden(true)],
        })),
    );
    let (status, page) = get(&app, &format!("/record/{}", instance.0));
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!page.contains(needle));
    let (_, results) = get(&app, &filtered);
    assert!(!results.contains(&format!(r#"href="/record/{}""#, instance.0)));
    assert!(!results.contains(needle));
}
