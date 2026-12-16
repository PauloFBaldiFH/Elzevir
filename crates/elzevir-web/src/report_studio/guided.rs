// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff-initiated preparation of a branch comparison. Execution stays in Studio.

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::guided::interpret;
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_web_templates::GuidedReport;
use serde::Deserialize;

use super::{Input, access, circulation_access, screen};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render, staff::current_session};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    csrf: String,
    text: String,
}

pub(super) fn allowed(session: &ActiveSession, account: &StaffAccount) -> bool {
    account.active
        && session.identity.login == account.login
        && [
            Permission::StaffInterface,
            Permission::ReportStudio,
            Permission::Circulation,
        ]
        .into_iter()
        .all(|right| session.identity.can(right) && account.permissions.contains(&right))
}

pub(super) async fn page(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        prepare(&state, &headers, None).await,
    )
}

pub(super) async fn propose(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Form<Request>, axum::extract::rejection::FormRejection>,
) -> impl IntoResponse {
    // Deserialization errors can contain arbitrary submitted field names.
    let response = match form {
        Ok(Form(request)) => prepare(&state, &headers, Some(request)).await,
        Err(error) => error.status().into_response(),
    };
    ([(header::CACHE_CONTROL, "no-store")], response)
}

async fn prepare(state: &AppState, headers: &HeaderMap, request: Option<Request>) -> Response {
    let (session, account) = match access(state, headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !allowed(&session, &account)
        || request
            .as_ref()
            .is_some_and(|r| !tokens_match(&session.csrf, &r.csrf))
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Err(status) = circulation_access(state, &account).await {
        return status.into_response();
    }
    if !current_session(state, headers).is_some_and(|live| {
        live.identity == session.identity && tokens_match(&live.csrf, &session.csrf)
    }) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let form = |refused| {
        render(&GuidedReport {
            t,
            csrf: &session.csrf,
            refused,
        })
    };
    let Some(request) = request else {
        return form(false).into_response();
    };
    let Some(plan) = interpret(&request.text) else {
        return (StatusCode::UNPROCESSABLE_ENTITY, form(true)).into_response();
    };
    let Ok(definition) = serde_json::to_string(&plan.blocks) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let input = Input {
        definition,
        from: plan.period.from.to_string(),
        to: Some(plan.period.to.to_string()),
        name: t.get("studio-circulation-compare"),
        sql: String::new(),
        ..Input::default()
    };
    render(&screen(state, &session, &account, &input)).into_response()
}
