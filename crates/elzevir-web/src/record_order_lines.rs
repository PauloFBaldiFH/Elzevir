// SPDX-License-Identifier: GPL-3.0-or-later
//! The order lines of an Instance block: the count on the catalog screen and the dialog
//! it opens (docs/specs/acquisitions/orders.md, item 24; Koha: the acquisition details of
//! `catalogue/detail.pl`).

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{FamilyLine, InstanceOrdersDialog};

use crate::baskets::orders;
use crate::order_line_search::row;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Whether the operator sees the record's lines: only staff who work with baskets, since
/// each line links its basket (item 4).
pub(crate) fn sees_lines(state: &AppState, session: &ActiveSession) -> bool {
    state.order_lines.is_some() && orders(session)
}

/// How many lines buy each of `instances`, when `sees` says the operator may see them;
/// none when the lines cannot be read, so the page still draws.
pub(crate) fn page_counts(
    state: &AppState,
    sees: bool,
    instances: &[InstanceId],
) -> BTreeMap<InstanceId, usize> {
    let Some(lines) = state.order_lines.as_ref().filter(|_| sees) else {
        return BTreeMap::new();
    };
    // Unreadable lines leave the blocks without their count, as unreadable subscriptions
    // leave them without theirs.
    lines.record_line_counts(instances).unwrap_or_default()
}

/// `line` with each Instance's count of order lines.
pub(crate) fn with_counts(
    mut line: FamilyLine,
    counts: &BTreeMap<InstanceId, usize>,
) -> FamilyLine {
    for instance in line
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
    {
        instance.orders = counts
            .get(&InstanceId(instance.id))
            .copied()
            .unwrap_or_default();
    }
    line
}

/// `GET /equipe/acervo/instancia/{id}/pedidos`: the dialog of the lines that buy the
/// record, cancelled ones too, by vendor (item 24).
pub(crate) async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(lines) = state.order_lines.clone() else {
        return (StatusCode::NOT_FOUND, "no order lines").into_response();
    };
    if !orders(&session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let found = tokio::task::spawn_blocking(move || lines.record_lines(InstanceId(id))).await;
    let Ok(Ok(found)) = found else {
        return (StatusCode::SERVICE_UNAVAILABLE, "order lines unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let title = found
        .first()
        .map(|line| line.title.clone())
        .unwrap_or_default();
    render(&InstanceOrdersDialog {
        t,
        title,
        rows: found.into_iter().map(|line| row(t, line)).collect(),
    })
}
