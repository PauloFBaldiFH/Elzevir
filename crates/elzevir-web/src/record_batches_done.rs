// SPDX-License-Identifier: GPL-3.0-or-later
//! The batches of records already made: what one did, undoing it, and the list of them
//! (docs/specs/catalog/record-batches.md, items 31 and 34 to 41).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::catalog::{CatalogReadError, CatalogRefusal};
use elzevir_app::editing::EditFailed;
use elzevir_app::record_batches::{
    BATCH_PAGE, BatchUndoing, LeftRecord, RecordBatchLine, RecordBatchReader, RecordBatchView,
    undo_all,
};
use elzevir_app::staff::Permission;
use elzevir_domain::bin_period::BinPeriod;
use elzevir_domain::catalog::BatchId;
use elzevir_web_templates::{
    I18n, RecordBatchLeft, RecordBatchListed, RecordBatchResult, RecordBatchUndo, RecordBatches,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::editing::family_page;
use crate::record_batch_words::said;
use crate::record_batches::{PAGE, changes, unavailable};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of the batches.
const LIST: &str = "/equipe/acervo/registros/lotes";

/// The list of the batches, for a session that may open it.
pub(crate) fn list_for(state: &AppState, session: &ActiveSession) -> Option<&'static str> {
    changes(state, session).then_some(LIST)
}

/// The addresses of the batches already made.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/registros/lotes", get(list))
        .route("/equipe/acervo/registros/lote/{number}", get(result))
        .route(
            "/equipe/acervo/registros/lote/{number}/desfazer",
            get(ask_undoing).post(undo),
        )
}

/// The session and the reader, for who changes many records.
pub(crate) fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn RecordBatchReader>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !changes(state, &session) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])));
    }
    let reader = state.batches.records.clone();
    let reader = reader.ok_or_else(|| Box::new(unavailable()))?;
    Ok((session, reader))
}

/// Reads what a page shows away from the async threads.
pub(crate) async fn read<T: Send + 'static>(
    reader: Arc<dyn RecordBatchReader>,
    what: impl FnOnce(&dyn RecordBatchReader) -> Result<T, CatalogReadError> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(move || what(&*reader)).await {
        Ok(Ok(found)) => Ok(found),
        _ => Err(unavailable()),
    }
}

pub(crate) fn counted(t: &I18n, key: &str, number: usize) -> String {
    t.get_numbers(key, &[("count", number as u64)])
}

/// A count worth a line: none for zero.
fn some(t: &I18n, key: &str, number: usize) -> Option<String> {
    (number > 0).then(|| counted(t, key, number))
}

/// "By ana, on 23/12/2026 14:05".
pub(crate) fn who(state: &AppState, key: &str, login: &str, at: Timestamp) -> String {
    let t = &state.inner.i18n;
    let zone = state.inner.config.time_zone.clone();
    let when = crate::return_when::moment(t, at.to_zoned(zone).datetime());
    t.get_texts(key, &[("who", login), ("when", &when)])
}

fn title(t: &I18n, batch: BatchId) -> String {
    t.get_with("record-batch-result", "number", &batch.0.to_string())
}

/// The records left, each with its reason.
fn rows(t: &I18n, left: &[LeftRecord]) -> Vec<RecordBatchLeft> {
    left.iter()
        .map(|left| RecordBatchLeft {
            href: left.family.map(family_page),
            title: left.title.clone().unwrap_or_else(|| {
                t.get_with("record-batch-number", "number", &left.block.id.to_string())
            }),
            why: t.get(&format!(
                "record-batch-why-{}",
                left.obstacle.name().replace('_', "-")
            )),
        })
        .collect()
}

/// Since when a batch can no longer be undone, or for how long the bin keeps what that takes
/// (items 48 and 50).
async fn kept_for(state: &AppState, view: &RecordBatchView) -> Option<String> {
    let t = &state.inner.i18n;
    if view.undone.is_some() {
        return None;
    }
    if let Some(at) = view.emptied {
        let zone = state.inner.config.time_zone.clone();
        let when = crate::return_when::moment(t, at.to_zoned(zone).datetime());
        return Some(t.get_with("record-batch-emptied", "when", &when));
    }
    if view.kept == 0 {
        return None;
    }
    let period = crate::bin_period::in_force(state)
        .await?
        .bin_period_in_force();
    (period != BinPeriod::ForEver).then(|| {
        let value = crate::bin_period::period_text(t, period);
        t.get_with("record-batch-kept", "value", &value)
    })
}

