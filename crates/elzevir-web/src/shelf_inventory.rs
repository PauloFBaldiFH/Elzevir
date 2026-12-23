// SPDX-License-Identifier: GPL-3.0-or-later
//! The live inventory at the shelf (docs/specs/catalog/inventory.md, section 6): the
//! sessions, and the screen that answers each reading.

use std::sync::Arc;

use askama::Template;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::shelf_inventory::{
    ShelfCounts, ShelfInventories, ShelfInventoryCommand, ShelfInventoryError,
    ShelfInventoryOutput, ShelfInventoryRefusal, ShelfNeighbor, ShelfNeighbors, ShelfPlan,
    ShelfReading, ShelfScan, ShelfSession, ShelfSessionId,
};
use elzevir_app::staff::Permission;
use elzevir_domain::inventory::InventoryProblem;
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_web_templates::{
    I18n, InventoryChoice, ShelfAnswer, ShelfLineView, ShelfSessionRow, StaffShelfSession,
    StaffShelfSessions,
};
use serde::Deserialize;

use crate::circulation::now;
use crate::inventory::{InventoryFields, counted, form_of, problems, session_of};
use crate::label_batches::{moment, stamp};
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of sessions (item 14).
const LIST: &str = "/equipe/acervo/inventario/estante";

/// The orders a shelf may have, the ones of the shelf order contract (item 15).
const SCHEMES: [ShelfScheme; 4] = [
    ShelfScheme::Dewey,
    ShelfScheme::Udc,
    ShelfScheme::LibraryOfCongress,
    ShelfScheme::Other,
];

/// The pages and commands of the sessions.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list).post(start))
        .route("/equipe/acervo/inventario/estante/{id}", get(show))
        .route("/equipe/acervo/inventario/estante/{id}/leitura", post(read))
        .route("/equipe/acervo/inventario/estante/{id}/encerrar", post(end))
}

/// Whether the operator may count shelves (item 14).
pub(crate) fn counts_shelves(state: &AppState, session: &ActiveSession) -> bool {
    state.shelf_inventories.is_some() && session.identity.can(Permission::Cataloguing)
}

type Sessions = Arc<dyn ShelfInventories>;

