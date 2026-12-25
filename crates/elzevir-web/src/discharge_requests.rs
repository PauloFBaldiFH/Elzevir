// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/leitores/quitacoes`: the patrons' requests for the statement that they owe
//! nothing, oldest first (docs/specs/circulation/discharge.md, item 21a). Each is answered on
//! the page of its patron, in `discharges`.
//!
//! Koha: `members/discharges.pl`

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::discharges::{REQUESTS_PER_PAGE, WaitingDischarge, WaitingDischarges};
use elzevir_app::staff::Permission;
use elzevir_domain::discharge::DischargeObstacle;
use elzevir_web_templates::{DischargeRequestRow, I18n, StaffDischargeRequests};
use serde::Deserialize;

use crate::circulation::money;
use crate::discharges::{asked_text, kind_key};
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The list.
pub(crate) const PATH: &str = "/equipe/leitores/quitacoes";

/// Whether the operator answers the requests, by issuing statements at the desk.
pub(crate) fn answers(state: &AppState, session: &ActiveSession) -> bool {
    crate::discharges::works_with_discharges(state, session)
        && session.identity.can(Permission::IssueDischarges)
}

/// Query string of the list.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    pagina: String,
}

/// `GET /equipe/leitores/quitacoes?pagina=`.
pub(crate) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, _, _) = match crate::circulation::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::IssueDischarges) {
        return crate::refusal::lacks(&[Permission::IssueDischarges]);
    }
    let Some(discharges) = state.loan_words.discharges.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let page = params.pagina.trim().parse().unwrap_or(1).max(1);
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || discharges.waiting(actor, page)).await;
    let Ok(Ok(found)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let last = found.total.div_ceil(REQUESTS_PER_PAGE).max(1);
    if page > last {
        return Redirect::to(&address(last)).into_response();
    }
    let t = &state.inner.i18n;
    render(&StaffDischargeRequests {
        t,
        class_url: crate::discharge_class::PATH,
        status: status(t, &found, page),
        rows: found.rows.iter().map(|waiting| row(t, waiting)).collect(),
        previous_url: (page > 1).then(|| address(page - 1)),
        next_url: (page < last).then(|| address(page + 1)),
    })
}

fn address(page: usize) -> String {
    if page <= 1 {
        PATH.to_owned()
    } else {
        format!("{PATH}?pagina={page}")
    }
}

fn status(t: &I18n, found: &WaitingDischarges, page: usize) -> String {
    if found.rows.is_empty() {
        return t.get("discharge-requests-none");
    }
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    let before = (page - 1).saturating_mul(REQUESTS_PER_PAGE);
    t.get_numbers(
        "discharge-requests-range",
        &[
            ("first", number(before.saturating_add(1))),
            ("last", number(before.saturating_add(found.rows.len()))),
            ("total", number(found.total)),
        ],
    )
}

/// What stops a statement, in a few words.
pub(crate) fn obstacle_text(t: &I18n, obstacle: DischargeObstacle) -> String {
    match obstacle {
        DischargeObstacle::Loans(count) => t.get_numbers(
            "discharges-stopped-loans",
            &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
        ),
        DischargeObstacle::Debt(owed) => {
            t.get_with("discharges-stopped-debt", "amount", &money(t, owed))
        }
    }
}

fn row(t: &I18n, waiting: &WaitingDischarge) -> DischargeRequestRow {
    let stops = waiting
        .obstacles
        .iter()
        .map(|obstacle| obstacle_text(t, *obstacle));
    DischargeRequestRow {
        url: format!(
            "{}/quitacao",
            crate::after_post::record_page(waiting.patron)
        ),
        name: waiting.name.clone(),
        cardnumber: waiting.cardnumber.clone(),
        kind: t.get(kind_key(waiting.request.kind)),
        asked: asked_text(t, &waiting.request),
        stopped: stops.collect::<Vec<_>>().join(" · "),
    }
}
