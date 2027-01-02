// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/rodizio`: what a branch sends on a rotation, and
//! `/equipe/admin/rodizios`: the rotations (docs/specs/circulation/rotation.md).
//!
//! Koha: `circ/stockrotation.pl`.

use std::sync::Arc;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::rotations::{RotationError, RotationId, Rotations};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::url_encode;
use jiff::civil::Date;

use crate::AppState;
use crate::session::ActiveSession;
use crate::staff::current_session;

mod due;
mod form;
mod plans;
mod words;

pub(crate) use words::logged;

/// What a branch sends.
pub(crate) const PATH: &str = "/equipe/circulacao/rodizio";
/// The rotations.
pub(crate) const PLANS: &str = "/equipe/admin/rodizios";

/// The permissions that open the rotations.
const OPEN: [Permission; 2] = [Permission::RotationPlans, Permission::RotationItems];
/// The permission of who sends.
const SENDS: [Permission; 1] = [Permission::OperateDesk];

/// The port, as the pages hold it.
type Port = Arc<dyn Rotations>;

/// The addresses of the rotations.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PATH, get(due::show).post(due::send))
        .route(PLANS, get(plans::list))
        .route(
            "/equipe/admin/rodizios/novo",
            get(plans::new).post(plans::add),
        )
        .route(
            "/equipe/admin/rodizios/{rotation}",
            get(plans::show).post(plans::change),
        )
        .route(
            "/equipe/admin/rodizios/{rotation}/historico",
            get(plans::history),
        )
}

/// Whether the operator sends the Items of a rotation (item 16).
pub(crate) fn sends(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.rotations().is_some() && session.identity.can(Permission::OperateDesk)
}

/// Whether the operator opens the rotations.
pub(crate) fn keeps(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.rotations().is_some() && OPEN.iter().any(|one| session.identity.can(*one))
}

/// Whether the operator adds a rotation.
pub(crate) fn plans(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.rotations().is_some() && session.identity.can(Permission::RotationPlans)
}

/// The page of a rotation.
fn address(rotation: RotationId) -> String {
    format!("{PLANS}/{}", rotation.0)
}

/// The page of the Item with this barcode, at the desk.
fn item_address(barcode: &str) -> String {
    format!("/equipe/circulacao/exemplar?codigo={}", url_encode(barcode))
}

/// The session and the port, for who has one of the permissions; else the answer to who has
/// not.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    needed: &[Permission],
) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.rotations().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if needed.iter().any(|one| session.identity.can(*one)) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(needed)))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn Rotations) -> Result<T, RotationError> + Send + 'static,
) -> Result<T, RotationError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(RotationError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn failed(error: &RotationError, needed: &[Permission]) -> Response {
    match error {
        RotationError::Denied => crate::refusal::lacks(needed),
        RotationError::Refused(_) | RotationError::Busy | RotationError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// How many Items each of these branches has to send today, for the work of the branches.
/// None with the module off, and when it cannot be read: the page is about other work.
pub(crate) async fn to_send(
    state: &AppState,
    branches: Vec<BranchId>,
    today: Date,
) -> Option<Vec<usize>> {
    let port = state.modules.rotations().cloned()?;
    let read = with(&port, move |port| {
        let of = |branch| port.to_send(branch, today, 0).map(|page| page.total);
        branches.into_iter().map(of).collect()
    });
    read.await.ok()
}
