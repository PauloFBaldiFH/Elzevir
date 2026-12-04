// SPDX-License-Identifier: GPL-3.0-or-later
//! Editable starting definitions for inventory reports.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::reports::studio::Field;
use elzevir_app::staff::Permission;
use serde::Deserialize;

use super::{Input, access, screen};
use crate::{AppState, render};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum InventoryTemplate {
    Bibliographic,
    OwningBranch,
    HoldingBranch,
    Withdrawn,
}

#[derive(Deserialize)]
pub(super) struct TemplateQuery {
    template: InventoryTemplate,
    branch: Option<i64>,
}

async fn branches(state: &AppState) -> Result<Vec<(i64, String)>, StatusCode> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    tokio::task::spawn_blocking(move || {
        catalog.codes().map(|codes| {
            codes
                .branches
                .into_iter()
                .map(|b| (b.id.0, b.name))
                .collect()
        })
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

pub(super) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (_, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if state.reports.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let branches = match branches(&state).await {
        Ok(rows) => rows,
        Err(status) => return status.into_response(),
    };
    let page = elzevir_web_templates::ReportTemplates {
        t: &state.inner.i18n,
        branches,
        can_sql: account.permissions.contains(&Permission::ReportSql),
    };
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}

pub(super) async fn open(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TemplateQuery>,
) -> Response {
    let (session, account) = match access(&state, &headers).await {
        Ok(pair) => pair,
        Err(response) => return *response,
    };
    if state.reports.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let t = &state.inner.i18n;
    let input = match query.template {
        kind @ (InventoryTemplate::OwningBranch | InventoryTemplate::HoldingBranch) => {
            let Some(branch) = query.branch.filter(|id| *id > 0) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            match branches(&state).await {
                Ok(rows) if !rows.iter().any(|(id, _)| *id == branch) => {
                    return StatusCode::NOT_FOUND.into_response();
                }
                Err(status) => return status.into_response(),
                Ok(_) => {}
            }
            let (title, field) = if matches!(kind, InventoryTemplate::OwningBranch) {
                ("studio-template-owning", Field::HomeBranchId)
            } else {
                ("studio-template-holding", Field::HoldingBranchId)
            };
            Input {
                name: t.get(title),
                definition: serde_json::json!({
                    "version": 1,
                    "columns": Field::ALL,
                    "filter": {"equal": field}
                })
                .to_string(),
                value: branch,
                ..Input::default()
            }
        }
        InventoryTemplate::Bibliographic => Input {
            name: t.get("studio-template-bibliographic"),
            definition: serde_json::json!({
                "version": 2,
                "columns": [Field::ItemId, Field::InstanceId, Field::WorkId, Field::HubId],
                "filter": null
            })
            .to_string(),
            sql: "SELECT item_id, instance_id, work_id, hub_id FROM inventory_v2 ORDER BY item_id"
                .into(),
            ..Input::default()
        },
        InventoryTemplate::Withdrawn => {
            if !account.permissions.contains(&Permission::ReportSql) {
                return StatusCode::FORBIDDEN.into_response();
            }
            Input {
                name: t.get("studio-template-withdrawn"),
                sql: "SELECT item_id, instance_id, home_branch_id, holding_branch_id FROM inventory_v1 WHERE withdrawn = 1 ORDER BY item_id".into(),
                mode: "sql".into(),
                ..Input::default()
            }
        }
    };
    let page = screen(&state, &session, &account, &input);
    ([(header::CACHE_CONTROL, "no-store")], render(&page)).into_response()
}
