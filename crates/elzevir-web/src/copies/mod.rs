// SPDX-License-Identifier: GPL-3.0-or-later
//! Copies of articles from our own shelves: the queue of the staff and what patrons ask on the
//! OPAC (docs/specs/circulation/article-copies.md).

use std::collections::HashSet;
use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::interlibrary::copies::ArticleCopies;
use elzevir_app::interlibrary::requests::{RequestError, RequestId};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::interlibrary::RequestState;
use elzevir_domain::patron::PatronId;

use crate::AppState;
use crate::session::ActiveSession;
use crate::staff::current_session;

mod desk;
mod form;
mod portal;
mod sent;
mod slip;
mod words;

pub(crate) use portal::link;
pub(crate) use words::{format as format_key, logged, refusal};

/// The queue; the others are under it.
pub(crate) const PATH: &str = "/equipe/circulacao/copias";

/// What the patron asked, on the OPAC; the form is under it.
pub(crate) const OWN: &str = "/conta/copias";

/// The name of where a copy is.
pub(crate) const fn state_key(at: RequestState) -> &'static str {
    words::state(at).0
}

/// What the staff needs (item 22).
const NEEDED: [Permission; 1] = [Permission::ArticleCopies];

type Port = Arc<dyn ArticleCopies>;

/// The addresses of the copies.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(desk::queue))
        .route(
            "/equipe/circulacao/copias/nova",
            get(form::new).post(form::create),
        )
        .route(
            "/equipe/circulacao/copias/{request}",
            get(desk::show).post(desk::act),
        )
        .route(
            "/equipe/circulacao/copias/{request}/alterar",
            get(form::edit).post(form::change),
        )
        .route(
            "/equipe/circulacao/copias/{request}/comprovante",
            get(slip::show),
        )
        .route(
            "/equipe/circulacao/copias/{request}/historico",
            get(desk::history),
        )
        .route(OWN, get(portal::list).post(portal::give_up))
        .route("/conta/copias/nova", get(portal::new).post(portal::ask))
}

/// Whether the operator handles the copies.
pub(crate) fn handles(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.article_copies().is_some() && session.identity.can(Permission::ArticleCopies)
}

/// The page of a copy.
fn address(request: RequestId) -> String {
    format!("{PATH}/{}", request.0)
}

/// The form for a copy of something in `instance`, on the OPAC (item 14).
pub(crate) fn address_of(instance: InstanceId) -> String {
    format!("{OWN}/nova?registro={}", instance.0)
}

/// Which of `instances` lead to asking for a copy, for who reads them on the OPAC (item 14).
/// Without an answer the page goes without the links. Blocking.
pub(crate) fn led_from(
    state: &AppState,
    patron: Option<PatronId>,
    instances: &[InstanceId],
    in_results: bool,
) -> HashSet<InstanceId> {
    state
        .modules
        .article_copies()
        .filter(|_| state.has_accounts())
        .and_then(|port| port.copy_links(patron, instances, in_results).ok())
        .unwrap_or_default()
}

/// The session and the port, for who handles the copies; else the answer to who does not.
fn opened(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.article_copies().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if session.identity.can(Permission::ArticleCopies) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(&NEEDED)))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn ArticleCopies) -> Result<T, RequestError> + Send + 'static,
) -> Result<T, RequestError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(RequestError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn failed(error: &RequestError) -> Response {
    match error {
        RequestError::Denied => crate::refusal::lacks(&NEEDED),
        RequestError::Refused(_) | RequestError::Busy | RequestError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
