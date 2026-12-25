// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron moves their own hold to another pickup branch on the OPAC
//! (docs/specs/opac/patron-account.md, item 25b).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::holds::{
    HoldId, HoldPickupChange, HoldRefused, PickupChangeRefusal, PickupChoices,
};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{OpacHoldPickup, PickupChoice};
use serde::Deserialize;

use crate::circulation::now;
use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

/// The route of the pickup change.
pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route(
        "/conta/reservas/{hold}/retirada",
        axum::routing::get(form).post(change),
    )
}

/// The account's notice code for a hold that does not move now.
const fn refusal_code(refusal: PickupChangeRefusal) -> &'static str {
    match refusal {
        PickupChangeRefusal::Waiting => "retirada_separada",
        PickupChangeRefusal::NotAllowed => "retirada_fixa",
    }
}

fn to_account(code: &str) -> Response {
    Redirect::to(&format!("/conta?aviso={code}#holds-title")).into_response()
}

/// What the page offers for the hold; otherwise the way back to the account, with why.
async fn choices(
    state: &AppState,
    patron: &PatronIdentity,
    hold: i64,
) -> Result<PickupChoices, Response> {
    let Some(desk) = state.loans.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let (patron, today) = (patron.id, now(state).date());
    let read =
        tokio::task::spawn_blocking(move || desk.pickup_choices(patron, HoldId(hold), today));
    match read.await {
        Ok(Ok(Some(Ok(choices)))) => Ok(choices),
        Ok(Ok(Some(Err(refusal)))) => Err(to_account(refusal_code(refusal))),
        // Someone else's hold, or one already gone: nothing to tell.
        Ok(Ok(None)) => Err(Redirect::to("/conta").into_response()),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The page, with `error` after a refusal. A branch that is the only one that serves and
/// already is the pickup leaves nothing to choose.
fn page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    hold: i64,
    choices: PickupChoices,
    error: Option<&'static str>,
) -> Response {
    let t = &state.inner.i18n;
    let now = choices.now;
    let elsewhere = choices.branches.iter().any(|(id, _)| *id != choices.pickup);
    let pickups = if elsewhere {
        choices.branches
    } else {
        Vec::new()
    };
    no_store(render(&OpacHoldPickup {
        t,
        csrf: &session.csrf,
        action: format!("/conta/reservas/{hold}/retirada"),
        title: choices.title,
        now,
        pickups: pickups
            .into_iter()
            .map(|(id, name)| PickupChoice {
                selected: id == choices.pickup,
                id: id.0,
                name,
                // What closes a branch with the title on its shelf is asked only of a new
                // hold, as in Koha (`opac-reserve.pl`).
                closed: false,
            })
            .collect(),
        error: error.map(|key| t.get(key)),
    }))
}

/// `GET /conta/reservas/{hold}/retirada`.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
) -> Response {
    if state.loans.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match choices(&state, &session.identity, hold).await {
        Ok(choices) => page(&state, &session, hold, choices, None),
        Err(response) => response,
    }
}

/// Fields of the form.
#[derive(Deserialize)]
struct PickupFields {
    csrf: String,
    pickup: i64,
}

/// `POST /conta/reservas/{hold}/retirada`.
///
/// Koha: `opac/opac-modrequest.pl`, `cud-change_branch`
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<i64>,
    Form(form): Form<PickupFields>,
) -> Response {
    let Some(desk) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let command = CirculationCommand::ChangeHoldPickup(HoldPickupChange {
        patron: session.identity.id,
        hold: HoldId(hold),
        pickup: BranchId(form.pickup),
        at: now(&state),
    });
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => to_account("retirada"),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
            match refusal {
                HoldRefused::PickupChange(refusal) => to_account(refusal_code(refusal)),
                HoldRefused::UnknownHold => Redirect::to("/conta").into_response(),
                _ => match choices(&state, &session.identity, hold).await {
                    Ok(choices) => {
                        let mut response =
                            page(&state, &session, hold, choices, Some("opac-hold-pickup"));
                        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                        response
                    }
                    Err(response) => response,
                },
            }
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
