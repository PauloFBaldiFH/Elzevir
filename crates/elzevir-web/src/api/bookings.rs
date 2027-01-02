// SPDX-License-Identifier: GPL-3.0-or-later
//! The bookings of the patron through the API (docs/specs/opac/api.md, item 16e;
//! docs/specs/circulation/bookings.md, item 29).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use elzevir_app::bookings::{BookingCommand, BookingId, BookingLine};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use serde::Serialize;

use super::patron::{bearer, no_content, not_found, unauthorized, unavailable};
use crate::AppState;
use crate::circulation::now;

/// An open booking.
#[derive(Serialize)]
struct BookingJson {
    booking: i64,
    instance: i64,
    title: String,
    first_day: String,
    last_day: String,
    /// From which hour of the first day; absent for whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    from_hour: Option<String>,
    /// Until which hour of the last day; absent for whole days.
    #[serde(skip_serializing_if = "Option::is_none")]
    until_hour: Option<String>,
    pickup: String,
}

impl From<BookingLine> for BookingJson {
    fn from(line: BookingLine) -> Self {
        let hours = crate::bookings::when::hours(&line.period);
        let (from_hour, until_hour) = hours.unzip();
        Self {
            from_hour,
            until_hour,
            booking: line.booking.0,
            instance: line.instance.0,
            title: line.title,
            first_day: line.period.from.date().to_string(),
            last_day: line.period.to.date().to_string(),
            pickup: line.pickup_name,
        }
    }
}

/// `GET /api/v1/patron/bookings`
pub(crate) async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(desk) = state.loans.clone().filter(|_| state.modules.has_bookings()) else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let read = tokio::task::spawn_blocking(move || {
        crate::bookings::own::of_patron(desk.as_ref(), patron.id)
    });
    match read.await {
        Ok(Ok(lines)) => {
            let lines: Vec<BookingJson> = lines.into_iter().map(BookingJson::from).collect();
            Json(lines).into_response()
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// `DELETE /api/v1/patron/bookings/{id}`: cancels it.
pub(crate) async fn cancel(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(booking): Path<String>,
) -> Response {
    let Some(desk) = state.loans.clone().filter(|_| state.modules.has_bookings()) else {
        return not_found();
    };
    let Some((_, patron)) = bearer(&state, &headers) else {
        return unauthorized();
    };
    let Ok(booking) = booking.parse() else {
        return not_found();
    };
    let command = CirculationCommand::Booking(BookingCommand::OwnCancel {
        booking: BookingId(booking),
        patron: Some(patron.id),
        at: now(&state),
    });
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => no_content(),
        // Someone else's, or one already gone.
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Booking(_)))) => not_found(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}
