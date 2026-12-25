// SPDX-License-Identifier: GPL-3.0-or-later
//! The active branch of a staff session (interface §22 item 2;
//! docs/specs/operations/staff-profiles.md, items 50 to 55): which branch the session is at,
//! the header's menu that changes it, and the record of each change.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::{ActiveBranchChanged, ActiveBranchError, Permission, StaffId};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BarBranch, I18n, StaffBranchRefused};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, render};

/// The branches this session may be at, in the order the desks list them, with the one it is
/// at marked: every branch of the institution, or those of the account's reach (item 42a).
/// Empty when there is none or they cannot be read.
pub(crate) async fn branches(state: &AppState, session: &ActiveSession) -> Vec<BarBranch> {
    let (offered, _) = offered_and_beyond(state, session).await;
    offered
}

/// The branches of [`branches`], and the names of the institution's other branches, which
/// are beyond the account's reach.
async fn offered_and_beyond(
    state: &AppState,
    session: &ActiveSession,
) -> (Vec<BarBranch>, BTreeMap<i64, String>) {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let (profiles, staff) = (state.staff_profiles.clone(), session.identity.id);
    let read = tokio::task::spawn_blocking(move || {
        let codes = catalog.codes().ok()?;
        // A reach that cannot be read offers no branch: the desk stops instead of widening.
        let reach = match profiles {
            Some(profiles) => profiles.reach(staff).ok()?,
            None => Reach::Everywhere,
        };
        Some((codes.branches, reach))
    });
    let Ok(Some((all, reach))) = read.await else {
        return (Vec::new(), BTreeMap::new());
    };
    let (within, beyond): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|branch| reach.covers(branch.id));
    let ids: Vec<i64> = within.iter().map(|branch| branch.id.0).collect();
    let at = at(session.branch, &ids);
    let within = within
        .into_iter()
        .map(|branch| BarBranch {
            id: branch.id.0,
            selected: Some(branch.id.0) == at,
            name: branch.name,
        })
        .collect();
    let beyond = beyond
        .into_iter()
        .map(|branch| (branch.id.0, branch.name))
        .collect();
    (within, beyond)
}

/// The names of every branch of the institution, by id; empty when they cannot be read.
pub(crate) async fn institution_branches(state: &AppState) -> BTreeMap<i64, String> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || catalog.codes()).await;
    read.ok()
        .and_then(Result::ok)
        .into_iter()
        .flat_map(|codes| codes.branches)
        .map(|branch| (branch.id.0, branch.name))
        .collect()
}

/// Whether what `staff` may do holds at `desk` (item 42a). A reach that cannot be read
/// covers no branch.
pub(crate) async fn covers(state: &AppState, staff: StaffId, desk: BranchId) -> bool {
    let Some(profiles) = state.staff_profiles.clone() else {
        return true;
    };
    let read = tokio::task::spawn_blocking(move || profiles.reach(staff));
    matches!(read.await, Ok(Ok(reach)) if reach.covers(desk))
}

/// Whether the account may work at `desk`, the branch a form names; otherwise the page that
/// says what it holds, at which branches, and who changes that (item 42a). The writer
/// refuses the same command, so this only gives the refusal its words.
pub(crate) async fn within_reach(
    state: &AppState,
    session: &ActiveSession,
    desk: BranchId,
    permission: Permission,
) -> Result<(), Response> {
    let (offered, beyond) = offered_and_beyond(state, session).await;
    let Some(name) = beyond.get(&desk.0) else {
        return Ok(());
    };
    let t = &state.inner.i18n;
    Err(refusal_page(
        state,
        StatusCode::FORBIDDEN,
        t.get("staff-reach-refused-title"),
        t.get_texts(
            "staff-reach-refused",
            &[
                (
                    "permission",
                    &t.get(&format!("staff-permission-{}", permission.as_str())),
                ),
                ("branch", name),
            ],
        ),
        vec![holds_at(t, &offered), t.get("staff-reach-who-changes")],
        "/equipe",
    ))
}

/// Where the account's permissions hold, in words.
fn holds_at(t: &I18n, offered: &[BarBranch]) -> String {
    if offered.is_empty() {
        return t.get("staff-reach-nowhere");
    }
    let names: Vec<&str> = offered.iter().map(|branch| branch.name.as_str()).collect();
    t.get_with("staff-reach-holds-at", "branches", &names.join(", "))
}

/// The branch this session is at (item 51): the one it chose while it still exists and is
/// within the account's reach, and otherwise the first branch it may be at; `None` when there
/// is none or they cannot be read.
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
pub(crate) async fn starting(state: &AppState, staff: StaffId) -> Option<i64> {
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
    let (offered, beyond) = offered_and_beyond(&state, &session).await;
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
    let t = &state.inner.i18n;
    let fact = match beyond.get(&form.unidade) {
        Some(name) => t.get_with("active-branch-beyond-reach", "branch", name),
        None => t.get_with("active-branch-unknown", "number", &form.unidade.to_string()),
    };
    refused(&state, fact, &offered, back)
}

/// The branch chosen does not exist (any more) or is beyond the account's reach: the session
/// stays where it was, and the page says so and where to go (items 42a and 53).
fn refused(state: &AppState, fact: String, offered: &[BarBranch], back: &str) -> Response {
    let t = &state.inner.i18n;
    let stays = offered
        .iter()
        .find(|branch| branch.selected)
        .map(|branch| t.get_with("active-branch-stays", "branch", &branch.name));
    let lines = stays
        .into_iter()
        .chain([t.get("active-branch-choose-again")])
        .collect();
    let title = t.get("active-branch-refused-title");
    refusal_page(state, StatusCode::CONFLICT, title, fact, lines, back)
}

/// The page of a refusal about the branch: what happened, what holds now, and the way back.
pub(crate) fn refusal_page(
    state: &AppState,
    status: StatusCode,
    title: String,
    fact: String,
    lines: Vec<String>,
    back: &str,
) -> Response {
    let mut response = render(&StaffBranchRefused {
        t: &state.inner.i18n,
        title,
        fact,
        lines,
        back,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// The staff screen to go back to: `volta` when it is a staff address of this server, and
/// otherwise the home, so the form can never send the operator elsewhere.
pub(crate) fn back_to(volta: &str) -> &str {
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
