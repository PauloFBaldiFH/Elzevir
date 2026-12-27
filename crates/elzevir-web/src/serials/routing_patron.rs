// SPDX-License-Identifier: GPL-3.0-or-later
//! The routing lists that name a patron (docs/specs/serials/routing-lists.md, items 17 and
//! 18): the patron's OPAC page and the block of their staff page. Nothing shows while the
//! setting is off (item 7).

use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::routing_lists::{PatronRoutingList, RoutingLists};
use elzevir_app::staff::Permission;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{OpacRoutingLists, OpacRoutingRow, PatronRoutingRow};

use super::routing::routing_url;
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::patrons::sees_patrons;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The patron's routing lists on the OPAC (item 17).
pub(crate) const OPAC_LISTS: &str = "/conta/listas-de-circulacao";

/// The OPAC page's route.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(OPAC_LISTS, get(page))
}

/// The port, while the setting is on.
fn port(state: &AppState) -> Option<Arc<dyn RoutingLists>> {
    state
        .routing_lists
        .clone()
        .filter(|_| state.technical().routing_lists().value)
}

/// The lists that name `patron`; none when they cannot be read, so a page still draws.
async fn lists_of(lists: Arc<dyn RoutingLists>, patron: PatronId) -> Vec<PatronRoutingList> {
    tokio::task::spawn_blocking(move || lists.patron_routing_lists(patron))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default()
}

/// The account page's link: only for a patron on a list (item 17).
pub(crate) async fn account_link(state: &AppState, patron: PatronId) -> Option<&'static str> {
    let lists = port(state)?;
    let named = !lists_of(lists, patron).await.is_empty();
    named.then_some(OPAC_LISTS)
}

/// `GET /conta/listas-de-circulacao` (item 17). Koha: `opac-routing-lists.pl`.
async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let (Some(_), Some(lists)) = (&state.accounts, port(&state)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return sign_in_then(OPAC_LISTS);
    };
    let patron = session.identity.id;
    let Ok(Ok(found)) =
        tokio::task::spawn_blocking(move || lists.patron_routing_lists(patron)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    no_store(render(&OpacRoutingLists {
        t: &state.inner.i18n,
        rows: found
            .into_iter()
            .map(|list| OpacRoutingRow {
                record_url: (!list.opac_hidden).then(|| format!("/record/{}", list.instance.0)),
                title: list.title,
                library: list.branch,
            })
            .collect(),
    }))
}

/// The block of the patron's staff page, for staff with the patrons permission; each
/// list links to its page for staff who may keep lists (item 18).
pub(crate) async fn patron_rows(
    state: &AppState,
    session: &ActiveSession,
    patron: PatronId,
) -> Vec<PatronRoutingRow> {
    let Some(lists) = port(state).filter(|_| sees_patrons(session)) else {
        return Vec::new();
    };
    let keeps = session.identity.can(Permission::RoutingLists);
    lists_of(lists, patron)
        .await
        .into_iter()
        .map(|list| PatronRoutingRow {
            href: keeps.then(|| routing_url(list.subscription)),
            title: list.title,
            library: list.branch,
            position: list.position,
        })
        .collect()
}
