// SPDX-License-Identifier: GPL-3.0-or-later
//! Every operator's staged batches, and their audited removal, for staff with the source
//! inventory permission (import-recipe.md, step 4m, point 10).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::import::batches::{BatchCommand, BatchReply, BatchState, LibraryBatch};
use elzevir_web_templates::{I18n, ImportView, LibraryBatchRow};
use serde::Deserialize;

use super::{AppState, ImportSession, batch_link, tokens_match};

/// Address of the library-wide list.
pub(super) const LIST: &str = "/equipe/acervo/importar/todos";

/// The list. Without the permission it answers as for an unknown page, so it does not
/// reveal that other operators have batches.
pub(super) async fn list(State(state): State<AppState>, session: ImportSession) -> Response {
    if !session.can_inventory_sources() {
        return StatusCode::NOT_FOUND.into_response();
    }
    match session.run(BatchCommand::Library).await {
        Ok(BatchReply::Library(batches)) => {
            let t = session.translations(&state);
            let rows = batches.into_iter().map(|b| row(&state, t, b)).collect();
            session.page(
                &state,
                ImportView::Library(rows),
                StatusCode::OK,
                None,
                None,
            )
        }
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

/// The removal form: the revision the list showed, so a batch worked on since is kept.
#[derive(Deserialize)]
pub(super) struct Cancel {
    csrf: String,
    revision: u64,
}

/// Removes another operator's batch; the writer records who removed whose batch.
pub(super) async fn cancel(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Cancel>,
) -> Response {
    if !session.can_inventory_sources() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !tokens_match(&session.active.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match session
        .run(BatchCommand::LibraryCancel(id, form.revision))
        .await
    {
        Ok(_) => Redirect::to(LIST).into_response(),
        Err(error) => session.failure(&state, error),
    }
}

fn row(state: &AppState, t: &I18n, batch: LibraryBatch) -> LibraryBatchRow {
    let removable = batch.batch.state != BatchState::Confirming;
    let revision = batch.batch.revision;
    let link = batch_link(state, t, batch.batch);
    LibraryBatchRow {
        id: link.id,
        revision,
        owner: batch.login.unwrap_or_else(|| t.get("import-library-gone")),
        label: link.label,
        size: crate::opac::size_text(t, batch.bytes),
        activity: batch
            .activity
            .map(|at| crate::label_batches::moment(state, t, &at.to_string())),
        removal: link.removal,
        removable,
    }
}
