// SPDX-License-Identifier: GPL-3.0-or-later
//! The patrons suggested while someone types in the search of the Patrons module, and
//! nowhere else (docs/specs/interface/bar-suggestions.md, items 16 to 19; evolution roadmap
//! item W4-20).

use std::sync::atomic::Ordering;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::patrons::PatronSuggestion;
use elzevir_web_templates::{BarSuggestion, BarSuggestions};
use serde::Deserialize;

use crate::bar_suggestions::searchable;
use crate::patrons::{full_name, sees_patrons};
use crate::staff::current_session;
use crate::{AppState, render};

/// The address the field's script asks.
pub(crate) const PATH: &str = "/equipe/leitores/sugestoes";

/// Patrons suggested, as many as in Koha.
const PATRONS: usize = 10;

/// What the script sends.
#[derive(Deserialize)]
pub(crate) struct Typed {
    /// The text in the field.
    #[serde(default)]
    q: String,
}

/// Whether the library wants the suggestions (`staff.interface.patron_suggestions`).
pub(crate) fn on(state: &AppState) -> bool {
    state.inner.patron_suggestions.load(Ordering::Relaxed)
}

/// `GET /equipe/leitores/sugestoes?q=`: the list under the field, for who may search
/// patrons and with those the account sees alone, or 204 when there is nobody to suggest.
pub(crate) async fn suggest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(typed): Query<Typed>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    if !sees_patrons(&session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (Some(desk), Some(text)) = (
        state.patrons.clone().filter(|_| on(&state)),
        searchable(&typed.q),
    ) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let actor = session.identity.id;
    let read = tokio::task::spawn_blocking(move || desk.suggest(actor, &text, PATRONS)).await;
    let Ok(Ok(found)) = read else {
        // The search itself still answers; only the help while typing is missing.
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if found.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    render(&BarSuggestions {
        t: &state.inner.i18n,
        entries: found.into_iter().map(entry).collect(),
    })
}

/// A patron, whose record opens as it does from the list, in the record of accesses too.
fn entry(found: PatronSuggestion) -> BarSuggestion {
    let detail: Vec<String> = [found.cardnumber, found.category_name]
        .into_iter()
        .chain(found.branch_name)
        .collect();
    BarSuggestion {
        icon: "bar-patrons",
        href: format!("/equipe/leitores/{}", found.id.0),
        heading: full_name(&found.surname, found.first_name.as_deref()),
        detail: detail.join(" · "),
    }
}
