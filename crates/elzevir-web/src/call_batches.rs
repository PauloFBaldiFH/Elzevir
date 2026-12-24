// SPDX-License-Identifier: GPL-3.0-or-later
//! The batches that changed many call numbers: their list, one batch and its undoing
//! (docs/specs/catalog/call-number.md, section 45).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::call_batches::{
    CallBatchItem, CallBatchRefusal, CallBatchRow, CallBatches, CallObstacle, ItemFate, undo_all,
};
use elzevir_app::catalog::{CatalogReadError, CatalogRefusal};
use elzevir_app::editing::EditFailed;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BatchId;
use elzevir_web_templates::{
    CallBatchItemRow, CallBatchLine, I18n, Notice, StaffCallBatch, StaffCallBatches,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::item_batches::{MAX_READING_BODY, number, session_of};
use crate::patron_batches::{about, around};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::spine_labels::{left_by, of_batch};
use crate::{AppState, render};

/// The list of the batches; the page of one is under it.
pub(crate) const LIST: &str = "/equipe/acervo/exemplares/numeros";

/// What the page of a batch says was just done: it was applied, undone, or stopped midway.
pub(crate) const DONE: u8 = 1;
const UNDONE: u8 = 2;
pub(crate) const STOPPED: u8 = 3;

/// The routes of the review and of the batches.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/exemplares/numeros", get(list))
        .route("/equipe/acervo/exemplares/numeros/{id}", get(batch))
        .route(
            "/equipe/acervo/exemplares/numeros/{id}/desfazer",
            post(undo),
        )
        .route(
            "/equipe/acervo/exemplares/numeros/revisao",
            post(crate::items::review).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
}

/// Query string of the pages.
#[derive(Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The page, from 1.
    pagina: Option<usize>,
    /// [`DONE`], [`UNDONE`] or [`STOPPED`].
    feito: Option<u8>,
}

type Opened = (ActiveSession, Arc<dyn CallBatches>);

fn opened(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let session = session_of(state, headers)?;
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    match state.batches.call_numbers.clone() {
        Some(batches) => Ok((session, batches)),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// Reads the store away from the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CatalogReadError> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(done)) => Ok(done),
        _ => Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()),
    }
}

/// `GET /equipe/acervo/exemplares/numeros`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let (_, batches) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = query.pagina.unwrap_or(1).max(1);
    let (rows, total) = match blocking(move || batches.call_batches(page)).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (previous_url, next_url) = around(LIST, page, total);
    render(&StaffCallBatches {
        t,
        summary: t.get_numbers("call-batches-found", &[("count", number(total))]),
        rows: rows.iter().map(|row| line(&state, row)).collect(),
        previous_url,
        next_url,
    })
}

fn line(state: &AppState, row: &CallBatchRow) -> CallBatchLine {
    let key = match (row.undone.is_some(), row.finished) {
        (true, _) => "call-batch-state-undone",
        (false, true) => "call-batch-state-done",
        (false, false) => "call-batch-state-stopped",
    };
    let counts = [
        ("changed", number(row.changed)),
        ("asked", number(row.asked)),
    ];
    CallBatchLine {
        id: row.id.0,
        about: about(state, row.started_at, row.author.as_ref()),
        state: state.inner.i18n.get_numbers(key, &counts),
    }
}

/// `GET /equipe/acervo/exemplares/numeros/{id}`.
async fn batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let said = match query.feito {
        Some(DONE) => Some("call-batch-done"),
        Some(UNDONE) => Some("call-batch-undone-now"),
        Some(STOPPED) => Some("call-batch-stopped"),
        _ => None,
    };
    let notice = said.map(|key| Notice {
        refused: query.feito == Some(STOPPED),
        text: state.inner.i18n.get(key),
    });
    let page = query.pagina.unwrap_or(1).max(1);
    batch_page(&state, opened, id, page, notice, StatusCode::OK).await
}

