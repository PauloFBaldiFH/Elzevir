// SPDX-License-Identifier: GPL-3.0-or-later
//! The active branch of a staff session (interface §22 item 2;
//! docs/specs/operations/staff-profiles.md, items 50 to 55): which branch the session is at,
//! the header's menu that changes it, and the record of each change.

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::{ActiveBranchChanged, ActiveBranchError};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BarBranch, StaffBranchRefused};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, render};

/// The institution's branches, in the order the desks list them, with the one the session
/// is at marked; empty when the institution has none or they cannot be read.
pub(crate) async fn branches(state: &AppState, session: &ActiveSession) -> Vec<BarBranch> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return Vec::new();
    };
    let ids: Vec<i64> = codes.branches.iter().map(|branch| branch.id.0).collect();
    let at = at(session.branch, &ids);
    codes
        .branches
        .into_iter()
        .map(|branch| BarBranch {
            id: branch.id.0,
            selected: Some(branch.id.0) == at,
            name: branch.name,
        })
        .collect()
}

/// The branch this session is at (item 51): the one it chose while it still exists, and
/// otherwise the first branch; `None` when the institution has no branches or they cannot be
/// read.
pub(crate) async fn active(state: &AppState, session: &ActiveSession) -> Option<BranchId> {
    branches(state, session)
        .await
        .into_iter()
        .find(|branch| branch.selected)
        .map(|branch| BranchId(branch.id))
}

/// Of the branches `ids`, the one a session that chose `chosen` is at.
fn at(chosen: Option<i64>, ids: &[i64]) -> Option<i64> {
    chosen
        .filter(|chosen| ids.contains(chosen))
        .or_else(|| ids.first().copied())
}

/// Where a new session of `staff` starts: the branch the account chose last, read from the
/// record of changes (item 51). Whether it still exists is asked when it is used.
pub(crate) async fn starting(state: &AppState, staff: elzevir_app::staff::StaffId) -> Option<i64> {
    let record = state.active_branches.clone()?;
    // Without the record the session starts at the first branch: the sign-in goes on.
    tokio::task::spawn_blocking(move || record.last(staff))
        .await
        .ok()
        .and_then(Result::ok)
        .flatten()
}

/// The header's change of branch.
#[derive(Deserialize)]
pub(crate) struct ChangeForm {
    csrf: String,
    /// The branch chosen.
    unidade: i64,
    /// The screen to go back to.
    #[serde(default)]
    volta: String,
}

/// `POST /equipe/unidade` (`unidade`, `volta`): moves the session to the chosen branch, records the change, and
/// goes back to the screen the operator was on (item 52).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ChangeForm>,
) -> Response {
    let (Some(id), Some(session)) = (
        cookie(&headers, SESSION_COOKIE),
        current_session(&state, &headers),
    ) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(record) = state.active_branches.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let back = back_to(&form.volta);
    let offered = branches(&state, &session).await;
    let from = offered
        .iter()
        .find(|branch| branch.selected)
        .map(|branch| branch.id);
    if from == Some(form.unidade) {
        // Already there: nothing changes and nothing is written.
        return Redirect::to(back).into_response();
    }
    if offered.iter().any(|branch| branch.id == form.unidade) {
        let change = ActiveBranchChanged {
            staff: session.identity.id,
            // A session still at the first branch by default left no choice of its own.
            from: session.branch.and(from),
            to: form.unidade,
        };
        match tokio::task::spawn_blocking(move || record.changed(change)).await {
            Ok(Ok(())) => {
                state
                    .inner
                    .sessions
                    .set_branch(&id, &session.identity, form.unidade);
                return Redirect::to(back).into_response();
            }
            Ok(Err(ActiveBranchError::UnknownBranch(_))) => {}
            Ok(Err(ActiveBranchError::Storage(_))) | Err(_) => {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        }
    }
    refused(&state, form.unidade, &offered, back)
}

/// The branch chosen does not exist (any more): the session stays where it was, and the
/// page says so and where to go (item 53).
fn refused(state: &AppState, branch: i64, offered: &[BarBranch], back: &str) -> Response {
    let t = &state.inner.i18n;
    let stays = offered
        .iter()
        .find(|branch| branch.selected)
        .map(|branch| t.get_with("active-branch-stays", "branch", &branch.name));
    let mut response = render(&StaffBranchRefused {
        t,
        fact: t.get_with("active-branch-unknown", "number", &branch.to_string()),
        lines: stays
            .into_iter()
            .chain([t.get("active-branch-choose-again")])
            .collect(),
        back,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::CONFLICT;
    }
    response
}

/// The staff screen to go back to: `volta` when it is a staff address of this server, and
/// otherwise the home, so the form can never send the operator elsewhere.
fn back_to(volta: &str) -> &str {
    let staff =
        volta == "/equipe" || volta.starts_with("/equipe/") || volta.starts_with("/equipe?");
    let plain = !volta.contains(['\\', '\r', '\n']) && !volta.starts_with("//");
    if staff && plain { volta } else { "/equipe" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_at_its_choice_while_it_exists_and_else_at_the_first_branch() {
        assert_eq!(at(None, &[3, 1, 2]), Some(3));
        assert_eq!(at(Some(2), &[3, 1, 2]), Some(2));
        assert_eq!(at(Some(9), &[3, 1, 2]), Some(3));
        assert_eq!(at(Some(9), &[]), None);
    }

    #[test]
    fn the_way_back_stays_on_the_staff_screens() {
        assert_eq!(back_to("/equipe/acervo?q=x"), "/equipe/acervo?q=x");
        assert_eq!(back_to("/equipe"), "/equipe");
        assert_eq!(back_to("/equipe?x=1"), "/equipe?x=1");
        assert_eq!(back_to("https://elsewhere.example/equipe/"), "/equipe");
        assert_eq!(back_to("//elsewhere.example/equipe/"), "/equipe");
        assert_eq!(back_to("/equipex"), "/equipe");
        assert_eq!(back_to("/equipe/\r\nSet-Cookie: x"), "/equipe");
        assert_eq!(back_to(""), "/equipe");
    }
}
