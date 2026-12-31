// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/balcoes`, the desks of each branch, and `/equipe/balcao`, at which one a
//! computer is (docs/specs/circulation/branch-desks.md).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::branch_desks::{BranchDesk, BranchDeskChange, BranchDeskId, BranchDeskRefusal};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{
    BarBranch, BranchDeskForm, DeskOption, I18n, Notice, StaffBranchDesks,
};
use serde::Deserialize;

use crate::active_branch::back_to;
use crate::circulation::{Opened, desks as branches, ok, open_for, refusal_notices, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{cookie, current_session, expired_cookie, session_cookie, set_cookie};
use crate::{AppState, render};

/// The address of the register.
pub(crate) const PATH: &str = "/equipe/admin/balcoes";

/// The address a computer says its desk at.
pub(crate) const CHOICE: &str = "/equipe/balcao";

/// Where a browser keeps its desk (item 5): the computer is at it, whoever signs in.
const COOKIE: &str = "elzevir_desk";

/// A year, in seconds.
const KEPT: u32 = 365 * 24 * 60 * 60;

/// The desk this browser says it is at. Whether it is one of the branch is asked where it is
/// used: here, for the header, and by the writer.
pub(crate) fn of_browser(headers: &HeaderMap) -> Option<BranchDeskId> {
    cookie(headers, COOKIE)?.parse().ok().map(BranchDeskId)
}

async fn all(state: &AppState) -> Vec<BranchDesk> {
    let Some(loans) = state.loans.clone() else {
        return Vec::new();
    };
    let read = tokio::task::spawn_blocking(move || loans.branch_desks()).await;
    read.ok().and_then(Result::ok).unwrap_or_default()
}

/// The desks to choose from at `branch`, the one of this browser marked: none with fewer than
/// two, when there is nothing to choose (item 6), or when they cannot be read.
pub(crate) async fn offered(
    state: &AppState,
    session: &ActiveSession,
    branch: BranchId,
) -> Vec<BarBranch> {
    let mut desks = all(state).await;
    desks.retain(|desk| desk.branch == branch);
    if desks.len() < 2 {
        return Vec::new();
    }
    desks
        .into_iter()
        .map(|desk| BarBranch {
            id: desk.id.0,
            selected: Some(desk.id) == session.desk,
            name: desk.name,
        })
        .collect()
}

/// Where the hold that now waits at `branch` was put, or that nobody will know because this
/// computer is at no desk; nothing where there is no choice.
pub(crate) async fn put_at(
    state: &AppState,
    session: &ActiveSession,
    branch: BranchId,
) -> Option<Notice> {
    let offered = offered(state, session, branch).await;
    if offered.is_empty() {
        return None;
    }
    let t = &state.inner.i18n;
    Some(match offered.into_iter().find(|desk| desk.selected) {
        Some(desk) => ok(t.get_with("branch-desk-put", "desk", &desk.name)),
        None => refused(t.get("branch-desk-put-nowhere")),
    })
}

/// The header's choice of desk.
#[derive(Deserialize)]
pub(crate) struct ChoiceForm {
    csrf: String,
    /// The desk; empty for none.
    #[serde(default)]
    balcao: String,
    /// The screen to go back to.
    #[serde(default)]
    volta: String,
}

/// `POST /equipe/balcao`: this browser is at the desk from now on (item 7).
///
/// Koha: `circ/set-library.pl`.
pub(crate) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ChoiceForm>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let back = back_to(&form.volta);
    let mut response = Redirect::to(back).into_response();
    if form.balcao.is_empty() {
        set_cookie(&mut response, &expired_cookie(COOKIE));
        return response;
    }
    let Ok(asked) = form.balcao.parse().map(BranchDeskId) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let branch = crate::active_branch::active(&state, &session).await;
    let there = (all(&state).await)
        .into_iter()
        .any(|desk| desk.id == asked && Some(desk.branch) == branch);
    if !there {
        let t = &state.inner.i18n;
        return crate::active_branch::refusal_page(
            &state,
            StatusCode::CONFLICT,
            t.get("branch-desk-refused-title"),
            t.get("branch-desk-refused"),
            vec![t.get("branch-desk-choose-again")],
            back,
        );
    }
    let secure = state.inner.config.secure_cookies;
    let kept = session_cookie(COOKIE, &asked.0.to_string(), secure);
    set_cookie(&mut response, &format!("{kept}; Max-Age={KEPT}"));
    response
}

/// What a refused form had typed: the desk, or none for a new one, its branch and its name.
type Typed = (Option<BranchDeskId>, Option<BranchId>, String);

fn typed(asked: BranchDeskChange) -> Option<Typed> {
    match asked {
        BranchDeskChange::Create { branch, name } => Some((None, Some(branch), name)),
        BranchDeskChange::Rename { desk, name } => Some((Some(desk), None, name)),
        BranchDeskChange::Delete(_) => None,
    }
}

