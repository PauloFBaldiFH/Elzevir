// SPDX-License-Identifier: GPL-3.0-or-later
//! The live inventory at the shelf (docs/specs/catalog/inventory.md, section 6): the
//! sessions, and the screen that answers each reading.

use std::sync::Arc;

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::item_status::StatusName;
use elzevir_app::shelf_inventory::{
    ShelfAttention, ShelfCounts, ShelfInventories, ShelfInventoryCommand, ShelfInventoryError,
    ShelfInventoryOutput, ShelfInventoryRefusal, ShelfMissing, ShelfNeighbor, ShelfNeighbors,
    ShelfPlan, ShelfReading, ShelfScan, ShelfSession, ShelfSessionId,
};
use elzevir_app::staff::Permission;
use elzevir_domain::inventory::InventoryProblem;
use elzevir_web_templates::{
    I18n, ShelfAnswer, ShelfLineView, ShelfListLine, ShelfSessionRow, StaffShelfList,
    StaffShelfSession, StaffShelfSessions, url_encode,
};
use serde::Deserialize;

use crate::circulation::now;
use crate::csv_file::csv_file;
use crate::inventory::{
    InventoryFields, LIST_COLUMNS, counted, form_of, problems, scheme_key, session_of,
};
use crate::label_batches::{moment, stamp};
use crate::security::{random_token, tokens_match};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of sessions (item 14).
const LIST: &str = "/equipe/acervo/inventario/estante";

/// How many lines a page of a list has (item 29).
const PAGE: usize = 100;

