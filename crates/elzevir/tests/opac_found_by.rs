// SPDX-License-Identifier: GPL-3.0-or-later
//! What a public record tells search engines and reference managers, over the 200 records
//! of the staff export (docs/specs/opac/found-by-search-engines.md, items 1 to 9).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use elzevir_app::catalog::{CatalogCommand, CatalogReader, InstanceChange, InstanceUpdate};
use elzevir_app::commands::WriteCommand;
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
    router(
        AppState::new(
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
        )
        .with_public_records(Arc::clone(store) as _),
    )
}

/// One request, on a runtime of its own: the store's writer is waited for synchronously,
/// which cannot happen inside a runtime, so the tests stay synchronous.
fn get(app: &Router, host: &str, uri: &str) -> (StatusCode, String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = app
            .clone()
            .oneshot(
                Request::get(uri)
                    .header("host", host)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    })
}

fn update(store: &ElzevirStore, instance: InstanceId, change: InstanceChange) {
    let version = store.instance(instance).unwrap().unwrap().version;
    store
        .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
            Box::new(InstanceUpdate {
                instance,
                row_version: version,
                changes: vec![change],
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

const HOST: &str = "biblioteca.example";

/// The value of the attribute that follows `before` in `page`.
fn attribute<'a>(page: &'a str, before: &str) -> Option<&'a str> {
    let (_, rest) = page.split_once(before)?;
    rest.split('"').next()
}

/// The JSON-LD of `page`, which must be one valid document.
fn json_ld(page: &str) -> serde_json::Value {
    let mut written = page.split("<script type=\"application/ld+json\">").skip(1);
    let first = written.next().unwrap().split("</script>").next().unwrap();
    assert!(written.next().is_none(), "one description only");
    serde_json::from_str(first).unwrap()
}

#[test]
fn a_public_record_says_what_it_is_to_the_programs_that_read_it() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    index_pending(&*store, &*store, &*index, &options()).unwrap();
    let app = app(&store, &index);
    let hit = index
        .search(
            &SearchQuery::words("teoria pratica cambial"),
            SearchScope::Staff,
            0,
            1,
        )
        .unwrap()
        .hits
        .remove(0);
    let id = hit.instance;
    let title = store.instance(id).unwrap().unwrap().title;

    // The parameter does not change the record's own address.
    let (status, page) = get(&app, HOST, &format!("/record/{}?idioma=en", id.0));
    assert_eq!(status, StatusCode::OK);
    let address = format!("https://{HOST}/record/{}", id.0);
    let told = json_ld(&page);
    assert_eq!(told["@context"], "https://schema.org");
    assert_eq!(told["@id"], address.as_str());
    assert_eq!(told["name"], title.as_str());
    assert_eq!(
        attribute(&page, "<link rel=\"canonical\" href=\""),
        Some(address.as_str())
    );
    assert!(attribute(&page, "<meta property=\"og:title\" content=\"").is_some());
    let said = attribute(&page, "<meta name=\"description\" content=\"").unwrap();
    assert!(!said.is_empty());
    let coins = attribute(&page, "<span class=\"Z3988\" title=\"").unwrap();
    assert!(
        coins.starts_with(
            "ctx_ver=Z39.88-2004&#38;rft_val_fmt=info%3Aofi%2Ffmt%3Akev%3Amtx%3Abook&#38;"
        ),
        "{coins}"
    );

    // A host that is no host gives no address.
    let (_, page) = get(&app, "a/b", &format!("/record/{}", id.0));
    assert!(json_ld(&page).get("url").is_none());
    assert!(!page.contains("rel=\"canonical\""));

    // Each row of the results may be saved by a reference manager.
    let (_, results) = get(&app, HOST, "/search?q=teoria+pratica+cambial");
    assert_eq!(
        results.matches("<span class=\"Z3988\"").count(),
        results.matches("class=\"result-title\"").count()
    );
    assert!(results.contains("<span class=\"Z3988\""));
}

#[test]
fn a_title_never_becomes_markup_and_a_hidden_record_says_nothing() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    let app = app(&store, &index);
    let id = InstanceId(1);
    let title = "Um </script><script>alert(1)</script> <!-- \"título\"";
    update(&store, id, InstanceChange::Title(title.to_owned()));
    let (status, page) = get(&app, HOST, &format!("/record/{}", id.0));
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_ld(&page)["name"], title);
    assert!(!page.contains("<script>alert(1)"), "{page}");

    update(&store, id, InstanceChange::OpacHidden(true));
    let (status, page) = get(&app, HOST, &format!("/record/{}", id.0));
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(!page.contains("application/ld+json") && !page.contains("alert(1)"));
}

