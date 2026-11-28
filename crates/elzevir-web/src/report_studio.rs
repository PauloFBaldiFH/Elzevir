// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff-only preview of the bounded inventory projection.

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::studio::{Definition, PreviewError};
use elzevir_app::staff::{Permission, StaffAccount};
use elzevir_web_templates::{ReportStudio, StudioResult};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const DEFAULT_SQL: &str = "SELECT home_branch_id, count(*) FROM inventory_v1 WHERE withdrawn = :value GROUP BY home_branch_id ORDER BY home_branch_id";
const DEFAULT_BLOCKS: &str = r#"{"version":1,"columns":["item_id","instance_id","home_branch_id"],"filter":{"equal":"withdrawn"}}"#;

#[derive(Deserialize)]
#[serde(default)]
pub(crate) struct Input {
    csrf: String,
    mode: String,
    definition: String,
    sql: String,
    value: i64,
    format: String,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            csrf: String::new(),
            mode: "blocks".into(),
            definition: DEFAULT_BLOCKS.into(),
            sql: DEFAULT_SQL.into(),
            value: 0,
            format: "html".into(),
        }
    }
}

async fn access(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, StaffAccount), Box<Response>> {
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/login").into_response()))?;
    let directory = state.inner.staff.clone();
    let login = session.identity.login.clone();
    let account = tokio::task::spawn_blocking(move || directory.by_login(&login))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()))?
        .filter(|a| {
            a.id == session.identity.id
                && a.permissions.contains(&Permission::StaffInterface)
                && a.permissions.contains(&Permission::ReportStudio)
        })
        .ok_or_else(|| Box::new(StatusCode::FORBIDDEN.into_response()))?;
    Ok((session, account))
}

fn screen<'a>(
    state: &'a AppState,
    session: &'a ActiveSession,
    account: &StaffAccount,
    input: &'a Input,
) -> ReportStudio<'a> {
    ReportStudio {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        can_sql: account.permissions.contains(&Permission::ReportSql),
        can_export: account.permissions.contains(&Permission::ReportExport),
        definition: &input.definition,
        sql: &input.sql,
        mode: &input.mode,
        value: input.value,
        message: None,
        generated: None,
        result: None,
    }
}

pub(crate) async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match access(&state, &headers).await {
        Ok((session, account)) => render(&screen(&state, &session, &account, &Input::default())),
        Err(response) => *response,
    }
}

pub(crate) async fn run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(input): Form<Input>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    let mut page = screen(&state, &session, &account, &input);
    if !tokens_match(&session.csrf, &input.csrf)
        || (input.mode == "sql" && !page.can_sql)
        || (input.format != "html" && !page.can_export)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let generated;
    let sql = match input.mode.as_str() {
        "sql" => input.sql.as_str(),
        "blocks" => {
            let definition = serde_json::from_str::<Definition>(&input.definition);
            let Some(query) = definition.ok().and_then(|d| d.sql()) else {
                page.message = Some("studio-invalid-blocks");
                return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
            };
            generated = query;
            page.generated = Some(&generated);
            &generated
        }
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(slot) = state.inner.report_slots.clone().try_acquire_owned() else {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    };
    let query = sql.to_owned();
    let value = input.value;
    let preview = tokio::task::spawn_blocking(move || {
        let _slot = slot;
        reader.inventory_preview(&query, value)
    })
    .await;
    let result = match preview {
        Ok(Ok(result)) => result,
        Ok(Err(PreviewError::Refused)) => {
            page.message = Some("studio-invalid-query");
            return (StatusCode::UNPROCESSABLE_ENTITY, render(&page)).into_response();
        }
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    if input.format != "html" {
        return super::report_download::download(&input.format, &result);
    }
    page.result = Some(StudioResult {
        columns: result.columns,
        rows: result
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(|c| c.map(|v| v.to_string())).collect())
            .collect(),
        sampled: result.sampled,
        partial_source: result.partial_source,
        partial_result: result.partial_result,
    });
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}
