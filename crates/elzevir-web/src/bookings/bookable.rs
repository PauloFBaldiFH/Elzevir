// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/agendamentos/materiais`: the circulation policies whose Items may be
//! booked, and the Items that say otherwise for themselves (docs/specs/circulation/bookings.md,
//! item 2). Nothing here names a patron.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::bookings::BookingCommand;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::PolicyId;
use elzevir_web_templates::{BookableItemRow, BookablePolicyRow, Notice, StaffBookable};

use super::{field, manages, open, said, unavailable, write};
use crate::after_post::{self, Kept};
use crate::circulation::{now, ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page's address.
pub(super) const PATH: &str = "/equipe/circulacao/agendamentos/materiais";

pub(super) fn routes() -> Router<AppState> {
    Router::new().route(PATH, get(show).post(save))
}

fn may(session: &ActiveSession) -> bool {
    session.identity.can(Permission::CirculationPolicy)
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    (status, notices, barcode): (StatusCode, Vec<Notice>, String),
) -> Response {
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(Ok(found)) = tokio::task::spawn_blocking(move || loans.bookable()).await else {
        return unavailable();
    };
    let mut response = render(&StaffBookable {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        address: PATH,
        list_url: manages(state, session).then_some(super::PATH),
        notices,
        policies: found
            .policies
            .into_iter()
            .map(|(id, name, bookable)| BookablePolicyRow {
                id: id.0,
                name,
                bookable,
            })
            .collect(),
        items: found
            .items
            .into_iter()
            .map(|item| BookableItemRow {
                barcode: item.barcode,
                title: item.title,
                bookable: item.bookable,
            })
            .collect(),
        barcode,
    });
    *response.status_mut() = status;
    response
}

/// `GET /equipe/circulacao/agendamentos/materiais`.
pub(crate) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, _) = match open(&state, &headers, may) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notices = said(&state, &headers, &session, PATH);
    page(&state, &session, (StatusCode::OK, notices, String::new())).await
}

/// `POST /equipe/circulacao/agendamentos/materiais`.
///
/// Koha: `admin/itemtypes.pl` (`bookable`) and `catalogue/updateitem.pl` (`bookable`).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, _) = match open(&state, &headers, may) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, field(&pairs, "csrf")) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (t, at) = (&state.inner.i18n, now(&state));
    let barcode = field(&pairs, "codigo").to_owned();
    let command = match field(&pairs, "op") {
        "politicas" => BookingCommand::SetPolicies {
            policies: pairs
                .iter()
                .filter(|(name, _)| name == "politica")
                .filter_map(|(_, value)| value.parse().ok().map(PolicyId))
                .collect(),
            at,
        },
        "exemplar" => {
            let Some(statuses) = state.item_statuses.clone() else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let bookable = match field(&pairs, "diz") {
                "sim" => Some(true),
                "nao" => Some(false),
                _ => None,
            };
            let asked = barcode.clone();
            let read = tokio::task::spawn_blocking(move || statuses.item_at_the_desk(&asked)).await;
            let item = match read {
                Ok(Ok(Some(item))) => item.item,
                Ok(Ok(None)) => {
                    let why = vec![refused(t.get("bookable-no-item"))];
                    let answer = (StatusCode::UNPROCESSABLE_ENTITY, why, barcode);
                    return page(&state, &session, answer).await;
                }
                Ok(Err(_)) | Err(_) => return unavailable(),
            };
            BookingCommand::SetItem { item, bookable, at }
        }
        _ => return (StatusCode::BAD_REQUEST, "unknown act").into_response(),
    };
    match write(&state, &session, command).await {
        Ok(done) => {
            let moved = done.touched().filter(|one| one.item.is_none()).count();
            let mut notices = vec![ok(t.get("bookable-saved"))];
            if moved > 0 {
                let count = u64::try_from(moved).unwrap_or(u64::MAX);
                notices.push(refused(
                    t.get_numbers("bookable-left-without", &[("count", count)]),
                ));
            }
            let kept = Kept::Notices(notices);
            match after_post::see_other(&state, (&headers, &session), (PATH, PATH), kept) {
                Ok(response) => response,
                Err(_) => Redirect::to(PATH).into_response(),
            }
        }
        Err((status, notices)) => page(&state, &session, (status, notices, barcode)).await,
    }
}
