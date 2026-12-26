// SPDX-License-Identifier: GPL-3.0-or-later
//! Interlibrary loan at the staff side: for now, the partner libraries
//! (docs/specs/circulation/interlibrary-loan.md, section 2).

use axum::Router;
use axum::routing::get;
use elzevir_app::interlibrary::InterlibraryCommand;
use elzevir_app::staff::Permission;
use elzevir_web_templates::I18n;

use crate::AppState;
use crate::session::ActiveSession;

mod partners;

/// The list of partners; the others are under it.
pub(crate) const PARTNERS: &str = "/equipe/circulacao/parceiras";

/// The addresses of the interlibrary loans.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/circulacao/parceiras", get(partners::all))
        .route(
            "/equipe/circulacao/parceiras/nova",
            get(partners::new).post(partners::add),
        )
        .route(
            "/equipe/circulacao/parceiras/{partner}",
            get(partners::show).post(partners::change),
        )
        .route(
            "/equipe/circulacao/parceiras/{partner}/historico",
            get(partners::history),
        )
}

/// Whether the operator keeps the partner libraries.
pub(crate) fn keeps_partners(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.partners().is_some() && session.identity.can(Permission::InterlibraryPartners)
}

/// What a command did, for the History (item 13).
pub(crate) fn logged(t: &I18n, command: &InterlibraryCommand) -> String {
    match command {
        InterlibraryCommand::Partner(command) => partners::logged(t, command),
    }
}
