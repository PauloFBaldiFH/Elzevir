// SPDX-License-Identifier: GPL-3.0-or-later
//! The REST API under `/api/v1`: the public catalog in JSON of the model, and its
//! `OpenAPI` contract (docs/specs/opac/api.md).
//!
//! Its own design, not the Koha `api/v1`: Koha's objects carry `biblio` columns and MARC
//! tags, which never leave the edge here.

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{delete, get, post, put};
use std::collections::BTreeMap;

use elzevir_app::catalog::{CodeLists, Contributor, ItemNotes, ItemView, LoanedUntil, Movement};
use elzevir_app::material::{CarrierKind, ContentKind, Material};
use elzevir_app::opac::{self, Missing, RecordPage, ResultRow, ResultsPage};
use elzevir_app::opac_rules::OpacSight;
use elzevir_domain::catalog::{
    AgentKind, IdentifierKind, InstanceId, ItemId, NoteKind, SubjectKind, WorkRelationKind,
};
use serde::Serialize;

use crate::AppState;
use crate::opac_rules::Viewer;

mod any_edition;
mod bookings;
mod hosts;
mod patron;
mod reading_lists;
mod recalls;
pub(crate) use patron::{PlacedFee, bearer, bearer_text, hold_reason, unauthorized};

/// The `OpenAPI` document, written by hand and checked against the routes by the tests.
pub(crate) const OPENAPI: &str = include_str!("openapi.json");

/// Path of the `OpenAPI` document.
const OPENAPI_PATH: &str = "/api/v1/openapi.json";
/// Path of the search.
const SEARCH_PATH: &str = "/api/v1/search";
/// Path of one record.
const INSTANCE_PATH: &str = "/api/v1/instances/{id}";
/// Path of the patron's tokens.
const TOKENS_PATH: &str = "/api/v1/patron/tokens";
/// Path of the token of the request.
const CURRENT_TOKEN_PATH: &str = "/api/v1/patron/tokens/current";
/// Path of the patron's account.
const ACCOUNT_PATH: &str = "/api/v1/patron/account";
/// Path of the patron's loans.
const LOANS_PATH: &str = "/api/v1/patron/loans";
/// Path of the note about a loan.
const NOTE_PATH: &str = "/api/v1/patron/loans/{item}/note";
/// Path of the result of a report.
const REPORT_PATH: &str = "/api/v1/reports/{id}";
/// Path of a loan's renewal.
const RENEWAL_PATH: &str = "/api/v1/patron/loans/{item}/renewal";
/// Path of the patron's account lines.
const DEBTS_PATH: &str = "/api/v1/patron/debts";
/// Path of the patron's holds.
const HOLDS_PATH: &str = "/api/v1/patron/holds";
/// Path of the requests for any edition of a Work.
const REQUESTS_PATH: &str = "/api/v1/patron/hold-requests";
/// Path of a hold's part in its request.
const REQUEST_PATH: &str = "/api/v1/patron/holds/{id}/request";
/// Path of one hold.
const HOLD_PATH: &str = "/api/v1/patron/holds/{id}";
/// Path of a hold's suspension.
const SUSPENSION_PATH: &str = "/api/v1/patron/holds/{id}/suspension";
/// Path of a hold's pickup branch.
const PICKUP_PATH: &str = "/api/v1/patron/holds/{id}/pickup";
/// Path of a hold's request that its book is returned sooner.
const RECALL_PATH: &str = "/api/v1/patron/holds/{id}/recall";

/// Path of the patron's bookings.
const BOOKINGS_PATH: &str = "/api/v1/patron/bookings";
/// Path of one booking.
const BOOKING_PATH: &str = "/api/v1/patron/bookings/{id}";

/// Largest body of a request, in bytes (an explicit input limit, spec item 8).
const MAX_BODY: usize = 4 * 1024;

