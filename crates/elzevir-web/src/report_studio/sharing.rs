// SPDX-License-Identifier: GPL-3.0-or-later
//! Grants apply to one definition, never to an owner's query results.
use std::sync::Arc;

use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::studio::{LibraryChange, PreviewError};
use elzevir_app::staff::{Permission, StaffId};
use serde::Deserialize;

use super::questions::{self, Saved};
use super::{Input, access, start};
use crate::{AppState, security::tokens_match};

#[derive(Deserialize)]
pub(super) struct Change {
    csrf: String,
    revision: i64,
    login: Option<String>,
    revoke: Option<i64>,
}

pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Change>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let denied = || {
        (
            StatusCode::NOT_FOUND,
            state.inner.i18n.get("studio-share-error"),
        )
            .into_response()
    };
    let (recipient, grant) = match (form.login, form.revoke) {
        (Some(login), None) => {
            if !account.permissions.contains(&Permission::ReportExport) {
                return StatusCode::FORBIDDEN.into_response();
            }
            let directory = Arc::clone(&state.inner.staff);
            match tokio::task::spawn_blocking(move || directory.by_login(login.trim())).await {
                Ok(Ok(Some(target))) => (target.id, true),
                Ok(Ok(None)) => return denied(),
                _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
        }
        (None, Some(target)) => (StaffId(target), false),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let action = LibraryChange::Share {
        revision: form.revision,
        recipient,
        grant,
    };
    match tokio::task::spawn_blocking(move || reader.change_library(account.id, id, action)).await {
        Ok(Ok(())) => Redirect::to(&format!(
            "/equipe/relatorios/estudio/{id}/historico#sharing"
        ))
        .into_response(),
        Ok(Err(PreviewError::Refused)) => denied(),
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct Opening {
    /// To start a report of one's own from it, in place of running it.
    #[serde(default)]
    copy: bool,
}

pub(super) async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, revision)): Path<(i64, i64)>,
    Query(opening): Query<Opening>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let draft =
        match tokio::task::spawn_blocking(move || reader.received_draft(account.id, id, revision))
            .await
        {
            Ok(Ok(Some(draft))) => draft,
            Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
            _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
    if !opening.copy && questions::runs_here(&draft) {
        return questions::ask(State(state), headers, Saved::Received(id, revision)).await;
    }
    start(&state, &session, &account, &Input::from(draft), None).await
}