/// `GET /equipe/acervo/registros/lote/{number}`: what a batch did, and its undoing (items 31
/// and 40).
async fn result(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (_, reader) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let view = match read(reader, move |reader| reader.record_batch(BatchId(number))).await {
        Ok(Some(view)) => view,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let right = view
        .asked
        .saturating_sub(view.changed)
        .saturating_sub(view.left.len());
    let ended = view.finished.is_some();
    let kept = kept_for(&state, &view).await;
    render(&RecordBatchResult {
        t,
        title: title(t, view.batch),
        who: who(&state, "record-batch-who", &view.author, view.started),
        said: said(t, &view.change),
        asked: counted(t, "record-batch-asked", view.asked),
        changed: counted(t, "record-batch-changed", view.changed),
        // Of a batch that stopped, the rest was never reached.
        right: some(t, "record-batch-was-right", right).filter(|_| ended),
        stopped: (!ended).then(|| counted(t, "record-batch-midway", right)),
        left: rows(t, &view.left),
        undone: view
            .undone
            .as_ref()
            .map(|(at, login)| who(&state, "record-batch-undone-who", login, *at)),
        back: (view.undone.is_some() || view.back > 0)
            .then(|| counted(t, "record-batch-back", view.back)),
        undo_url: (view.undone.is_none() && view.kept > 0)
            .then(|| format!("{PAGE}/{number}/desfazer")),
        kept,
        stayed: rows(t, &view.stayed),
        partly: rows(t, &view.partly),
    })
}

/// `GET /equipe/acervo/registros/lote/{number}/desfazer`: what undoing would do, with nothing
/// written (item 38).
async fn ask_undoing(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, reader) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    undoing_page(&state, &session, reader, BatchId(number), None).await
}

async fn undoing_page(
    state: &AppState,
    session: &ActiveSession,
    reader: Arc<dyn RecordBatchReader>,
    batch: BatchId,
    problem: Option<String>,
) -> Response {
    let found = read(reader, move |reader| {
        let Some(view) = reader.record_batch(batch)? else {
            return Ok(None);
        };
        let undoing = if view.undone.is_none() {
            reader.undoing(batch)?
        } else {
            BatchUndoing::default()
        };
        Ok(Some((view, undoing)))
    });
    let (view, undoing): (RecordBatchView, BatchUndoing) = match found.await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let url = format!("{PAGE}/{}", batch.0);
    if view.undone.is_some() {
        // Its page says who undid it and when.
        return Redirect::to(&url).into_response();
    }
    let t = &state.inner.i18n;
    let stopped = problem.is_some();
    let mut page = render(&RecordBatchUndo {
        t,
        csrf: &session.csrf,
        title: t.get_with("record-batch-undo-title", "number", &batch.0.to_string()),
        said: said(t, &view.change),
        who: who(state, "record-batch-who", &view.author, view.started),
        problem,
        back: some(t, "record-batch-goes-back", undoing.back),
        button: some(t, "record-batch-undo-do", undoing.back),
        endpoint: format!("{url}/desfazer"),
        batch_url: url,
        left: rows(t, &undoing.left),
    });
    if stopped && page.status() == StatusCode::OK {
        *page.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    }
    page
}

/// The button of the page.
#[derive(Debug, Deserialize)]
struct UndoForm {
    #[serde(default)]
    csrf: String,
}

/// `POST /equipe/acervo/registros/lote/{number}/desfazer` (items 34 to 37).
async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(form): Form<UndoForm>,
) -> Response {
    let (session, reader) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let batch = BatchId(number);
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let undone =
        tokio::task::spawn_blocking(move || undo_all(&*editor, actor, batch, Timestamp::now()))
            .await;
    // One that someone undid meanwhile, or that has nothing kept: its page says so.
    if let Ok(Ok(_) | Err(EditFailed::Refused(CatalogRefusal::Batch(_)))) = undone {
        return Redirect::to(&format!("{PAGE}/{number}")).into_response();
    }
    let problem = state.inner.i18n.get("record-batch-undo-stopped");
    undoing_page(&state, &session, reader, batch, Some(problem)).await
}

/// The page asked for, from 1.
#[derive(Debug, Deserialize)]
struct PageQuery {
    pagina: Option<usize>,
}

/// `GET /equipe/acervo/registros/lotes` (item 41).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let (_, reader) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = query.pagina.unwrap_or(1).max(1);
    let (lines, total) = match read(reader, move |reader| reader.record_batches(page)).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let to = |page: usize| format!("{LIST}?pagina={page}");
    let t = &state.inner.i18n;
    render(&RecordBatches {
        t,
        summary: counted(t, "record-batches-found", total),
        rows: lines.iter().map(|line| listed(&state, line)).collect(),
        previous_url: (page > 1).then(|| to(page - 1)),
        next_url: (page < total.div_ceil(BATCH_PAGE)).then(|| to(page + 1)),
    })
}

fn listed(state: &AppState, line: &RecordBatchLine) -> RecordBatchListed {
    let t = &state.inner.i18n;
    let key = match (line.undone, line.finished) {
        (true, _) => "record-batch-state-undone",
        (false, true) => "record-batch-state-done",
        (false, false) => "record-batch-state-stopped",
    };
    RecordBatchListed {
        href: format!("{PAGE}/{}", line.batch.0),
        number: line.batch.0,
        said: said(t, &line.change),
        who: who(state, "record-batch-who", &line.author, line.started),
        state: t.get_numbers(
            key,
            &[
                ("changed", line.changed as u64),
                ("asked", line.asked as u64),
            ],
        ),
    }
}