fn open(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Sessions), Box<Response>> {
    let session = session_of(state, headers)?;
    match state.shelf_inventories.clone() {
        Some(sessions) => Ok((session, sessions)),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

fn unavailable() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

const fn scheme_key(scheme: ShelfScheme) -> &'static str {
    match scheme {
        ShelfScheme::Dewey => "shelf-order-ddc",
        ShelfScheme::Udc => "shelf-order-udc",
        ShelfScheme::LibraryOfCongress => "shelf-order-lcc",
        ShelfScheme::Other => "shelf-order-other",
    }
}

/// What a session counts, in words: its places, the range and the order.
fn plan_text(t: &I18n, session: &ShelfSession) -> String {
    let mut parts = session.places.clone();
    if parts.is_empty() {
        parts.push(t.get("shelf-whole"));
    }
    let area = &session.plan.area;
    match (&area.call_number_from, &area.call_number_to) {
        (Some(from), Some(to)) => {
            parts.push(t.get_texts("shelf-range", &[("from", from), ("to", to)]));
        }
        (Some(from), None) => parts.push(t.get_with("shelf-range-from", "from", from)),
        (None, Some(to)) => parts.push(t.get_with("shelf-range-to", "to", to)),
        (None, None) => {}
    }
    parts.push(t.get(scheme_key(session.plan.scheme)));
    parts.join(" · ")
}

fn counts_text(t: &I18n, counts: ShelfCounts) -> String {
    t.get_numbers(
        "shelf-counts",
        &[
            ("read", u64::from(counts.read)),
            ("attention", u64::from(counts.attention)),
        ],
    )
}

fn row(state: &AppState, session: &ShelfSession) -> ShelfSessionRow {
    let t = &state.inner.i18n;
    let opened = stamp(
        state,
        "shelf-opened",
        &session.opened_at,
        session.opened_by.as_deref(),
    );
    let ended = session
        .closed_at
        .as_deref()
        .map(|at| t.get_with("shelf-ended", "when", &moment(state, t, at)));
    ShelfSessionRow {
        url: format!("{LIST}/{}", session.id.0),
        title: t.get_with("shelf-session", "number", &session.id.0.to_string()),
        plan: plan_text(t, session),
        stamp: [Some(opened), ended]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        counts: counts_text(t, session.counts),
    }
}

/// A neighbour as the line names it.
fn book(book: &ShelfNeighbor) -> String {
    format!("{} ({})", book.call_number, book.title)
}

/// Item 18: where a book out of order belongs.
fn belongs_between(t: &I18n, neighbors: &ShelfNeighbors) -> Option<String> {
    match (&neighbors.before, &neighbors.after) {
        (Some(before), Some(after)) => Some(t.get_texts(
            "shelf-between",
            &[("before", &book(before)), ("after", &book(after))],
        )),
        (Some(before), None) => Some(t.get_with("shelf-after", "before", &book(before))),
        (None, Some(after)) => Some(t.get_with("shelf-before", "after", &book(after))),
        (None, None) => None,
    }
}

/// One reading, in words (items 18 and 19).
fn line(state: &AppState, reading: &ShelfReading) -> ShelfLineView {
    let t = &state.inner.i18n;
    let mut parts = Vec::new();
    if let Some(before) = &reading.before {
        parts.push(stamp(
            state,
            "shelf-read-before",
            &before.at,
            before.by.as_deref(),
        ));
    }
    if reading.problems.is_empty() {
        parts.push(t.get("shelf-in-place"));
    } else {
        parts.push(problems(t, &reading.problems));
    }
    if reading.problems.contains(&InventoryProblem::WrongPlace)
        && let Some(found) = &reading.found
    {
        let home = [
            Some(&found.home.branch),
            found.home.sublocation.as_ref(),
            found.home.collection.as_ref(),
        ];
        let home: Vec<&str> = home
            .into_iter()
            .flatten()
            .map(String::as_str)
            .filter(|name| !name.is_empty())
            .collect();
        parts.push(t.get_with("shelf-belongs", "place", &home.join(" · ")));
    }
    if let Some(neighbors) = &reading.neighbors {
        let last = neighbors.last.as_ref();
        parts.extend(last.map(|last| t.get_with("shelf-read-after", "last", &book(last))));
        parts.extend(belongs_between(t, neighbors));
    }
    let found = reading.found.as_ref();
    ShelfLineView {
        barcode: reading.barcode.clone(),
        title: found.map(|found| found.title.clone()).unwrap_or_default(),
        call_number: found
            .and_then(|found| found.call_number.clone())
            .unwrap_or_default(),
        attention: !reading.problems.is_empty(),
        text: parts.join(". "),
    }
}

async fn list_page(
    state: &AppState,
    session: &ActiveSession,
    sessions: Sessions,
    fields: &InventoryFields,
    refused: Option<&'static str>,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().ok()?;
        Some((codes, sessions.shelf_sessions().ok()?))
    });
    let Ok(Some((codes, stored))) = read.await else {
        return unavailable();
    };
    let t = &state.inner.i18n;
    let (open, ended): (Vec<_>, Vec<_>) = stored
        .iter()
        .partition(|session| session.closed_at.is_none());
    let rows = |of: Vec<&ShelfSession>| of.into_iter().map(|one| row(state, one)).collect();
    let mut response = render(&StaffShelfSessions {
        t,
        csrf: &session.csrf,
        form: form_of(fields, &codes),
        schemes: SCHEMES
            .into_iter()
            .map(|scheme| InventoryChoice {
                value: scheme.code().to_owned(),
                name: t.get(scheme_key(scheme)),
                selected: scheme.code() == fields.ordem,
            })
            .collect(),
        refused,
        open: rows(open),
        ended: rows(ended),
    });
    if refused.is_some() {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/acervo/inventario/estante` (items 14 and 15).
async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, sessions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let here = crate::active_branch::active(&state, &session).await;
    let mut fields = InventoryFields::default();
    fields.branch = here.map(|branch| branch.0.to_string()).unwrap_or_default();
    list_page(&state, &session, sessions, &fields, None).await
}

async fn submit(
    session: &ActiveSession,
    sessions: Sessions,
    command: ShelfInventoryCommand,
) -> Result<ShelfInventoryOutput, ShelfInventoryError> {
    let actor = session.identity.id;
    tokio::task::spawn_blocking(move || sessions.change_shelf_inventory(actor, command))
        .await
        .unwrap_or_else(|error| Err(ShelfInventoryError::Unavailable(error.to_string())))
}

/// `POST /equipe/acervo/inventario/estante`: opens a session and goes to it (item 15).
async fn start(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<InventoryFields>,
) -> Response {
    let (session, sessions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (area, filters) = match counted(&fields) {
        Ok(counted) => counted,
        Err(key) => return list_page(&state, &session, sessions, &fields, Some(key)).await,
    };
    let plan = ShelfPlan {
        area,
        scheme: ShelfScheme::from_code(&fields.ordem),
        filters,
    };
    let command = ShelfInventoryCommand::Open(Box::new(plan));
    match submit(&session, Arc::clone(&sessions), command).await {
        Ok(ShelfInventoryOutput::Opened(id)) => {
            Redirect::to(&format!("{LIST}/{}", id.0)).into_response()
        }
        Err(ShelfInventoryError::Refused(_)) => {
            let backwards = Some("shelf-error-backwards");
            list_page(&state, &session, sessions, &fields, backwards).await
        }
        _ => unavailable(),
    }
}

/// The page of a session, with the answer to the reading just made on top.
async fn session_page(
    state: &AppState,
    session: &ActiveSession,
    sessions: Sessions,
    id: ShelfSessionId,
    (answered, refused): (Option<ShelfReading>, Option<String>),
) -> Response {
    let read = tokio::task::spawn_blocking(move || sessions.shelf_session(id)).await;
    let mut page = match read {
        Ok(Ok(Some(page))) => page,
        Ok(Ok(None)) => return crate::opac::not_found(state),
        _ => return unavailable(),
    };
    if let Some(answered) = answered {
        page.latest
            .retain(|reading| reading.number != answered.number);
        page.latest.insert(0, answered);
    }
    let is_open = page.session.closed_at.is_none();
    let Ok(key) = random_token() else {
        return unavailable();
    };
    let status = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let mut response = render(&StaffShelfSession {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        number: id.0,
        session: row(state, &page.session),
        key: is_open.then_some(key),
        refused,
        lines: page
            .latest
            .iter()
            .map(|reading| line(state, reading))
            .collect(),
    });
    *response.status_mut() = status;
    response
}

/// `GET /equipe/acervo/inventario/estante/{id}` (items 17 to 22).
async fn show(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    match open(&state, &headers) {
        Ok((session, sessions)) => {
            session_page(&state, &session, sessions, ShelfSessionId(id), (None, None)).await
        }
        Err(response) => *response,
    }
}

/// One reading, as posted.
#[derive(Deserialize)]
struct Posted {
    csrf: String,
    #[serde(default)]
    key: String,
    #[serde(default)]
    barcode: String,
    /// Set by the script, which wants the line alone.
    parte: Option<String>,
}

fn refusal_text(state: &AppState, refusal: &ShelfInventoryRefusal) -> String {
    let t = &state.inner.i18n;
    match refusal {
        ShelfInventoryRefusal::UnknownSession(_) => t.get("shelf-error-unknown"),
        ShelfInventoryRefusal::Closed { at } => {
            t.get_with("shelf-error-ended", "when", &moment(state, t, at))
        }
        ShelfInventoryRefusal::RangeBackwards => t.get("shelf-error-backwards"),
        ShelfInventoryRefusal::NotABarcode => t.get("shelf-error-not-a-barcode"),
    }
}

/// The answer to the script: the line, with the counts in headers of their own.
fn part(state: &AppState, reading: &ShelfReading, counts: ShelfCounts) -> Response {
    let answer = ShelfAnswer {
        line: line(state, reading),
    };
    match answer.render() {
        Ok(html) => (
            [
                ("x-elzevir-read", counts.read.to_string()),
                ("x-elzevir-attention", counts.attention.to_string()),
            ],
            Html(html),
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// `POST /equipe/acervo/inventario/estante/{id}/leitura`: one reading (items 17 to 23).
/// The script gets the line alone, and a status that says whether the reading may be sent
/// again; without scripts the page comes back with the line on top.
async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let alone = posted.parte.is_some();
    if alone && current_session(&state, &headers).is_none() {
        // The readings wait on the device until the person signs in again (item 20).
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let (session, sessions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = ShelfSessionId(id);
    let command = ShelfInventoryCommand::Read(ShelfScan {
        session: id,
        key: posted.key,
        barcode: posted.barcode,
        at: now(&state),
    });
    match submit(&session, Arc::clone(&sessions), command).await {
        Ok(ShelfInventoryOutput::Read(reading, counts)) if alone => part(&state, &reading, counts),
        Ok(ShelfInventoryOutput::Read(reading, _)) => {
            session_page(&state, &session, sessions, id, (Some(*reading), None)).await
        }
        Err(ShelfInventoryError::Refused(refusal)) => {
            let text = refusal_text(&state, &refusal);
            if !alone {
                return session_page(&state, &session, sessions, id, (None, Some(text))).await;
            }
            let status = match refusal {
                ShelfInventoryRefusal::UnknownSession(_) => StatusCode::NOT_FOUND,
                ShelfInventoryRefusal::Closed { .. } => StatusCode::CONFLICT,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            (status, text).into_response()
        }
        _ => unavailable(),
    }
}

/// The form that ends a session.
#[derive(Deserialize)]
struct Ending {
    csrf: String,
}

/// `POST /equipe/acervo/inventario/estante/{id}/encerrar` (item 24).
async fn end(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Ending>,
) -> Response {
    let (session, sessions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = ShelfSessionId(id);
    let command = ShelfInventoryCommand::Close(id);
    match submit(&session, Arc::clone(&sessions), command).await {
        // One that had already ended shows how it is.
        Ok(_) | Err(ShelfInventoryError::Refused(ShelfInventoryRefusal::Closed { .. })) => {
            Redirect::to(&format!("{LIST}/{}", id.0)).into_response()
        }
        Err(ShelfInventoryError::Refused(_)) => {
            session_page(&state, &session, sessions, id, (None, None)).await
        }
        Err(_) => unavailable(),
    }
}