/// The desks on record, each with its form, a refused one open with what was typed.
fn forms(
    stored: Vec<BranchDesk>,
    branches: &[DeskOption],
    typed: Option<&Typed>,
) -> Vec<BranchDeskForm> {
    stored
        .into_iter()
        .map(|desk| {
            let again = typed.filter(|(id, ..)| *id == Some(desk.id));
            BranchDeskForm {
                id: desk.id.0,
                branch: branches
                    .iter()
                    .find(|branch| branch.id == desk.branch.0)
                    .map(|branch| branch.name.clone())
                    .unwrap_or_default(),
                typed: again.map_or_else(|| desk.name.clone(), |(_, _, name)| name.clone()),
                open: again.is_some(),
                name: desk.name,
                waiting: desk.waiting,
            }
        })
        .collect()
}

async fn page(
    state: &AppState,
    (session, _, loans): Opened,
    notices: Vec<Notice>,
    typed: Option<Typed>,
) -> Response {
    let new = typed.as_ref().filter(|(id, ..)| id.is_none());
    let at = match new.and_then(|(_, branch, _)| *branch) {
        Some(branch) => Some(branch),
        None => crate::active_branch::active(state, &session).await,
    };
    let branches = match branches(state, at).await {
        Ok(branches) => branches,
        Err(response) => return response,
    };
    let read = tokio::task::spawn_blocking(move || loans.branch_desks()).await;
    let Ok(Ok(stored)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    render(&StaffBranchDesks {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        desks: forms(stored, &branches, typed.as_ref()),
        branches,
        new_name: new.map(|(_, _, name)| name.clone()),
        notices,
    })
}

/// `GET /equipe/admin/balcoes`.
pub(crate) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open_for(&state, &headers, Permission::CirculationPolicy) {
        Ok(opened) => page(&state, opened, Vec::new(), None).await,
        Err(response) => *response,
    }
}

/// A change to the desks, as the page sends it.
#[derive(Deserialize)]
pub(crate) struct ChangeForm {
    csrf: String,
    /// The desk; none for a new one.
    balcao: Option<i64>,
    /// The branch of a new desk.
    unidade: Option<i64>,
    #[serde(default)]
    nome: String,
    /// Whether the desk is to be deleted.
    apagar: Option<String>,
}

impl ChangeForm {
    /// The change asked for; `None` when the form is malformed.
    fn asked(self) -> Option<BranchDeskChange> {
        let desk = self.balcao.map(BranchDeskId);
        match (desk, self.unidade, self.apagar.is_some()) {
            (Some(desk), None, true) => Some(BranchDeskChange::Delete(desk)),
            (Some(desk), None, false) => Some(BranchDeskChange::Rename {
                desk,
                name: self.nome,
            }),
            (None, Some(branch), false) => Some(BranchDeskChange::Create {
                branch: BranchId(branch),
                name: self.nome,
            }),
            _ => None,
        }
    }
}

fn done(t: &I18n, asked: &BranchDeskChange, output: &CirculationOutput) -> Notice {
    let left = match output {
        CirculationOutput::BranchDeskChanged(changed) => changed.left_without,
        _ => 0,
    };
    ok(match asked {
        BranchDeskChange::Delete(_) if left > 0 => {
            t.get_numbers("branch-desks-deleted-holds", &[("count", left)])
        }
        BranchDeskChange::Delete(_) => t.get("branch-desks-deleted"),
        BranchDeskChange::Create { .. } | BranchDeskChange::Rename { .. } => {
            t.get("branch-desks-saved")
        }
    })
}

fn refusal(t: &I18n, why: &CirculationRefusal) -> Vec<Notice> {
    if let CirculationRefusal::BranchDesk(BranchDeskRefusal::NameTaken(name)) = why {
        return vec![refused(t.get_with(why.message_key(), "name", name))];
    }
    refusal_notices(t, why)
}

/// `POST /equipe/admin/balcoes`: creates, renames or deletes a desk.
///
/// Koha: `admin/desks.pl`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ChangeForm>,
) -> Response {
    let opened = match open_for(&state, &headers, Permission::CirculationPolicy) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.0.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(asked) = form.asked() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let command = CirculationCommand::ChangeBranchDesk(asked.clone());
    let (actor, loans) = (opened.0.identity.id, Arc::clone(&opened.2));
    let written = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let (status, notices, again) = match written {
        Ok(Ok(output)) => (StatusCode::OK, vec![done(t, &asked, &output)], None),
        Ok(Err(CirculationDeskError::Refused(why))) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            refusal(t, &why),
            typed(asked),
        ),
        Ok(Err(CirculationDeskError::Busy)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            vec![refused(t.get("circulation-busy"))],
            typed(asked),
        ),
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    let mut response = page(&state, opened, notices, again).await;
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}
