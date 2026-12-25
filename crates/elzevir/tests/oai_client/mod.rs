// SPDX-License-Identifier: GPL-3.0-or-later
//! The OAI-PMH repository of a store, asked in the same process, for the tests of `/oai`.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use elzevir_app::memory::{MemoryProbe, MemoryReport};
use elzevir_app::oai::OaiSettings;
use elzevir_app::parallelism::Parallelism;
use elzevir_app::rdf::IriBase;
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, OaiEvent, OaiRepository, OpacPorts, StaffPorts, WebConfig, router};
use elzevir_web_templates::I18n;
use http_body_util::BodyExt;
use tower::ServiceExt;

struct NoCounters;

impl MemoryProbe for NoCounters {
    fn report(&self) -> MemoryReport {
        MemoryReport {
            allocator: "system",
            counters: None,
        }
    }
}

/// An index with nothing in it.
pub(crate) fn empty_index() -> Arc<TantivyIndex> {
    Arc::new(TantivyIndex::in_memory(Parallelism::Serial).unwrap())
}

pub(crate) fn state(store: &Arc<ElzevirStore>, index: Arc<TantivyIndex>) -> AppState {
    AppState::new(
        Arc::clone(store) as _,
        Arc::new(NoCounters),
        OpacPorts {
            catalog: Arc::clone(store) as _,
            index: index as _,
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
}

pub(crate) fn settings(max_count: usize) -> OaiSettings {
    OaiSettings {
        repository_identifier: "biblioteca.example".to_owned(),
        base_url: "https://biblioteca.example/oai".to_owned(),
        repository_name: "Biblioteca de exemplo".to_owned(),
        admin_emails: vec!["admin@biblioteca.example".to_owned()],
        max_count,
        resources: IriBase::new("https://biblioteca.example/bibframe")
            .with_server("https://biblioteca.example"),
    }
}

pub(crate) type Events = Arc<Mutex<Vec<OaiEvent>>>;

/// The server of `store`, whose searches ask `index`, with `max_count` records a page.
pub(crate) fn app(
    store: &Arc<ElzevirStore>,
    index: Arc<TantivyIndex>,
    max_count: usize,
) -> (Router, Events) {
    let events: Events = Arc::default();
    let sink = Arc::clone(&events);
    let repository = OaiRepository {
        catalog: Arc::clone(store) as _,
        sets: Arc::clone(store) as _,
        reader: Arc::default(),
        settings: Arc::new(settings(max_count)),
        log: Arc::new(move |event| sink.lock().unwrap().push(event)),
    };
    (router(state(store, index).with_oai(repository)), events)
}

/// One request, on a runtime of its own: the store's writer is waited for synchronously,
/// which cannot happen inside a runtime, so the tests stay synchronous.
pub(crate) fn send(app: &Router, request: Request<Body>) -> (StatusCode, String, String) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let kind = response
            .headers()
            .get(header::CONTENT_TYPE)
            .map(|value| value.to_str().unwrap().to_owned())
            .unwrap_or_default();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, kind, String::from_utf8(bytes.to_vec()).unwrap())
    })
}

pub(crate) fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect::<Vec<_>>()
        .concat()
}

fn query(arguments: &[(&str, &str)]) -> String {
    arguments
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

pub(crate) fn get(app: &Router, arguments: &[(&str, &str)]) -> String {
    let uri = format!("/oai?{}", query(arguments));
    let (status, kind, body) = send(app, Request::get(uri).body(Body::empty()).unwrap());
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(kind, "text/xml; charset=utf-8");
    body
}

pub(crate) fn token(xml: &str) -> Option<String> {
    let rest = xml.split("<resumptionToken").nth(1)?;
    let (_, after) = rest.split_once('>')?;
    after
        .split_once("</resumptionToken>")
        .map(|(token, _)| token.to_owned())
}
