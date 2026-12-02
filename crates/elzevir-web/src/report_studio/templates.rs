// SPDX-License-Identifier: GPL-3.0-or-later
//! Editable starting definitions for inventory reports.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::staff::Permission;
use serde::Deserialize;

use super::{Input, access, screen};
use crate::{AppState, render};

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum InventoryTemplate {
    OwningBranch,
    Withdrawn,
}

#[derive(Deserialize)]
pub(super) struct TemplateQuery {
    template: InventoryTemplate,
    branch: Option<i64>,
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
        InventoryTemplate::OwningBranch => {
            let Some(branch) = query.branch.filter(|id| *id > 0) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            Input {
                name: t.get("studio-template-owning"),
                definition: r#"{"version":1,"columns":["item_id","instance_id","home_branch_id","holding_branch_id","withdrawn"],"filter":{"equal":"home_branch_id"}}"#.into(),
                value: branch,
                ..Input::default()
            }
        }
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
