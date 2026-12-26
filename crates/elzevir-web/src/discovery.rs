// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library tells search engines, beyond each page: `robots.txt`, the site map, the
//! browser's own search box, and the group of the appearance page that decides it
//! (docs/specs/opac/found-by-search-engines.md, items 10 to 17).

use std::fmt::Write as _;
use std::sync::Arc;

use askama::Template;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::appearance::AppearanceCommand;
use elzevir_app::oai::{OaiCatalog, OaiUnavailable};
use elzevir_app::site_map;
use elzevir_domain::discovery::{Discovery, LibraryDescription, MAX_DESCRIPTION_CHARS};
use elzevir_web_templates::{DiscoveryGroup, OpenSearch, SiteMap, SiteMapIndex, SiteMapRecord};
use serde::Deserialize;

use crate::AppState;
use crate::appearance::{Shown, after, open, page, stored};
use crate::catalog::request_origin;
use crate::security::tokens_match;

/// The addresses a search engine reads, and the form that decides what they say.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/robots.txt", get(robots))
        .route("/sitemap.xml", get(index))
        .route("/sitemap/{block}", get(block))
        .route("/opensearch.xml", get(open_search))
        .route("/equipe/admin/aparencia/buscadores", post(save))
}

impl AppState {
    /// The records of the site map, while the library lets search engines show the OPAC.
    fn told_records(&self) -> Option<Arc<dyn OaiCatalog>> {
        self.protocols
            .public_records
            .clone()
            .filter(|_| self.inner.i18n.discovery().engines)
    }
}

/// What no search engine has a reason to read: the areas of the staff and of patrons, the
/// interfaces for programs, the searches, which have no end, and the other forms of a record.
const NOT_READ: [&str; 11] = [
    "/equipe",
    "/conta",
    "/api/",
    "/oai",
    "/sru",
    "/search",
    "/problema",
    "/record/*/cite",
    "/record/*/export",
    "/record/*/shelf",
    "/listas/*/cite",
];

/// `GET /robots.txt` (item 13).
async fn robots(State(state): State<AppState>, headers: HeaderMap) -> Response {
    // Nothing of a catalog only for who signed in is for a search engine
    // (docs/specs/opac/closed-catalog.md, item 7).
    if !state.inner.i18n.portal().public_catalog {
        let text = "User-agent: *\nDisallow: /\n";
        return ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response();
    }
    let mut text = String::from("User-agent: *\n");
    for path in NOT_READ {
        text.push_str("Disallow: ");
        text.push_str(path);
        text.push('\n');
    }
    if state.told_records().is_some()
        && let Some(origin) = request_origin(&state, &headers)
        && writeln!(text, "\nSitemap: {origin}/sitemap.xml").is_err()
    {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
}

/// Reads the records of the site map with `read` and answers with the document `write`
/// makes of them for the address the visitor used.
async fn mapped<T: Send + 'static>(
    state: &AppState,
    headers: &HeaderMap,
    read: impl FnOnce(&dyn OaiCatalog) -> Result<Option<T>, OaiUnavailable> + Send + 'static,
    write: impl FnOnce(&str, T) -> askama::Result<String>,
) -> Response {
    let Some(records) = state.told_records() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(origin) = request_origin(state, headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    match tokio::task::spawn_blocking(move || read(&*records)).await {
        Ok(Ok(Some(found))) => xml("application/xml; charset=utf-8", write(&origin, found)),
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn xml(kind: &'static str, document: askama::Result<String>) -> Response {
    document.map_or_else(
        |_| StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        |text| ([(header::CONTENT_TYPE, kind)], text).into_response(),
    )
}

/// `GET /sitemap.xml`: the blocks of records (item 14).
async fn index(State(state): State<AppState>, headers: HeaderMap) -> Response {
    mapped(
        &state,
        &headers,
        |records| site_map::blocks(records).map(Some),
        |origin, blocks| SiteMapIndex { origin, blocks }.render(),
    )
    .await
}

/// `GET /sitemap/{block}`: the records of a block (item 15).
async fn block(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    mapped(
        &state,
        &headers,
        move |records| site_map::block(records, number),
        |origin, found| {
            let records = found
                .into_iter()
                .map(|(instance, changed)| SiteMapRecord {
                    id: instance.0,
                    changed: changed.as_str().to_owned(),
                })
                .collect();
            SiteMap { origin, records }.render()
        },
    )
    .await
}

/// The most characters of the name of a search box in the format.
const SHORT_NAME_CHARS: usize = 16;

/// `GET /opensearch.xml`: the catalogue among the search boxes of the browser (item 17).
async fn open_search(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(origin) = request_origin(&state, &headers) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let name = t.site_name();
    let short: String = name.chars().take(SHORT_NAME_CHARS).collect();
    let document = OpenSearch {
        origin: &origin,
        short_name: short.trim_end().to_owned(),
        description: t.get_with("opac-opensearch-description", "name", &name),
        long_name: name,
    };
    xml(
        "application/opensearchdescription+xml; charset=utf-8",
        document.render(),
    )
}

/// The group as the appearance page shows it for `discovery`.
pub(crate) fn group(discovery: Discovery) -> DiscoveryGroup {
    DiscoveryGroup {
        engines: discovery.engines,
        description: discovery
            .description
            .map(|text| text.as_str().to_owned())
            .unwrap_or_default(),
        most: MAX_DESCRIPTION_CHARS,
    }
}

/// The fields of the form, as posted.
#[derive(Deserialize)]
struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    engines: Option<String>,
    #[serde(default)]
    description: String,
}

/// `POST /equipe/admin/aparencia/buscadores`: saves what search engines are told (item 12).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let engines = fields.engines.is_some();
    let shown = Shown {
        row_version: fields.row_version,
        discovery: Some(DiscoveryGroup {
            engines,
            description: fields.description.clone(),
            most: MAX_DESCRIPTION_CHARS,
        }),
        ..Shown::of(&appearance)
    };
    let Ok(description) = LibraryDescription::new(&fields.description) else {
        let message = state.inner.i18n.get("appearance-discovery-error");
        let refused = Some((StatusCode::UNPROCESSABLE_ENTITY, message));
        return page(&state, &session, &appearance, Some(shown), None, refused).await;
    };
    let command = AppearanceCommand::Discovery {
        discovery: Discovery {
            engines,
            description,
        },
        row_version: fields.row_version,
    };
    after(
        &state,
        &session,
        &settings,
        command,
        Some(shown),
        "buscadores",
    )
    .await
}