/// Every operation the router answers under `/api/v1`, as path and method, each of which
/// the document describes (spec, item 2).
#[cfg(test)]
const OPERATIONS: [(&str, &str); 25] = [
    (BOOKINGS_PATH, "get"),
    (BOOKING_PATH, "delete"),
    (RECALL_PATH, "put"),
    (RECALL_PATH, "delete"),
    (reading_lists::LISTS, "get"),
    (reading_lists::LIST, "get"),
    (REPORT_PATH, "get"),
    (NOTE_PATH, "put"),
    (OPENAPI_PATH, "get"),
    (SEARCH_PATH, "get"),
    (INSTANCE_PATH, "get"),
    (TOKENS_PATH, "post"),
    (CURRENT_TOKEN_PATH, "delete"),
    (ACCOUNT_PATH, "get"),
    (LOANS_PATH, "get"),
    (RENEWAL_PATH, "post"),
    (DEBTS_PATH, "get"),
    (HOLDS_PATH, "get"),
    (HOLDS_PATH, "post"),
    (HOLD_PATH, "delete"),
    (SUSPENSION_PATH, "put"),
    (SUSPENSION_PATH, "delete"),
    (PICKUP_PATH, "put"),
    (REQUESTS_PATH, "post"),
    (REQUEST_PATH, "delete"),
];

/// The API routes, with JSON answers for an unknown path or method (spec, item 3).
pub(crate) fn routes() -> Router<AppState> {
    let api = Router::new()
        .route(OPENAPI_PATH, get(openapi))
        .route(SEARCH_PATH, get(search))
        .route(INSTANCE_PATH, get(instance))
        .merge(reading_lists::routes())
        .route(REPORT_PATH, get(crate::report_studio::by_address))
        .route(TOKENS_PATH, post(patron::issue))
        .route(CURRENT_TOKEN_PATH, delete(patron::revoke))
        .route(ACCOUNT_PATH, get(patron::account))
        .route(LOANS_PATH, get(patron::loans))
        .route(RENEWAL_PATH, post(patron::renew))
        .route(DEBTS_PATH, get(patron::debts))
        .route(HOLDS_PATH, get(patron::holds).post(patron::place_hold))
        .route(HOLD_PATH, delete(patron::cancel_hold))
        .route(
            SUSPENSION_PATH,
            put(patron::suspend_hold).delete(patron::resume_hold),
        )
        .route(NOTE_PATH, put(patron::write_note))
        .route(PICKUP_PATH, put(patron::change_pickup))
        .route(RECALL_PATH, put(recalls::ask).delete(recalls::withdraw))
        .route(BOOKINGS_PATH, get(bookings::list))
        .route(BOOKING_PATH, delete(bookings::cancel))
        .route(REQUESTS_PATH, post(any_edition::place))
        .route(REQUEST_PATH, delete(any_edition::take_out))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .method_not_allowed_fallback(|| async {
            error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
        });
    Router::new()
        .merge(api)
        .route("/api/v1/{*rest}", axum::routing::any(unknown))
}

/// The answer to an address the API does not have, which the ones of a module that is off
/// give too (docs/specs/operations/modules.md, item 9). It is not kept: the module may come
/// back.
pub(crate) async fn unknown() -> Response {
    let absent = error(StatusCode::NOT_FOUND, "not_found");
    ([(header::CACHE_CONTROL, "no-store")], absent).into_response()
}

/// An error as the API tells it: `{"error": code}`.
pub(crate) fn error(status: StatusCode, code: &'static str) -> Response {
    #[derive(Serialize)]
    struct Body {
        error: &'static str,
    }
    (status, Json(Body { error: code })).into_response()
}

fn unavailable() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}

