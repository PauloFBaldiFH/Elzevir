// SPDX-License-Identifier: GPL-3.0-or-later
//! The service in progress (interface §24.4, item 5; docs/specs/circulation/lgpd.md, items
//! 48 to 50): the way back from any staff screen to the patron being served, and its end.
//! The session keeps the pointer; the browser learns only that there is one.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Router, routing::get, routing::post};
use elzevir_app::patrons::PatronCommand;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::StaffLendServed;
use serde::Deserialize;

use crate::circulation::open;
use crate::patrons::{failed, full_name};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie};
use crate::{AppState, render};

/// The way back to the service: the same address whoever the patron is.
pub(crate) const PATH: &str = "/equipe/atendimento";

/// The patron search, saying that no service is in progress.
const NONE: &str = "/equipe/leitores?atendimento=nenhum";

/// Asks to lend an Item to the patron being served.
const ASK: &str = "/equipe/atendimento/emprestar";

/// Where a pill of the catalog asks to lend to the patron being served, when there is one.
pub(crate) fn lend_served(session: &ActiveSession) -> Option<&'static str> {
    session.serving.map(|_| ASK)
}

/// The routes of the service in progress.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(back))
        .route("/equipe/atendimento/encerrar", post(end))
        .route(ASK, get(ask))
}

/// Makes `patron` the service in progress of this session, or ends it with `None`.
pub(crate) fn serve(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    patron: Option<PatronId>,
) {
    if let Some(id) = cookie(headers, SESSION_COOKIE) {
        state.inner.sessions.serve(&id, &session.identity, patron);
    }
}

/// `GET /equipe/atendimento`: the record of the patron being served, which asks for its own
/// permission and logs the opening. Without a service, the patron search says so.
async fn back(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (session, patrons) = match open(&state, &headers) {
        Ok((session, patrons, _)) => (session, patrons),
        Err(response) => return *response,
    };
    let Some(patron) = session.serving else {
        return Redirect::to(NONE).into_response();
    };
    match tokio::task::spawn_blocking(move || patrons.patron(patron)).await {
        Ok(Ok(Some(_))) => Redirect::to(&format!("/equipe/leitores/{}", patron.0)).into_response(),
        // Anonymized, merged or deleted since: there is nobody to go back to.
        Ok(Ok(None)) => {
            serve(&state, &session, &headers, None);
            Redirect::to(NONE).into_response()
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The Item to lend to the patron being served.
#[derive(Deserialize)]
struct Asked {
    instance: i64,
    item: i64,
}

/// `GET /equipe/atendimento/emprestar`: asks, inside the Item's pill, whether to lend it to
/// the patron being served, by name. The form it answers carries the card number it named, so
/// the checkout goes to that patron even if another tab changed the service in between.
/// Showing who they are is an opening of the record, logged before the answer leaves.
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, patrons) = match open(&state, &headers) {
        Ok((session, patrons, _)) => (session, patrons),
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    let serving = session.serving;
    let read = tokio::task::spawn_blocking(move || {
        let Some(id) = serving else {
            return Ok(None);
        };
        let found = patrons.patron(id)?;
        if found.is_some() {
            patrons.apply(actor, PatronCommand::View(id))?;
        }
        Ok(found)
    })
    .await;
    let patron = match read {
        Ok(Ok(patron)) => patron.map(|patron| patron.fields),
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    render(&StaffLendServed {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        instance: asked.instance,
        item: asked.item,
        patron: patron.map(|fields| {
            (
                full_name(&fields.surname, fields.first_name.as_deref()),
                fields.cardnumber,
            )
        }),
    })
}

/// The button that ends the service.
#[derive(Deserialize)]
struct EndForm {
    csrf: String,
}

/// `POST /equipe/atendimento/encerrar`: ends the service and leads to the patron search,
/// ready for the next card. The page that follows has nothing of the patron.
async fn end(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<EndForm>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok((session, _, _)) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    serve(&state, &session, &headers, None);
    Redirect::to("/equipe/leitores?atendimento=encerrado").into_response()
}
