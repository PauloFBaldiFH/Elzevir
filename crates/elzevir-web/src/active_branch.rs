// SPDX-License-Identifier: GPL-3.0-or-later
//! The active branch of a staff session (interface §22 item 2;
//! docs/specs/operations/staff-profiles.md, items 50 to 60): where a session starts, which
//! branch it is at, the header's menu that changes it, and the record of each change.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::{ActiveBranchChanged, ActiveBranchError, Permission, StaffId};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::staff_policy::StaffPolicy;
use elzevir_domain::work_network::{Candidate, StartingRules};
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

/// The branch a list opens at: the one its address names, for who follows the numbers of
/// another branch, else the one the session is at. An address that names no branch on record
/// names none.
pub(crate) async fn named_or_active(
    state: &AppState,
    session: &ActiveSession,
    named: Option<i64>,
) -> Option<BarBranch> {
    if let Some(id) = named
        && let Some(name) = institution_branches(state).await.remove(&id)
    {
        return Some(BarBranch {
            id,
            name,
            selected: true,
        });
    }
    branches(state, session)
        .await
        .into_iter()
        .find(|branch| branch.selected)
}

/// What the address of a list adds to keep the branch it names.
pub(crate) fn naming(named: Option<i64>) -> String {
    named.map_or_else(String::new, |branch| format!("&biblioteca={branch}"))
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

/// The branch a screen of rules opens at (item 61): the one its address names, zero being
/// every branch; without one, the session's where the library chose so and has several.
pub(crate) async fn rules_open_at(
    state: &AppState,
    session: &ActiveSession,
    named: Option<i64>,
    at_session: fn(&StaffPolicy) -> bool,
) -> Option<BranchId> {
    if named.is_some() {
        return crate::circulation_rules::chosen(named).map(BranchId);
    }
    let read = {
        let state = state.clone();
        tokio::task::spawn_blocking(move || {
            at_session(&session_choices(&state))
                && state
                    .inner
                    .opac
                    .catalog
                    .codes()
                    .is_ok_and(|codes| codes.branches.len() > 1)
        })
    };
    if !read.await.unwrap_or(false) {
        return None;
    }
    active(state, session).await
}

/// Of the branches `ids`, the one a session that chose `chosen` is at.
fn at(chosen: Option<i64>, ids: &[i64]) -> Option<i64> {
    chosen
        .filter(|chosen| ids.contains(chosen))
        .or_else(|| ids.first().copied())
}

/// The library's choices about where a session starts (items 58 and 59); Koha's defaults when
/// they cannot be read.
fn session_choices(state: &AppState) -> StaffPolicy {
    state
        .circulation_settings
        .as_ref()
        .and_then(|settings| settings.policies_in_force().ok())
        .map_or_else(StaffPolicy::koha_defaults, |policies| policies.staff)
}

const fn starting_rules(policy: &StaffPolicy) -> StartingRules {
    StartingRules {
        by_network: policy.branch_by_network().value,
        only_from_network: policy.branch_only_from_network().value,
    }
}

/// The branches the sign-in page asks to choose from (item 59); empty when the library does
/// not ask, or has only one.
pub(crate) async fn asked(state: &AppState) -> Vec<BarBranch> {
    let read = {
        let state = state.clone();
        tokio::task::spawn_blocking(move || {
            if !session_choices(&state).ask_branch().value {
                return Vec::new();
            }
            let codes = state.inner.opac.catalog.codes().unwrap_or_default();
            codes.branches
        })
    };
    let branches = read.await.unwrap_or_default();
    if branches.len() < 2 {
        return Vec::new();
    }
    let named = branches.into_iter().map(|branch| BarBranch {
        id: branch.id.0,
        name: branch.name,
        selected: false,
    });
    named.collect()
}

/// Where a new session starts, or why it does not (items 51, 58 and 59).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Start {
    /// At this branch; `None` when the account has none to be at.
    At(Option<i64>),
    /// The branch chosen at the sign-in is beyond the account's reach.
    BeyondReach,
    /// The computer is not on the network of the branch chosen, or of any the account has.
    OtherNetwork,
}