async fn batch_page(
    state: &AppState,
    (session, batches): Opened,
    id: i64,
    page: usize,
    notice: Option<Notice>,
    status: StatusCode,
) -> Response {
    let read = move || {
        let labels = left_by(&*batches, BatchId(id));
        let batch = batches.call_batch(BatchId(id), page)?;
        Ok(batch.map(|batch| (batch, labels)))
    };
    let (found, labels) = match blocking(read).await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (previous_url, next_url) = around(&format!("{LIST}/{id}"), page, found.total);
    let some = |key: &str, count: usize| {
        (count > 0).then(|| t.get_numbers(key, &[("count", number(count))]))
    };
    let undone = found.batch.undone.as_ref();
    let mut response = render(&StaffCallBatch {
        t,
        csrf: &session.csrf,
        batch: line(state, &found.batch),
        notice,
        undone: undone.map(|(at, who)| {
            t.get_with(
                "call-batch-undone",
                "about",
                &about(state, *at, who.as_ref()),
            )
        }),
        left: some("call-batch-left", found.left),
        stay: some("call-batch-stay", found.stay),
        labels: labels.map(|count| {
            let words = t.get_numbers("call-batch-labels", &[("count", number(count))]);
            (of_batch(id), words)
        }),
        // A batch that wrote nothing has nothing to undo.
        to_undo: number(if undone.is_some() { 0 } else { found.to_undo }),
        rows: found.items.iter().map(|item| row(t, item)).collect(),
        previous_url,
        next_url,
        pin: found.batch.rules,
    });
    *response.status_mut() = status;
    response
}

fn row(t: &I18n, item: &CallBatchItem) -> CallBatchItemRow {
    let fate = match &item.fate {
        ItemFate::Changed => t.get("call-fate-changed"),
        ItemFate::KeptSince => t.get("call-fate-kept-since"),
        ItemFate::ChangedSince(Some(now)) => t.get_with("call-fate-changed-since", "number", now),
        ItemFate::ChangedSince(None) => t.get("call-fate-emptied-since"),
        ItemFate::DeletedSince => t.get("call-fate-deleted-since"),
        ItemFate::GivenBack => t.get("call-fate-given-back"),
        ItemFate::LeftAtUndoing => t.get("call-fate-left-at-undoing"),
        ItemFate::Left(obstacle) => t.get(match obstacle {
            CallObstacle::Gone => "call-fate-gone",
            CallObstacle::Kept => "call-fate-kept",
            CallObstacle::ChangedMeanwhile => "call-fate-changed-meanwhile",
            CallObstacle::Taken => "call-fate-taken",
        }),
    };
    let (barcode, title) = match &item.book {
        Some((barcode, title)) => (barcode.clone(), title.clone()),
        None => (None, t.get("call-batch-deleted")),
    };
    CallBatchItemRow {
        barcode: barcode.unwrap_or_else(|| format!("#{}", item.item.0)),
        title,
        before: item.before.clone().unwrap_or_default(),
        after: item.after.clone(),
        fate,
        left: matches!(item.fate, ItemFate::Left(_)),
    }
}

/// The form of the undoing.
#[derive(Deserialize)]
pub(crate) struct UndoForm {
    csrf: String,
}

/// `POST /equipe/acervo/exemplares/numeros/{id}/desfazer`.
async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<UndoForm>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = opened.0.identity.id;
    let run = move || undo_all(&*editor, actor, BatchId(id), Timestamp::now());
    let (key, status) = match tokio::task::spawn_blocking(run).await {
        Ok(Ok(())) => return Redirect::to(&format!("{LIST}/{id}?feito={UNDONE}")).into_response(),
        Ok(Err(EditFailed::Refused(CatalogRefusal::CallNumbers(refusal)))) => match refusal {
            CallBatchRefusal::Unknown(_) => return StatusCode::NOT_FOUND.into_response(),
            // Someone else undid it first.
            _ => ("call-batch-already-undone", StatusCode::CONFLICT),
        },
        _ => ("call-batch-undo-failed", StatusCode::SERVICE_UNAVAILABLE),
    };
    let notice = Notice {
        refused: true,
        text: state.inner.i18n.get(key),
    };
    batch_page(&state, opened, id, 1, Some(notice), status).await
}
