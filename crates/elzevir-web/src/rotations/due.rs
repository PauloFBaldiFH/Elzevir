// SPDX-License-Identifier: GPL-3.0-or-later
//! What a branch sends on a rotation (docs/specs/circulation/rotation.md, items 10 and 11).

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::rotations::{
    DueItem, DueMove, ROTATION_PAGE_SIZE, RotationCommand, RotationError, RotationOutput,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_web_templates::{DueRow, I18n, Notice, RotationDuePage};
use serde::Deserialize;

use super::words::{moves, said, sent};
use super::{PATH, SENDS, failed, item_address, keeps, opened, with};
use crate::cash::{at_branch, counted};
use crate::circulation::now;
use crate::patrons::today;
use crate::security::tokens_match;
use crate::{AppState, render};

/// What the address asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    /// The branch, or empty for the active one.
    biblioteca: String,
    pagina: Option<usize>,
}

/// `GET /equipe/circulacao/rodizio`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    page(&state, &headers, &asked, Vec::new()).await
}

async fn page(
    state: &AppState,
    headers: &HeaderMap,
    asked: &Asked,
    notices: Vec<Notice>,
) -> Response {
    let (session, port) = match opened(state, headers, &SENDS) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let branch = asked.biblioteca.trim().parse().ok().map(BranchId);
    let (branches, at) = match at_branch(state, &session, (branch, Permission::OperateDesk)).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let page = asked.pagina.unwrap_or(1).max(1);
    let offset = (page - 1).saturating_mul(ROTATION_PAGE_SIZE);
    let today = today(state);
    let (rows, total) = match at {
        Some(at) => match with(&port, move |port| port.to_send(at, today, offset)).await {
            Ok(read) => (read.rows, read.total),
            Err(error) => return failed(&error, &SENDS),
        },
        None => (Vec::new(), 0),
    };
    let t = &state.inner.i18n;
    let branch = at.map_or(0, |at| at.0);
    let to = |page: usize| format!("{PATH}?biblioteca={branch}&pagina={page}");
    let refused = notices.iter().any(|notice| notice.refused);
    let mut response = render(&RotationDuePage {
        t,
        csrf: &session.csrf,
        notices,
        branches,
        branch,
        total: counted(t, "rotation-due-count", total),
        rows: rows.iter().map(|one| row(t, one)).collect(),
        page,
        previous: (page > 1).then(|| to(page - 1)),
        next: (offset.saturating_add(ROTATION_PAGE_SIZE) < total).then(|| to(page + 1)),
        keeps: keeps(state, &session),
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

fn row(t: &I18n, due: &DueItem) -> DueRow {
    let item = &due.item;
    let barcode = item
        .barcode
        .clone()
        .unwrap_or_else(|| item.item.0.to_string());
    let shelf = [item.location.as_deref(), item.call_number.as_deref()];
    let shelf: Vec<&str> = shelf.into_iter().flatten().collect();
    let (goes, why) = match &due.goes {
        DueMove::Stage { branch, why } => (branch.clone(), moves(t, *why)),
        DueMove::Home { branch } => (branch.clone(), t.get("rotation-why-ended-home")),
        DueMove::Nowhere => (t.get("rotation-stays"), t.get("rotation-why-ended")),
    };
    DueRow {
        id: item.item.0,
        href: item_address(&barcode),
        barcode,
        title: item.title.clone(),
        shelf: shelf.join(" · "),
        goes,
        why,
        rotation: due.rotation_name.clone(),
        barred: due.barred,
    }
}

/// `POST /equipe/circulacao/rodizio`: sends the ticked ones.
pub(super) async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SENDS) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (mut csrf, mut asked, mut items) = (String::new(), Asked::default(), Vec::new());
    for (name, value) in fields {
        match (name.as_str(), value.parse()) {
            ("csrf", _) => csrf = value,
            ("biblioteca", _) => asked.biblioteca = value,
            ("pagina", Ok(page)) => asked.pagina = usize::try_from(page).ok(),
            ("exemplar", Ok(item)) => items.push(ItemId(item)),
            _ => return (StatusCode::BAD_REQUEST, "unknown field").into_response(),
        }
    }
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(from) = asked.biblioteca.trim().parse().map(BranchId) else {
        return (StatusCode::BAD_REQUEST, "no branch").into_response();
    };
    let reach = crate::active_branch::within_reach(&state, &session, from, Permission::OperateDesk);
    if let Err(refusal) = reach.await {
        return refusal;
    }
    let command = RotationCommand::Send {
        from,
        items,
        at: now(&state),
    };
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    let notices = match with(&port, move |port| port.change_rotations(actor, command)).await {
        Ok(RotationOutput::Sent(done)) => sent(t, &done),
        Ok(_) => Vec::new(),
        Err(RotationError::Refused(refusal)) => vec![said(t, &refusal)],
        Err(error) => return failed(&error, &SENDS),
    };
    page(&state, &headers, &asked, notices).await
}
