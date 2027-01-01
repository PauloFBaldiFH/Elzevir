// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/agendamentos`: the patron sees and cancels their own bookings
//! (docs/specs/circulation/bookings.md, items 28 and 29).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::bookings::{BookingCommand, BookingFilter, BookingId, BookingLine};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_account::PatronIdentity;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{OpacBookingRow, OpacBookings};
use serde::Deserialize;

use crate::circulation::now;
use crate::patron_login::{current_patron, no_store};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

const PATH: &str = "/conta/agendamentos";

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(list).post(cancel))
}

/// The address of the page, while the module is on.
pub(crate) fn link(state: &AppState) -> Option<&'static str> {
    (state.modules.has_bookings() && state.loans.is_some()).then_some(PATH)
}

/// The open bookings of the patron, by the day they begin.
pub(crate) fn of_patron(
    desk: &dyn LoanDesk,
    patron: PatronId,
) -> Result<Vec<BookingLine>, CirculationDeskError> {
    let mut lines = desk.bookings(&BookingFilter {
        patron: Some(patron),
        ..BookingFilter::default()
    })?;
    lines.sort_by_key(|line| (line.period.from, line.booking));
    Ok(lines)
}

/// The desk and the patron signed in.
type Opened = (Arc<dyn LoanDesk>, Live<PatronIdentity>);

/// Both of [`Opened`], while the module is on; otherwise the answer.
fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let Some(desk) = state.loans.clone().filter(|_| state.modules.has_bookings()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    current_patron(state, headers)
        .map(|session| (desk, session))
        .ok_or_else(|| Box::new(Redirect::to("/conta/entrar").into_response()))
}

/// What the page says of a cancellation just asked for.
#[derive(Deserialize)]
struct Params {
    aviso: Option<String>,
}

/// `GET /conta/agendamentos`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<Params>,
) -> Response {
    let (desk, session) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let patron = session.identity.id;
    let read = tokio::task::spawn_blocking(move || of_patron(desk.as_ref(), patron)).await;
    let Ok(Ok(lines)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let bookings = lines
        .into_iter()
        .map(|line| OpacBookingRow {
            booking: line.booking.0,
            days: t.get_texts(
                "booking-days",
                &[
                    ("first", &shown(t, line.period.from.date())),
                    ("last", &shown(t, line.period.to.date())),
                ],
            ),
            title: line.title,
            pickup: line.pickup_name,
        })
        .collect();
    let notice = match params.aviso.as_deref() {
        Some("cancelado") => Some((false, "opac-booking-cancelled")),
        Some("encerrado") => Some((true, "opac-booking-not-open")),
        _ => None,
    };
    no_store(render(&OpacBookings {
        t,
        csrf: &session.csrf,
        bookings,
        notice,
    }))
}

/// Fields of the button.
#[derive(Deserialize)]
struct CancelFields {
    csrf: String,
    agendamento: i64,
}

/// `POST /conta/agendamentos`.
async fn cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<CancelFields>,
) -> Response {
    let (desk, session) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let command = CirculationCommand::Booking(BookingCommand::OwnCancel {
        booking: BookingId(fields.agendamento),
        patron: Some(session.identity.id),
        at: now(&state),
    });
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => Redirect::to("/conta/agendamentos?aviso=cancelado").into_response(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Booking(_)))) => {
            Redirect::to("/conta/agendamentos?aviso=encerrado").into_response()
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
