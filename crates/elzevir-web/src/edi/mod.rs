// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/aquisicao/edi`: the messages of vendors by EDIFACT, the connections with them, and
//! the codes they know the library by (docs/specs/acquisitions/edifact.md, items 23 to 48).
//!
//! Koha: `acqui/edifactmsgs.pl`, `admin/edi_accounts.pl`, `admin/edi_ean_accounts.pl`.

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::edi::{Edi, EdiError, GivenBy, MAX_FILE};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{EdiChoice, I18n};

use crate::AppState;
use crate::session::ActiveSession;
use crate::staff::current_session;

mod alone;
mod apply;
mod codes;
mod connections;
mod messages;
pub(crate) mod orders;
mod rules;
mod server;
mod words;

pub use alone::{Applied, apply_messages};
pub(crate) use words::{logged, vendor_said};

/// The messages.
pub(crate) const PATH: &str = "/equipe/aquisicao/edi";
/// One message, before its number.
pub(crate) const MESSAGES: &str = "/equipe/aquisicao/edi/mensagens";
/// The connections.
pub(crate) const CONNECTIONS: &str = "/equipe/aquisicao/edi/conexoes";
/// The codes of the library.
pub(crate) const CODES: &str = "/equipe/aquisicao/edi/codigos";

/// The port, as the pages hold it.
type Port = Arc<dyn Edi>;

/// The addresses of the module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            PATH,
            get(messages::list)
                .post(messages::receive)
                .layer(DefaultBodyLimit::max(MAX_FILE + 64 * 1024)),
        )
        .route(
            "/equipe/aquisicao/edi/mensagens/{message}",
            get(messages::show).post(messages::act),
        )
        .route(
            "/equipe/aquisicao/edi/mensagens/{message}/arquivo",
            get(messages::file),
        )
        .route(
            "/equipe/aquisicao/edi/mensagens/{message}/historico",
            get(messages::history),
        )
        .route(CONNECTIONS, get(connections::list))
        .route(
            "/equipe/aquisicao/edi/conexoes/nova",
            get(connections::new).post(connections::add),
        )
        .route(
            "/equipe/aquisicao/edi/conexoes/{connection}",
            get(connections::show).post(connections::change),
        )
        .route(
            "/equipe/aquisicao/edi/conexoes/{connection}/servidor",
            get(server::show).post(server::change),
        )
        .route(
            "/equipe/aquisicao/edi/conexoes/{connection}/regras",
            get(rules::show).post(rules::change),
        )
        .route(
            "/equipe/aquisicao/edi/conexoes/{connection}/historico",
            get(connections::history),
        )
        .route("/equipe/aquisicao/cestas/{id}/edifact", post(orders::make))
        .route(
            "/equipe/aquisicao/grupos/{id}/edifact",
            post(orders::make_of_group),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/edifact/{order}",
            get(orders::file),
        )
        .route(CODES, get(codes::show).post(codes::save))
        .route(
            "/equipe/aquisicao/edi/codigos/historico",
            get(crate::entity_trail::edi_codes),
        )
}

/// Whether the operator receives and reads the messages (item 24).
pub(crate) fn reads(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.edi().is_some() && session.identity.can(Permission::EdiMessages)
}

/// Whether the operator keeps the connections (the same item).
pub(crate) fn connects(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.edi().is_some() && session.identity.can(Permission::EdiConnections)
}

/// The session and the port, for who has the permission; else the answer to who has not.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    needed: Permission,
) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.edi().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if session.identity.can(needed) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(&[needed])))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn Edi) -> Result<T, EdiError> + Send + 'static,
) -> Result<T, EdiError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(EdiError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn failed(error: &EdiError, needed: Permission) -> Response {
    match error {
        EdiError::Denied => crate::refusal::lacks(&[needed]),
        EdiError::Refused(_) | EdiError::Busy | EdiError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// Who gives codes, with `chosen` chosen.
fn givers(t: &I18n, chosen: Option<GivenBy>) -> Vec<EdiChoice> {
    GivenBy::ALL
        .into_iter()
        .map(|one| EdiChoice {
            value: one.code(),
            name: words::given_by(t, one),
            selected: Some(one) == chosen,
        })
        .collect()
}
