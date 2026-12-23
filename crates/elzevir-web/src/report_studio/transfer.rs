// SPDX-License-Identifier: GPL-3.0-or-later
//! Versioned report definitions for transfer between staff libraries.

use std::sync::Arc;

use super::questions::Saved;
use super::{HistoryQuery, Input, access, screen};
use crate::{AppState, render};
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::reports::studio::{Definition, Draft, PreviewError};
use elzevir_app::reports::{ReportReader, definition};
use elzevir_app::staff::{Permission, StaffId};
use serde::{Deserialize, Serialize};

const MAX_FILE: usize = 32 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReportFile {
    version: u8,
    name: String,
    definition: Body,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Body {
    Blocks(Blocks),
    Sql(String),
}

/// Neither format accepts the text of the other.
#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum Blocks {
    Version2(Box<definition::Definition>),
    Version1(Definition),
}

pub(super) async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<HistoryQuery>,
) -> Response {
    let (_, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !account.permissions.contains(&Permission::ReportExport) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let sql = account.permissions.contains(&Permission::ReportSql);
    let loaded =
        tokio::task::spawn_blocking(move || reader.history(account.id, id, query.revision, sql))
            .await;
    let draft = match loaded {
        Ok(Ok(Some(history))) => history.selected,
        Ok(Ok(None)) => return StatusCode::NOT_FOUND.into_response(),
        _ => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let definition = match draft.mode.as_str() {
        "sql" => Body::Sql(draft.body),
        "blocks" => match serde_json::from_str(&draft.body) {
            Ok(blocks) => Body::Blocks(blocks),
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
        _ => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };
    let file = ReportFile {
        version: 1,
        name: draft.name,
        definition,
    };
    (
        [
            (header::CACHE_CONTROL, "no-store"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"report-definition.json\"",
            ),
        ],
        axum::Json(file),
    )
        .into_response()
}

async fn read_file(form: &mut Multipart) -> Result<ReportFile, StatusCode> {
    let field = form
        .next_field()
        .await
        .map_err(|e| e.status())?
        .ok_or(StatusCode::BAD_REQUEST)?;
    if field.name() != Some("file") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let bytes = field.bytes().await.map_err(|e| e.status())?;
    if bytes.len() > MAX_FILE {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    if form.next_field().await.map_err(|e| e.status())?.is_some() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let file: ReportFile =
        serde_json::from_slice(&bytes).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
    if file.version != 1 || file.name.trim().is_empty() || file.name.chars().count() > 100 {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    Ok(file)
}

/// Saves a definition of version 2 as a new report of the operator, and says where it runs.
/// A conflict is a title the library has already, or a full library.
pub(super) async fn keep(
    reader: Arc<dyn ReportReader>,
    operator: StaffId,
    name: String,
    body: String,
) -> Result<String, StatusCode> {
    let draft = Draft {
        id: 0,
        name,
        revision: 0,
        mode: "blocks".into(),
        body,
    };
    match tokio::task::spawn_blocking(move || reader.save_draft(operator, draft)).await {
        Ok(Ok(id)) => Ok(Saved::Own(id).address()),
        Ok(Err(PreviewError::Refused | PreviewError::Told(_))) => Err(StatusCode::CONFLICT),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

pub(super) async fn import(
    State(state): State<AppState>,
    headers: HeaderMap,
    mut form: Multipart,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if !crate::importing::upload_token(&mut form, &session.csrf).await {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(reader) = state.reports.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let refused = |status: StatusCode, why: &'static str| {
        let blank = Input::default();
        let mut page = screen(&state, &session, &account, &blank);
        page.message = Some(why);
        (status, [(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
    };
    let invalid = |status| refused(status, "studio-import-invalid");
    let file = match read_file(&mut form).await {
        Ok(file) => file,
        Err(status) => return invalid(status),
    };
    let mut input = Input {
        name: file.name,
        ..Input::default()
    };
    match file.definition {
        // The editor cannot show it, so it goes to the library and opens from there.
        Body::Blocks(Blocks::Version2(report)) => {
            let Ok(body) = serde_json::to_string(&report) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            if definition::Definition::read(&body).is_err() {
                return invalid(StatusCode::UNPROCESSABLE_ENTITY);
            }
            return match keep(reader, account.id, input.name, body).await {
                Ok(address) => Redirect::to(&address).into_response(),
                Err(StatusCode::CONFLICT) => {
                    refused(StatusCode::CONFLICT, "studio-import-not-saved")
                }
                Err(status) => status.into_response(),
            };
        }
        Body::Blocks(Blocks::Version1(blocks)) => {
            if blocks.branch_sql().is_some() {
                if let Err(status) = super::circulation_access(&state, &account).await {
                    return status.into_response();
                }
            } else if blocks.sql().is_none() && blocks.fund_sql().is_none() {
                return invalid(StatusCode::UNPROCESSABLE_ENTITY);
            }
            let Ok(body) = serde_json::to_string(&blocks) else {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            };
            input.definition = body;
        }
        Body::Sql(sql) => {
            if !account.permissions.contains(&Permission::ReportSql) {
                return StatusCode::FORBIDDEN.into_response();
            }
            let Ok(slot) = Arc::clone(&state.inner.report_slots).try_acquire_owned() else {
                return StatusCode::TOO_MANY_REQUESTS.into_response();
            };
            match tokio::task::spawn_blocking(move || {
                let _slot = slot;
                reader.accepts_inventory_sql(&sql).then_some(sql)
            })
            .await
            {
                Ok(Some(sql)) => input.sql = sql,
                Ok(None) => return invalid(StatusCode::UNPROCESSABLE_ENTITY),
                Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
            }
            input.mode = "sql".into();
        }
    }
    let page = match super::editor(&state, &session, &account, &input).await {
        Ok(page) => page,
        Err(status) => return status.into_response(),
    };
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}
