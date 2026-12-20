// SPDX-License-Identifier: GPL-3.0-or-later
//! Hub pages (interface §22 item 19; evolution roadmap item W1-5b): one page per hub of
//! item 18, drawn from the registry of staff screens, so a screen appears on its hub's page
//! by being declared and never by someone remembering to add a link.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_web_templates::{HubLink, HubSection, StaffHub};

use crate::generated::staff_screens::{HUBS, SCOPES, SCREENS};
use crate::screens::{HubEntry, Screen};
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of every hub page but Administration's, which keeps `/equipe/admin`.
pub(crate) const PATH: &str = "/equipe/modulo/{hub}";

/// The hub whose page is Administration's.
const ADMINISTRATION: &str = "administration";

/// The sections of a hub page, in their order: the kinds each lists and its heading.
const SECTIONS: [(&[&str], &str); 5] = [
    (&["operation"], "hub-do-now"),
    (&["worklist"], "hub-lists"),
    (&["record"], "hub-records"),
    (&["print"], "hub-print"),
    (&["register", "policy"], "hub-records-and-policy"),
];

/// The heading of the section that ends with the link to Administration.
const RECORDS_AND_POLICY: &str = "hub-records-and-policy";

/// Whether the operator may use at least one screen of `hub` besides its page (§22 item 18,
/// "Permission").
pub(crate) fn opens(hub: &str, state: &AppState, session: &ActiveSession) -> bool {
    SCREENS
        .iter()
        .any(|screen| screen.hub == hub && screen.kind != "hub" && (screen.allowed)(state, session))
}

/// The access tests of the hub pages, one per hub, as the registry names them.
macro_rules! openers {
    ($($name:ident => $hub:literal),* $(,)?) => {
        $(
            #[doc = concat!("Whether the ", $hub, " hub's page answers this operator.")]
            pub(crate) fn $name(state: &AppState, session: &ActiveSession) -> bool {
                opens($hub, state, session)
            }
        )*
    };
}

openers! {
    opens_circulation => "circulation",
    opens_patrons => "patrons",
    opens_catalog => "catalog",
    opens_authorities => "authorities",
    opens_repository => "repository",
    opens_serials => "serials",
    opens_acquisitions => "acquisitions",
    opens_reports => "reports",
    opens_portal => "portal",
}

/// `GET /equipe/modulo/{hub}`: the page of the hub whose address ends in `hub`.
pub(crate) async fn hub(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(slug): Path<String>,
) -> Response {
    let Some(entry) = HUBS
        .iter()
        .find(|entry| entry.key != ADMINISTRATION && entry.route.rsplit('/').next() == Some(&slug))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    page(&state, &headers, entry)
}

/// `GET /equipe/admin`: Administration's page (§22 items 17 and 19).
pub(crate) async fn administration(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match HUBS.iter().find(|entry| entry.key == ADMINISTRATION) {
        Some(entry) => page(&state, &headers, entry),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The page of `hub` for the signed-in operator, or the refusal that names the permission.
fn page(state: &AppState, headers: &HeaderMap, hub: &HubEntry) -> Response {
    let Some(session) = current_session(state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !opens(hub.key, state, &session) {
        return crate::refusal::lacking(&session, |session| opens(hub.key, state, session));
    }
    let administration = (hub.key != ADMINISTRATION && opens(ADMINISTRATION, state, &session))
        .then(|| HUBS.iter().find(|entry| entry.key == ADMINISTRATION))
        .flatten()
        .map(|entry| entry.route);
    render(&StaffHub {
        t: &state.inner.i18n,
        name_key: hub.name_key,
        tone: hub.tone,
        sections: sections(hub.key, state, &session, administration.is_some()),
        administration,
        others: HUBS
            .iter()
            .filter(|other| other.key != hub.key && opens(other.key, state, &session))
            .map(|other| HubLink {
                href: other.route,
                name_key: other.name_key,
                keys: None,
            })
            .collect(),
    })
}

/// The sections of `hub`'s page with a screen for this operator; "Records and policy" also
/// when it has only the link to Administration.
fn sections(
    hub: &str,
    state: &AppState,
    session: &ActiveSession,
    administration: bool,
) -> Vec<HubSection> {
    SECTIONS
        .iter()
        .map(|(kinds, heading_key)| HubSection {
            heading_key,
            links: SCREENS
                .iter()
                .filter(|screen| {
                    screen.hub == hub
                        && kinds.contains(&screen.kind)
                        && !screen.route.contains('{')
                        && screen.from.is_none()
                        && (screen.allowed)(state, session)
                })
                .map(|screen| HubLink {
                    href: screen.route,
                    name_key: screen.name_key,
                    keys: scope_keys(screen, state, session),
                })
                .collect(),
        })
        .filter(|section| {
            !section.links.is_empty()
                || (administration && section.heading_key == RECORDS_AND_POLICY)
        })
        .collect()
}

/// The letter of the bar's scope that leads to `screen`, for an operator who may use it.
fn scope_keys(screen: &Screen, state: &AppState, session: &ActiveSession) -> Option<String> {
    SCOPES
        .iter()
        .find(|scope| {
            scope.target.is_some_and(|(route, _)| route == screen.route)
                && (scope.allowed)(state, session)
        })
        .map(|scope| format!("Alt+{}", scope.shortcut.to_ascii_uppercase()))
}
