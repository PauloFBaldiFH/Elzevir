// SPDX-License-Identifier: GPL-3.0-or-later
//! `/nada-consta`: whoever received a statement that a patron owes nothing checks its code,
//! with no sign-in (docs/specs/circulation/discharge.md, items 23 to 23b).

use std::net::SocketAddr;
use std::time::Instant;

use axum::Extension;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::discharges::ConfirmedDischarge;
use elzevir_domain::discharge::{DischargeCode, DischargeKind};
use elzevir_web_templates::{DischargeAnswer, I18n, OpacDischargeCheck};
use serde::Deserialize;

use crate::patron_login::{WINDOW, no_store};
use crate::patrons::shown;
use crate::{AppState, render};

/// The page.
pub(crate) const PATH: &str = "/nada-consta";

/// How many codes not confirmed, from one address, start the wait (item 23a).
pub(crate) const MOST_WRONG: u32 = 10;

/// The longest text looked at: a code has 16 letters, and its hyphens.
const MAX_TYPED: usize = 100;

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct CheckParams {
    #[serde(default)]
    codigo: String,
}

/// `GET /nada-consta?codigo=`: a code mistyped, invented, reversed, or of a patron no longer
/// in the records has one same answer (item 23).
pub(crate) async fn page(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Query(params): Query<CheckParams>,
) -> Response {
    let Some(discharges) = state.loan_words.discharges.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let typed = params.codigo.trim();
    if typed.is_empty() {
        return answer(&state, String::new(), None, StatusCode::OK);
    }
    // Where the address is not known, everybody shares one count.
    let from = peer.map_or_else(String::new, |peer| peer.0.0.ip().to_canonical().to_string());
    let checks = &state.inner.discharge_checks;
    if checks.locked(&from, Instant::now()) {
        return wait(&state);
    }
    let code = (typed.len() <= MAX_TYPED)
        .then(|| DischargeCode::parse(typed))
        .flatten();
    let found = match code.clone() {
        Some(code) => match tokio::task::spawn_blocking(move || discharges.confirm(&code)).await {
            Ok(Ok(found)) => found,
            Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        None => None,
    };
    let said = if let Some(found) = found {
        confirmed(&state.inner.i18n, &found)
    } else {
        checks.failed(&from, Instant::now());
        DischargeAnswer::NotConfirmed
    };
    let written = match (&code, typed.len() <= MAX_TYPED) {
        (Some(code), _) => code.to_string(),
        (None, true) => typed.to_owned(),
        (None, false) => String::new(),
    };
    answer(&state, written, Some(said), StatusCode::OK)
}

fn confirmed(t: &I18n, found: &ConfirmedDischarge) -> DischargeAnswer {
    let says = match found.kind {
        DischargeKind::OnDate => "discharge-check-on-date",
        DischargeKind::Closing => "discharge-check-closing",
    };
    DischargeAnswer::Confirmed {
        says: t.get_with(says, "date", &shown(t, found.issued.date())),
        initials: found.initials.clone(),
        branch: found.branch.clone(),
    }
}

/// The page that asks to wait, whatever the code (item 23a).
fn wait(state: &AppState) -> Response {
    let mut response = answer(
        state,
        String::new(),
        Some(DischargeAnswer::Wait {
            minutes: WINDOW.as_secs() / 60,
        }),
        StatusCode::TOO_MANY_REQUESTS,
    );
    if let Ok(seconds) = HeaderValue::from_str(&WINDOW.as_secs().to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, seconds);
    }
    response
}

fn answer(
    state: &AppState,
    typed: String,
    said: Option<DischargeAnswer>,
    status: StatusCode,
) -> Response {
    let mut response = render(&OpacDischargeCheck {
        t: &state.inner.i18n,
        typed,
        said,
    });
    *response.status_mut() = status;
    response.headers_mut().insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    no_store(response)
}