/// `GET /api/v1/openapi.json`.
async fn openapi() -> Response {
    let mut response = OPENAPI.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

/// One page of results (spec, item 6).
#[derive(Serialize)]
struct SearchJson {
    query: String,
    total: usize,
    page: usize,
    has_next: bool,
    results: Vec<ResultJson>,
}

#[derive(Serialize)]
struct ResultJson {
    instance: i64,
    work: i64,
    hub: Option<i64>,
    title: String,
    contributor: Option<String>,
    date: Option<String>,
    call_number: Option<String>,
    content: Option<&'static str>,
    carrier: Option<&'static str>,
    items: u32,
    available: u32,
    /// Not lent, but there to be read (search-and-record.md, item 4a).
    read_here: u32,
}

impl From<ResultRow> for ResultJson {
    fn from(row: ResultRow) -> Self {
        let (content, carrier) = material(row.hit.material);
        Self {
            instance: row.hit.instance.0,
            work: row.hit.work.0,
            hub: row.hit.hub.map(|hub| hub.0),
            title: row.hit.title,
            contributor: row.hit.main_contributor,
            date: row.hit.date,
            call_number: row.hit.call_number,
            content,
            carrier,
            items: row.items,
            available: row.available,
            read_here: row.read_here,
        }
    }
}

impl From<ResultsPage> for SearchJson {
    fn from(page: ResultsPage) -> Self {
        let results = page.rows.into_iter().map(ResultJson::from).collect();
        Self {
            query: page.query,
            total: page.total,
            page: page.page,
            has_next: page.has_next,
            results,
        }
    }
}

fn material(material: Material) -> (Option<&'static str>, Option<&'static str>) {
    (
        material.content.map(ContentKind::name),
        material.carrier.map(CarrierKind::name),
    )
}

/// `GET /api/v1/search?q=&page=` with the OPAC's advanced parameters (spec, item 6;
/// advanced-search.md, item 61).
async fn search(
    State(state): State<AppState>,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let ports = state.inner.opac.clone();
    let looks_at = state.inner.i18n.portal().place_looks_at;
    let found = tokio::task::spawn_blocking(move || {
        // The API searches the catalog; the repository scope is the OPAC's (deposit.md,
        // stage 5, item 4). A page that is not a number is read as the first one.
        let codes = ports.catalog.codes()?;
        let params = crate::opac::SearchParams::of_api(&pairs)
            .starting(&state)
            .placed(&codes, looks_at, None);
        let asked = opac::OpacSearch {
            text: &params.q,
            page: params.page,
            refined: params.refined(),
            ..opac::OpacSearch::default()
        };
        opac::search(&*ports.index, &*ports.catalog, None, &asked)
    })
    .await;
    match found {
        Ok(Ok(results)) => Json(SearchJson::from(results)).into_response(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// One record (spec, item 7).
#[derive(Serialize)]
struct InstanceJson {
    instance: i64,
    work: i64,
    hub: Option<i64>,
    title: String,
    work_title: String,
    other_titles: Vec<String>,
    publisher: Option<String>,
    date: Option<String>,
    classification: Option<String>,
    summary: Option<String>,
    audience: Option<String>,
    genres: Vec<String>,
    languages: Vec<String>,
    content: Option<&'static str>,
    carrier: Option<&'static str>,
    contributors: Vec<ApiContributor>,
    subjects: Vec<Named<SubjectKind>>,
    identifiers: Vec<Valued<IdentifierKind>>,
    notes: Vec<Valued<NoteKind>>,
    relations: Vec<Relation>,
    items: Vec<ItemJson>,
    /// The hosts it is part of (parts-and-host.md, item 26).
    hosts: Vec<hosts::HostJson>,
    /// How many of its parts the OPAC shows.
    parts: usize,
}

/// A contributor and what the record says they did.
#[derive(Serialize)]
struct ApiContributor {
    kind: AgentKind,
    name: String,
    /// The code of the role, such as `trl`.
    role: Option<String>,
    /// The role as the record writes it, such as `tradutor`.
    role_term: Option<String>,
}

impl From<Contributor> for ApiContributor {
    fn from(contributor: Contributor) -> Self {
        Self {
            kind: contributor.kind,
            name: contributor.name,
            role: contributor.role,
            role_term: contributor.role_term,
        }
    }
}

#[derive(Serialize)]
struct Named<K> {
    kind: K,
    name: String,
}

#[derive(Serialize)]
struct Valued<K> {
    kind: K,
    value: String,
}

#[derive(Serialize)]
struct Relation {
    kind: WorkRelationKind,
    work: i64,
}

/// An Item as the public sees it: never its barcode, inventory number or who has it.
#[derive(Serialize)]
pub(crate) struct ItemJson {
    branch: String,
    location: Option<String>,
    call_number: Option<String>,
    available: bool,
    /// Not lent, but there to be read (search-and-record.md, item 4a).
    read_here: bool,
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    due: Option<String>,
    /// The public note; the staff note is never public (item-batches.md, item 19).
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

impl InstanceJson {
    fn new(page: RecordPage, codes: &CodeLists, notes: &BTreeMap<ItemId, ItemNotes>) -> Self {
        let RecordPage { instance, items } = page;
        let (content, carrier) = material(instance.material);
        Self {
            instance: instance.id.0,
            work: instance.work.0,
            hub: instance.hub.map(|hub| hub.0),
            title: instance.title,
            work_title: instance.work_title,
            other_titles: instance.other_titles,
            publisher: instance.publisher,
            date: instance.date,
            classification: instance.classification,
            summary: instance.summary,
            audience: instance.audience,
            genres: instance.genres,
            languages: instance.languages,
            content,
            carrier,
            contributors: (instance.contributors.into_iter())
                .map(ApiContributor::from)
                .collect(),
            subjects: named(instance.subjects),
            identifiers: valued(instance.identifiers),
            notes: valued(instance.notes),
            relations: instance
                .relations
                .into_iter()
                .map(|(kind, work)| Relation { kind, work: work.0 })
                .collect(),
            items: items
                .iter()
                .map(|item| {
                    let note = notes.get(&item.id).and_then(|notes| notes.public.clone());
                    item_json(item, codes, note)
                })
                .collect(),
            hosts: Vec::new(),
            parts: 0,
        }
    }
}

fn named<K>(pairs: Vec<(K, String)>) -> Vec<Named<K>> {
    pairs
        .into_iter()
        .map(|(kind, name)| Named { kind, name })
        .collect()
}

fn valued<K>(pairs: Vec<(K, String)>) -> Vec<Valued<K>> {
    pairs
        .into_iter()
        .map(|(kind, value)| Valued { kind, value })
        .collect()
}

pub(crate) fn item_json(item: &ItemView, codes: &CodeLists, note: Option<String>) -> ItemJson {
    ItemJson {
        branch: codes.branch(item.home_branch).to_owned(),
        location: item.location.map(|id| codes.location(id).to_owned()),
        call_number: item.call_number.clone(),
        available: item.state().is_available(),
        read_here: codes.is_read_here(&item.state()),
        status: item_status(item),
        due: item
            .due
            .and_then(LoanedUntil::day)
            .map(|due| due.to_string()),
        note,
    }
}

/// An Item's status in the order the OPAC tells it: lost first, then where it is in
/// circulation, then the gravest status number (busca-e-registro.md, item 7).
///
/// Koha: the order of `item-status.inc` in the OPAC.
fn item_status(item: &ItemView) -> &'static str {
    let status = item.status_shown();
    if status.lost != 0 {
        return "lost";
    }
    match (item.due, item.movement) {
        (Some(_), _) => "on_loan",
        (None, Movement::InTransit) => "in_transit",
        (None, Movement::OnHoldShelf) => "on_hold_shelf",
        (None, Movement::Shelved | Movement::InKit) => {
            if status.withdrawn != 0 {
                "withdrawn"
            } else if status.damaged != 0 {
                "damaged"
            } else if status.restricted != 0 {
                "restricted"
            } else if status.not_for_loan != 0 {
                "not_for_loan"
            } else {
                "available"
            }
        }
    }
}

/// `GET /api/v1/instances/{id}`.
async fn instance(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Ok(id) = id.parse::<i64>().map(InstanceId) else {
        return error(StatusCode::NOT_FOUND, "not_found");
    };
    let ports = state.inner.opac.clone();
    let host_reader = state.hosts.clone();
    let today = crate::patrons::today(&state);
    let hidden = state.inner.i18n.portal().hidden_notes;
    let read = tokio::task::spawn_blocking(move || {
        let Some(mut page) = opac::record(&*ports.catalog, id, OpacSight::Public).map_err(drop)?
        else {
            return Ok(None);
        };
        for item in &mut page.items {
            item.stand_on(today);
        }
        // What the library keeps out of the record page stays out of here too
        // (docs/specs/catalog/opac-visibility.md, item 30).
        (page.instance.notes).retain(|(kind, _)| !hidden.has(crate::opac::note_kind(*kind)));
        let codes = ports.catalog.codes().map_err(drop)?;
        let notes = ports.catalog.item_notes(id).map_err(drop)?;
        let (in_hosts, part_count) =
            hosts::record_hosts(host_reader.as_deref(), id).map_err(drop)?;
        Ok::<_, ()>(Some(InstanceJson {
            hosts: in_hosts,
            parts: part_count,
            ..InstanceJson::new(page, &codes, &notes)
        }))
    })
    .await;
    match read {
        Ok(Ok(Some(record))) => Json(record).into_response(),
        Ok(Ok(None)) => match crate::opac::why_missing(&state, id, Viewer::default()).await {
            Some(Missing::Merged(InstanceId(kept))) => {
                let address = INSTANCE_PATH.replace("{id}", &kept.to_string());
                let body = error(StatusCode::MOVED_PERMANENTLY, "merged");
                crate::opac::merged(&address, body)
            }
            Some(Missing::Withdrawn) => crate::opac::gone(error(StatusCode::GONE, "gone")),
            Some(Missing::Unknown) => error(StatusCode::NOT_FOUND, "not_found"),
            None => unavailable(),
        },
        Ok(Err(())) | Err(_) => unavailable(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_document_names_every_route_and_only_them() {
        let document: serde_json::Value = serde_json::from_str(OPENAPI).unwrap_or_default();
        assert_eq!(document["openapi"], "3.0.3");
        let mut documented: Vec<(&str, &str)> = document["paths"]
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(path, operations)| {
                operations
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(move |(method, _)| (path.as_str(), method.as_str()))
            })
            .collect();
        documented.sort_unstable();
        let mut routed = OPERATIONS.to_vec();
        routed.sort_unstable();
        assert_eq!(documented, routed);
    }

    /// The values a schema of the document allows, as strings.
    fn allowed(schema: &str) -> Vec<String> {
        let document: serde_json::Value = serde_json::from_str(OPENAPI).unwrap_or_default();
        let schema = &document["components"]["schemas"][schema];
        let values = schema["enum"]
            .as_array()
            .or_else(|| schema["properties"]["kind"]["enum"].as_array());
        values
            .into_iter()
            .flatten()
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect()
    }

    fn names<K: Serialize>(all: &[K]) -> Vec<String> {
        all.iter()
            .filter_map(|kind| serde_json::to_value(kind).ok())
            .filter_map(|value| value.as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn the_document_lists_every_kind_the_model_has() {
        let content: Vec<String> = ContentKind::all()
            .iter()
            .map(|kind| kind.name().to_owned())
            .collect();
        assert_eq!(allowed("Content"), content);
        let carriers: Vec<String> = [CarrierKind::Print, CarrierKind::Online, CarrierKind::Disc]
            .iter()
            .map(|kind| kind.name().to_owned())
            .collect();
        assert_eq!(allowed("Carrier"), carriers);
        assert_eq!(allowed("Contributor"), names(AgentKind::ALL));
        assert_eq!(allowed("Subject"), names(SubjectKind::ALL));
        assert_eq!(allowed("Identifier"), names(IdentifierKind::ALL));
        assert_eq!(allowed("Note"), names(NoteKind::ALL));
        assert_eq!(allowed("Relation"), names(WorkRelationKind::ALL));
    }
}
