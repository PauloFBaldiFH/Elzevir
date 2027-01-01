// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/emprestar`: a signed-in patron who borrows on a phone or computer of their own, by
//! the rules of a station (docs/specs/circulation/self-service.md, items 18 to 21).
//!
//! Koha: `Koha::REST::V1::Checkouts::add` on the public side, with `OpacTrustedCheckout`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::self_service::{Accepted, AtStationError, Counter, LendAnswer, Place, Why};
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::self_service::OwnDeviceLoans;
use elzevir_web_templates::{OpacOwnDevice, StationAnswer};
use serde::Deserialize;

use super::{Came, SelfServiceDesk, refusal, said, unavailable};
use crate::circulation::now;
use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The address of the page.
const PAGE: &str = "/conta/emprestar";

pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/conta/emprestar", get(show).post(lend))
}

/// The page, where the library lets patrons borrow on their own device.
pub(crate) fn link(state: &AppState, policy: &CirculationPolicy) -> Option<&'static str> {
    (state.modules.self_service().is_some()
        && policy.own_device_loans().value != OwnDeviceLoans::Off)
        .then_some(PAGE)
}

/// The module, when the library lets patrons borrow on their own device; the answer that ends
/// the request otherwise.
async fn open(state: &AppState) -> Result<SelfServiceDesk, Response> {
    let Some(desk) = state.modules.self_service().cloned() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let policy = crate::policy_in_force::read(state)
        .await
        .map_err(IntoResponse::into_response)?;
    if link(state, &policy).is_none() {
        return Err(StatusCode::NOT_FOUND.into_response());
    }
    Ok(desk)
}

fn page(state: &AppState, csrf: &str, said: Option<StationAnswer>) -> Response {
    let refused = said.as_ref().is_some_and(|said| said.refused);
    let page = render(&OpacOwnDevice {
        t: &state.inner.i18n,
        csrf,
        said,
    });
    let status = if refused {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    no_store((status, page).into_response())
}

/// `GET /conta/emprestar`.
async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(response) = open(&state).await {
        return response;
    }
    match current_patron(&state, &headers) {
        Some(session) => page(&state, &session.csrf, None),
        None => Redirect::to("/conta/entrar").into_response(),
    }
}

/// The form of a book.
#[derive(Deserialize)]
struct BookForm {
    csrf: String,
    exemplar: String,
    /// The fee the patron accepts, in cents, as the page told it.
    #[serde(default)]
    aceito: Option<i64>,
    /// `1` when the patron borrows with a debt over the limit, as the page asked (item 20).
    #[serde(default)]
    divida: String,
}

/// `POST /conta/emprestar`.
async fn lend(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<BookForm>,
) -> Response {
    let desk = match open(&state).await {
        Ok(desk) => desk,
        Err(response) => return response,
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let accepted = Accepted {
        cost: form.aceito.map(Money),
        debt: form.divida == "1",
    };
    let asked = (session.identity.id, form.exemplar, accepted);
    let t = &state.inner.i18n;
    let answer = match lent(&state, desk, asked).await {
        Some(Ok(answer)) => said(t, false, Came::Lend(answer)),
        // The library took the choice away meanwhile.
        Some(Err(AtStationError::NotHere)) => return StatusCode::NOT_FOUND.into_response(),
        Some(Err(AtStationError::Desk(_))) => refusal(t, "station-unavailable"),
        None => return unavailable(),
    };
    page(&state, &session.csrf, Some(answer))
}

/// Lends the Item to the patron at the branch the library chose; `None` when nothing can be
/// asked now.
async fn lent(
    state: &AppState,
    desk: SelfServiceDesk,
    (patron, barcode, accepted): (PatronId, String, Accepted),
) -> Option<Result<LendAnswer, AtStationError>> {
    let (loans, at) = (state.loans.clone()?, now(state));
    let done = tokio::task::spawn_blocking(move || {
        let barcode = barcode.trim();
        let unknown = LendAnswer::Refused {
            title: None,
            why: Why::Unknown,
        };
        if barcode.is_empty() {
            return Ok(unknown);
        }
        let Some(item) = desk.items.item(barcode, at.date())? else {
            return Ok(unknown);
        };
        let branch = desk
            .register
            .own_device_branch(patron, item.id)
            .map_err(|error| AtStationError::unread(&error))?
            .ok_or(AtStationError::NotHere)?;
        let policy = desk.policies.circulation_policy_for(patron, branch)?;
        Counter {
            place: Place::OwnDevice,
            branch,
            stations: &*desk.register,
            loans: &*loans,
            items: &*desk.items,
        }
        .lend((patron, barcode), accepted, &policy, &at)
    });
    done.await.ok()
}