/// Where a new session of `staff` starts, from a computer at `origin`: at the branch `asked`
/// at the sign-in, or else the one the account chose last, read from the record of changes,
/// unless the network of the computer says another.
pub(crate) async fn starting(
    state: &AppState,
    staff: StaffId,
    asked: Option<i64>,
    origin: Option<IpAddr>,
) -> Start {
    let state = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        // Without the record the session starts at the first branch: the sign-in goes on.
        let last = || {
            let record = state.active_branches.as_ref()?;
            record.last(staff).ok().flatten()
        };
        let wanted = asked.or_else(last);
        let Ok(codes) = state.inner.opac.catalog.codes() else {
            return Start::At(wanted);
        };
        let reach = match &state.staff_profiles {
            // A reach that cannot be read offers no branch, as on every page.
            Some(profiles) => match profiles.reach(staff) {
                Ok(reach) => reach,
                Err(_) => return Start::At(wanted),
            },
            None => Reach::Everywhere,
        };
        let offered: Vec<Candidate<'_>> = codes
            .branches
            .iter()
            .filter(|branch| reach.covers(branch.id))
            .map(|branch| (branch.id.0, codes.work_networks.get(&branch.id)))
            .collect();
        let rules = starting_rules(&session_choices(&state));
        start(rules, &offered, (asked, wanted), origin)
    });
    read.await.unwrap_or(Start::At(asked))
}

/// Of the branches `offered` to an account, where its session starts: `wanted` is the branch
/// `asked` at the sign-in or, without one, the last chosen. A branch chosen now and not
/// allowed is refused; one from another day gives way to one that is.
fn start(
    rules: StartingRules,
    offered: &[Candidate<'_>],
    (asked, wanted): (Option<i64>, Option<i64>),
    origin: Option<IpAddr>,
) -> Start {
    if let Some(asked) = asked {
        match offered.iter().find(|branch| branch.0 == asked) {
            None => return Start::BeyondReach,
            Some(branch) if !rules.may_be_at(*branch, origin) => return Start::OtherNetwork,
            Some(_) => {}
        }
    }
    match rules.starting(offered, wanted, origin) {
        None if !offered.is_empty() => Start::OtherNetwork,
        // The first branch by default is no choice of the account's own (item 53).
        first if wanted.is_none() && first == offered.first().map(|branch| branch.0) => {
            Start::At(None)
        }
        branch => Start::At(branch),
    }
}

/// Whether the library lets a computer at `origin` work at `branch` (item 58).
async fn from_its_network(state: &AppState, branch: i64, origin: Option<IpAddr>) -> bool {
    let state = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let rules = starting_rules(&session_choices(&state));
        if !rules.only_from_network {
            return Some(true);
        }
        let networks = state.inner.opac.catalog.codes().ok()?.work_networks;
        Some(rules.may_be_at((branch, networks.get(&BranchId(branch))), origin))
    });
    // Networks that cannot be read keep the session where it is.
    read.await.ok().flatten().unwrap_or(false)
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
    parts: Parts,
    Form(form): Form<ChangeForm>,
) -> Response {
    let headers = &parts.headers;
    let (Some(id), Some(session)) = (
        cookie(headers, SESSION_COOKIE),
        current_session(&state, headers),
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
    if let Some(branch) = offered.iter().find(|branch| branch.id == form.unidade) {
        if !from_its_network(&state, branch.id, crate::staff::origin(&parts)).await {
            let t = &state.inner.i18n;
            let fact = t.get_with("active-branch-other-network", "branch", &branch.name);
            return refused(&state, fact, &offered, back);
        }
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
    fn a_branch_chosen_at_the_sign_in_is_refused_and_one_from_another_day_gives_way() {
        let network = elzevir_domain::work_network::WorkNetwork::parse("10.2.0.*")
            .unwrap()
            .unwrap();
        let strict = StartingRules {
            by_network: true,
            only_from_network: true,
        };
        let offered = [(1, None), (2, Some(&network))];
        let elsewhere = Some(IpAddr::from([10, 9, 0, 1]));
        let asked = |branch, origin| start(strict, &offered, (branch, branch), origin);
        assert_eq!(asked(Some(2), elsewhere), Start::OtherNetwork);
        assert_eq!(asked(Some(3), elsewhere), Start::BeyondReach);
        let there = Some(IpAddr::from([10, 2, 0, 1]));
        assert_eq!(asked(Some(2), there), Start::At(Some(2)));
        let last = |offered: &[Candidate<'_>]| start(strict, offered, (None, Some(2)), elsewhere);
        assert_eq!(last(&offered), Start::At(Some(1)));
        assert_eq!(last(&offered[1..]), Start::OtherNetwork);
        // The first branch by default is left unsaid, so that the record of the first change
        // names no earlier choice.
        assert_eq!(
            start(strict, &offered, (None, None), elsewhere),
            Start::At(None)
        );
        assert_eq!(
            start(strict, &offered, (None, None), there),
            Start::At(Some(2))
        );
        // An account with no branch to be at still signs in, as before.
        assert_eq!(last(&[]), Start::At(None));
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