/// The pages and commands of the sessions.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list).post(start))
        .route("/equipe/acervo/inventario/estante/{id}", get(show))
        .route(
            "/equipe/acervo/inventario/estante/{id}/faltantes",
            get(missing),
        )
        .route(
            "/equipe/acervo/inventario/estante/{id}/atencao",
            get(attention),
        )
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
    let statuses = state.item_statuses.clone();
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().ok()?;
        let names = statuses.and_then(|desk| desk.status_names().ok());
        Some((
            codes,
            names.unwrap_or_default(),
            sessions.shelf_sessions().ok()?,
        ))
    });
    let Ok(Some((codes, names, stored))) = read.await else {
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
        form: form_of(t, fields, &codes, &names),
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
    let fields = InventoryFields::at_the_shelf(here);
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
        scheme: fields.scheme(),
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
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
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

/// Which part of a list is asked for.
#[derive(Deserialize)]
struct Asked {
    pagina: Option<usize>,
    /// `csv` for the file with every line.
    formato: Option<String>,
}

impl Asked {
    fn is_file(&self) -> bool {
        self.formato.as_deref() == Some("csv")
    }

    /// The page, from 1, and the lines before it and in it.
    fn part(&self) -> (usize, usize, usize) {
        let page = self.pagina.unwrap_or(1).max(1);
        if self.is_file() {
            (1, 0, usize::MAX)
        } else {
            (page, (page - 1).saturating_mul(PAGE), PAGE)
        }
    }
}

/// The words of one of the two lists.
struct ListWords {
    title: &'static str,
    hint: &'static str,
    total: &'static str,
    when: &'static str,
    /// The last part of its address, and the name of its file.
    path: &'static str,
}

/// A list of a session, as a page or as a file (item 29).
fn list_answer(
    state: &AppState,
    words: &ListWords,
    asked: &Asked,
    (session, total): (&ShelfSession, usize),
    lines: Vec<ShelfListLine>,
) -> Response {
    let t = &state.inner.i18n;
    if asked.is_file() {
        let columns: Vec<String> = LIST_COLUMNS
            .iter()
            .chain([&words.when])
            .map(|key| t.get(key))
            .collect();
        let rows: Vec<Vec<String>> = lines
            .into_iter()
            .map(|line| {
                vec![
                    line.barcode,
                    line.title,
                    line.call_number,
                    line.text,
                    line.when,
                ]
            })
            .collect();
        let name = format!("inventario-{}-{}.csv", session.id.0, words.path);
        return csv_file(t, &name, &columns, &rows);
    }
    let (page, ..) = asked.part();
    let pages = total.div_ceil(PAGE).max(1);
    let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let mut status = t.get_numbers(words.total, &[("count", number(total))]);
    if pages > 1 {
        let of = [("page", number(page)), ("pages", number(pages))];
        status = format!("{status} · {}", t.get_numbers("shelf-page", &of));
    }
    let session = row(state, session);
    let address = format!("{}/{}", session.url, words.path);
    let link = |page: usize| format!("{address}?pagina={page}");
    render(&StaffShelfList {
        t,
        title: t.get(words.title),
        hint: t.get(words.hint),
        status,
        when: t.get(words.when),
        lines,
        csv: format!("{address}?formato=csv"),
        previous: (page > 1).then(|| link(page - 1)),
        next: (page < pages).then(|| link(page + 1)),
        session,
    })
}

/// The address of an Item, by its barcode.
fn item_url(barcode: &str) -> String {
    let barcode = url_encode(barcode);
    format!("/equipe/circulacao/exemplar?codigo={barcode}")
}

/// The checkin of a book on loan, for who may operate it.
fn checkin(session: &ActiveSession, barcode: &str, on_loan: bool) -> Option<String> {
    let barcode = url_encode(barcode);
    (on_loan && session.identity.can(Permission::OperateDesk))
        .then(|| format!("/equipe/circulacao/devolucao?codigo={barcode}"))
}

/// Item 27: what is known about a book nobody read.
fn missing_line(
    t: &I18n,
    session: &ActiveSession,
    names: &[StatusName],
    book: ShelfMissing,
) -> ShelfListLine {
    let barcode = book.barcode.unwrap_or_default();
    let mut text = vec![t.get(if barcode.is_empty() {
        "inventory-problem-no-barcode"
    } else {
        "inventory-problem-not-scanned"
    })];
    text.extend(book.on_loan.then(|| t.get("shelf-is-on-loan")));
    text.extend(book.waiting.then(|| t.get("inventory-problem-set-aside")));
    text.extend(
        book.statuses
            .into_iter()
            .map(|(kind, number)| crate::item_status::label(t, names, kind, number)),
    );
    ShelfListLine {
        url: (!barcode.is_empty()).then(|| item_url(&barcode)),
        checkin: checkin(session, &barcode, book.on_loan && !barcode.is_empty()),
        barcode,
        title: book.title,
        call_number: book.call_number.unwrap_or_default(),
        text: text.join(", "),
        when: book.last_seen.unwrap_or_default(),
    }
}

/// `GET /equipe/acervo/inventario/estante/{id}/faltantes` (item 27).
async fn missing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, sessions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (_, offset, limit) = asked.part();
    let statuses = state.item_statuses.clone();
    let today = crate::patrons::today(&state);
    let read = tokio::task::spawn_blocking(move || {
        let names = statuses.and_then(|desk| desk.status_names().ok());
        let list = sessions.shelf_missing((ShelfSessionId(id), today), offset, limit);
        list.map(|list| (list, names.unwrap_or_default()))
    });
    let (list, names) = match read.await {
        Ok(Ok((Some(list), names))) => (list, names),
        Ok(Ok((None, _))) => return StatusCode::NOT_FOUND.into_response(),
        _ => return unavailable(),
    };
    let t = &state.inner.i18n;
    let lines = list
        .lines
        .into_iter()
        .map(|book| missing_line(t, &session, &names, book))
        .collect();
    let words = ListWords {
        title: "shelf-missing",
        hint: "shelf-missing-hint",
        total: "shelf-missing-total",
        when: "shelf-last-seen",
        path: "faltantes",
    };
    list_answer(&state, &words, &asked, (&list.session, list.total), lines)
}

/// `GET /equipe/acervo/inventario/estante/{id}/atencao` (item 28).
async fn attention(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, sessions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (_, offset, limit) = asked.part();
    let list = move || sessions.shelf_attention(ShelfSessionId(id), offset, limit);
    let list = match tokio::task::spawn_blocking(list).await {
        Ok(Ok(Some(list))) => list,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return unavailable(),
    };
    let lines = list
        .lines
        .into_iter()
        .map(|ShelfAttention { reading, by }| {
            let shown = line(&state, &reading);
            let on_loan = reading.problems.contains(&InventoryProblem::CheckedOut);
            ShelfListLine {
                url: reading.found.is_some().then(|| item_url(&shown.barcode)),
                checkin: checkin(&session, &shown.barcode, on_loan),
                barcode: shown.barcode,
                title: shown.title,
                call_number: shown.call_number,
                text: shown.text,
                when: stamp(&state, "shelf-read-at", &reading.at, by.as_deref()),
            }
        })
        .collect();
    let words = ListWords {
        title: "shelf-attention",
        hint: "shelf-attention-hint",
        total: "shelf-attention-total",
        when: "shelf-when-read",
        path: "atencao",
    };
    list_answer(&state, &words, &asked, (&list.session, list.total), lines)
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
        desk: crate::active_branch::active(&state, &session).await,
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