#[test]
fn the_site_map_lists_the_records_everyone_sees() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    let app = app(&store, &index);
    let (status, map) = get(&app, HOST, "/sitemap.xml");
    assert_eq!(status, StatusCode::OK);
    let origin = format!("https://{HOST}");
    assert!(
        map.contains(&format!(
            "<sitemap><loc>{origin}/sitemap/1</loc></sitemap>\n</sitemapindex>"
        )),
        "{map}"
    );
    let listed = |map: &str| map.matches("<url><loc>").count();
    let (_, before) = get(&app, HOST, "/sitemap/1");
    let first = format!("<url><loc>{origin}/record/1</loc><lastmod>2");
    assert!(before.contains(&first), "{before}");
    assert_eq!(listed(&before), 200);
    update(&store, InstanceId(1), InstanceChange::OpacHidden(true));
    let (_, after) = get(&app, HOST, "/sitemap/1");
    assert!(!after.contains("/record/1<"), "{after}");
    assert_eq!(listed(&after), listed(&before) - 1);
    // Without a valid host there is no address to give.
    let (status, _) = get(&app, "a/b", "/sitemap/1");
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

/// One request of a program that asks for `accept`: the status, the headers and the body.
fn asking(app: &Router, accept: &str, uri: &str) -> (StatusCode, HeaderMap, String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let request = Request::get(uri)
            .header("host", HOST)
            .header("accept", accept)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let (parts, body) = response.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        (parts.status, parts.headers, text)
    })
}

/// docs/specs/opac/record-as-data.md, items 1 to 6.
#[test]
fn the_address_of_a_record_answers_as_data_to_who_asks() {
    let (_dir, store) = imported();
    let store = Arc::new(store);
    let index = following(&store);
    let app = app(&store, &index);
    let (with_items, item) = (1..200)
        .map(InstanceId)
        .find_map(|id| {
            let item = store.items(id).unwrap().into_iter().next()?;
            item.barcode.is_some().then_some((id, item))
        })
        .unwrap();
    let address = format!("/record/{}", with_items.0);
    let barcode = item.barcode.unwrap();
    let iri = format!("<https://{HOST}/bibframe/instances/{}>", with_items.0);

    let (status, headers, turtle) = asking(&app, "text/turtle", &address);
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["content-type"], "text/turtle; charset=utf-8");
    assert_eq!(headers["content-location"], format!("{address}.ttl"));
    assert!(headers["vary"].to_str().unwrap().contains("Accept"));
    assert!(turtle.contains(&iri), "{turtle}");
    assert!(turtle.contains("bf:heldBy"), "{turtle}");
    // What only the library knows of the copy stays with it.
    for kept in ["bf:Barcode", "bf:UsePolicy", "bf:immediateAcquisition"] {
        assert!(!turtle.contains(kept), "{kept}: {turtle}");
    }
    assert!(!turtle.contains(&format!("\"{barcode}\"")), "{turtle}");

    let (status, _, same) = asking(&app, "*/*", &format!("{address}.ttl"));
    assert_eq!((status, same), (StatusCode::OK, turtle));
    let (_, headers, xml) = asking(&app, "application/rdf+xml", &address);
    assert_eq!(
        headers["content-type"],
        "application/rdf+xml; charset=utf-8"
    );
    assert!(xml.starts_with("<?xml"), "{xml}");
    let (_, _, said) = asking(&app, "application/ld+json", &address);
    let said: serde_json::Value = serde_json::from_str(&said).unwrap();
    assert_eq!(said["@id"], format!("https://{HOST}{address}"));

    // A browser gets the page, which names its other forms.
    let (_, headers, page) = asking(&app, "text/html,*/*;q=0.8", &address);
    assert!(
        headers["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/html")
    );
    assert!(headers["vary"].to_str().unwrap().contains("Accept"));
    assert!(page.contains(&format!(
        "<link rel=\"alternate\" type=\"text/turtle\" href=\"{address}.ttl\">"
    )));

    // The name the data gives the edition leads to its record.
    let named = format!("/bibframe/instances/{}", with_items.0);
    let (status, headers, _) = asking(&app, "text/turtle", &named);
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers["location"], address);

    update(&store, with_items, InstanceChange::OpacHidden(true));
    for form in ["ttl", "rdf", "jsonld"] {
        let (status, _, body) = asking(&app, "*/*", &format!("{address}.{form}"));
        assert_eq!(status, StatusCode::NOT_FOUND, "{form}");
        assert!(!body.contains("bibframe"), "{form}");
    }
}
