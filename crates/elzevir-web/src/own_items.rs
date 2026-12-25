// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of one's own branch in the catalog (docs/specs/catalog/listing.md, item 23b):
//! which branch the account's listing is narrowed to, and the switch over it.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::catalog::CodeLists;
use elzevir_app::staff::StaffId;
use elzevir_app::staff_preferences::{Preferences, PreferencesError, PreferencesSaved};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::OwnItemsSwitch;
use serde::Deserialize;

use crate::AppState;
use crate::active_branch::{back_to, branches};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// Where the switch is sent.
const PATH: &str = "/equipe/preferencias/exemplares";

/// The switch, at the sending of which the page goes back to it.
const ANCHOR: &str = "own-items";

/// The route of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PATH, post(save))
}

/// Whether the forms ask for the Items of the account's branch alone; `None` for a value
/// they never send.
pub(crate) fn parse(name: &str) -> Option<bool> {
    match name {
        "meus" => Some(true),
        "todos" => Some(false),
        _ => None,
    }
}

/// Whether the account asked for the Items of its branch alone, or else the library.
fn asked(state: &AppState, preferences: &Preferences) -> bool {
    preferences
        .own_branch_items
        .unwrap_or_else(|| state.inner.own_branch_items.load(Ordering::Relaxed))
}

/// The branch whose Items alone the account sees: the one its session is at, as the top bar
/// says it. `None` for the Items of every branch.
pub(crate) async fn branch(state: &AppState, session: &ActiveSession) -> Option<BranchId> {
    if !asked(state, &session.preferences) {
        return None;
    }
    let offered = branches(state, session).await;
    offered
        .into_iter()
        .find(|branch| branch.selected)
        .map(|branch| BranchId(branch.id))
}

/// The switch over the listing at `uri`, in a library with more than one branch.
pub(crate) fn switch(
    state: &AppState,
    session: &ActiveSession,
    uri: &Uri,
    codes: &CodeLists,
) -> Option<OwnItemsSwitch> {
    let kept = state.staff_navigations.is_some();
    (kept && codes.branches.len() > 1).then(|| OwnItemsSwitch {
        csrf: session.csrf.clone(),
        back: uri.to_string(),
        on: asked(state, &session.preferences),
    })
}

/// The switch as sent.
#[derive(Deserialize)]
struct Sent {
    csrf: String,
    exemplares: String,
    #[serde(default)]
    volta: String,
}

/// `POST /equipe/preferencias/exemplares`: keeps which Items the account sees in the
/// catalog, and goes back to the page.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Sent>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(own) = parse(&sent.exemplares) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let staff = session.identity.id;
    let mut kept = keep(&state, staff, own).await;
    if matches!(kept, Err(Some(PreferencesError::Changed))) {
        // Saved elsewhere at the same moment: the switch says nothing about the rest, so it
        // is set over what was saved.
        kept = keep(&state, staff, own).await;
    }
    let Ok(preferences) = kept else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    state.inner.sessions.prefer(staff, &preferences);
    Redirect::to(&format!("{}#{ANCHOR}", back_to(&sent.volta))).into_response()
}

/// Stores the choice over the account's other preferences, and gives them all; `Err(None)`
/// when they cannot be read or written.
async fn keep(
    state: &AppState,
    staff: StaffId,
    own: bool,
) -> Result<Preferences, Option<PreferencesError>> {
    let accounts = Arc::clone(state.staff_navigations.as_ref().ok_or(None)?);
    let now = crate::staff_preferences::stored(state, staff)
        .await
        .ok_or(None)?;
    let preferences = Preferences {
        own_branch_items: Some(own),
        ..now.preferences
    };
    let saved = PreferencesSaved {
        staff,
        replaces: now.revision,
        preferences: preferences.clone(),
    };
    tokio::task::spawn_blocking(move || accounts.save_preferences(saved))
        .await
        .map_err(|_| None)?
        .map_err(Some)?;
    Ok(preferences)
}
