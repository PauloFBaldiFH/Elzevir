// SPDX-License-Identifier: GPL-3.0-or-later
//! Books taken to patrons at home (docs/specs/circulation/home-delivery.md): the visits of
//! everybody, who helps, and what is kept of each patron in the service.
//!
//! Koha: `members/housebound.pl`, a tab of the patron that `borrowers.edit_borrowers` opens.

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::home_delivery::{HomeDelivery, HomeDeliveryError};
use elzevir_app::staff::Permission;

use crate::AppState;
use crate::session::ActiveSession;
use crate::staff::current_session;

mod helpers;
mod rounds;
mod service;
mod words;

pub(crate) use service::{address, offered};
pub(crate) use words::logged;

/// The visits of everybody.
pub(crate) const PATH: &str = "/equipe/circulacao/entrega-em-casa";
/// Who helps.
pub(crate) const HELPERS: &str = "/equipe/circulacao/entrega-em-casa/ajudantes";

/// The permission of all of it (item 2).
const NEEDED: Permission = Permission::HomeDelivery;

/// The port, as the pages hold it.
type Port = Arc<dyn HomeDelivery>;

/// The addresses of the module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(rounds::show))
        .route(HELPERS, get(helpers::list).post(helpers::change))
        .route(
            "/equipe/circulacao/entrega-em-casa/ajudantes/historico",
            get(crate::entity_trail::home_delivery_helpers),
        )
        .route(
            "/equipe/leitores/{id}/entrega-em-casa",
            get(service::show).post(service::change),
        )
        .route(
            "/equipe/leitores/{id}/entrega-em-casa/historico",
            get(service::history),
        )
}

/// Whether the operator sees and keeps the service (item 2).
pub(crate) fn keeps(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.home_delivery().is_some() && session.identity.can(NEEDED)
}

/// The session and the port, for who has the permission; else the answer to who has not.
fn opened(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.home_delivery().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if session.identity.can(NEEDED) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(&[NEEDED])))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn HomeDelivery) -> Result<T, HomeDeliveryError> + Send + 'static,
) -> Result<T, HomeDeliveryError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(HomeDeliveryError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn failed(error: &HomeDeliveryError) -> Response {
    match error {
        HomeDeliveryError::Denied => crate::refusal::lacks(&[NEEDED]),
        // The pages ask before they read; the branch of the patron changed meanwhile.
        HomeDeliveryError::OutOfSight(_) => StatusCode::FORBIDDEN.into_response(),
        HomeDeliveryError::Refused(_)
        | HomeDeliveryError::Busy
        | HomeDeliveryError::Unavailable(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
