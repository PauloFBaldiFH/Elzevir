// SPDX-License-Identifier: GPL-3.0-or-later
//! The last patrons a session opened (docs/specs/circulation/lgpd.md, items 66 to 69;
//! evolution roadmap item W2-10): a menu of the header, read when it is opened. The session
//! keeps their numbers alone; the names are read again each time, for who may see them.

use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::patrons::{Patron, PatronDesk, PatronDeskError};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{BarSuggestion, LastPatrons};
use serde::Deserialize;

use crate::patrons::{failed, full_name, sees_patrons};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, render};

/// The menu's content.
pub(crate) const PATH: &str = "/equipe/leitores/ultimos";

/// The routes of the menu.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(show))
        .route("/equipe/leitores/ultimos/esquecer", post(forget))
}

/// How many the library keeps in sight (`staff.interface.last_patrons`).
fn most(state: &AppState) -> usize {
    usize::try_from(state.inner.last_patrons.load(Ordering::Relaxed)).unwrap_or(usize::MAX)
}

/// Whether the header has the menu, for this account.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    most(state) > 0 && state.patrons.is_some() && sees_patrons(session)
}

/// Keeps that the session `id` opened the record of `patron`, when the library wants it.
pub(crate) fn note(state: &AppState, session: &ActiveSession, id: &str, patron: PatronId) {
    let sessions = &state.inner.sessions;
    match most(state) {
        0 => sessions.forget_opened(id, &session.identity),
        most => sessions.note_opened(id, &session.identity, patron, most),
    }
}

/// The patrons of `opened` that still exist and that `actor` sees. Blocking.
fn still_there(
    desk: &dyn PatronDesk,
    actor: StaffId,
    opened: &[PatronId],
) -> Result<Vec<(PatronId, Patron)>, PatronDeskError> {
    let elsewhere = desk.elsewhere(actor, opened)?;
    opened
        .iter()
        .filter(|patron| !elsewhere.contains_key(patron))
        .filter_map(|patron| {
            desk.patron(*patron)
                .map(|found| found.map(|found| (*patron, found)))
                .transpose()
        })
        .collect()
}

/// `GET /equipe/leitores/ultimos`: the last patrons this session opened, by name and card
/// number, as the search of patrons shows them.
async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !sees_patrons(&session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (Some(desk), Some(id)) = (state.patrons.clone(), cookie(&headers, SESSION_COOKIE)) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let mut opened = state.inner.sessions.opened(&id, &session.identity);
    opened.truncate(most(&state));
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || still_there(&*desk, actor, &opened)).await;
    match read {
        Ok(Ok(found)) => menu(&state, &session, found),
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The menu with these patrons.
fn menu(state: &AppState, session: &ActiveSession, found: Vec<(PatronId, Patron)>) -> Response {
    let entries = found
        .into_iter()
        .map(|(id, patron)| BarSuggestion {
            icon: "bar-patrons",
            href: format!("/equipe/leitores/{}", id.0),
            heading: full_name(&patron.fields.surname, patron.fields.first_name.as_deref()),
            detail: patron.fields.cardnumber,
        })
        .collect();
    render(&LastPatrons {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        entries,
    })
}

/// The button "Clear the list", as sent.
#[derive(Deserialize)]
struct Forgetting {
    csrf: String,
}

/// `POST /equipe/leitores/ultimos/esquecer`: the session forgets them.
async fn forget(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Forgetting>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if let Some(id) = cookie(&headers, SESSION_COOKIE) {
        state.inner.sessions.forget_opened(&id, &session.identity);
    }
    menu(&state, &session, Vec::new())
}
