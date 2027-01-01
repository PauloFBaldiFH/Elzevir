// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/perfis/contas/{id}`: one staff account and its report branches
//! (docs/specs/operations/staff-profiles.md, items 31 to 37).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileRefusal, Reach, ReportBranch, StaffMember, StaffProfiles,
};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BranchBox, Notice, ReachView, StaffAccountPage};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, I18n, render};

/// Query string of the page: what the last change did.
#[derive(Deserialize)]
pub(crate) struct AccountParams {
    #[serde(default)]
    feito: Option<String>,
    concedidas: Option<u64>,
    revogadas: Option<u64>,
}

/// What the page shows besides the account itself.
struct Shown {
    /// The ticked boxes, when they are not the grants (a revocation waiting).
    ticked: Option<BTreeSet<BranchId>>,
    /// Branch names a change would revoke.
    revoking: Vec<String>,
    notices: Vec<Notice>,
    /// The address of an invitation just made, told once.
    invitation: Option<String>,
    status: StatusCode,
}

/// `GET /equipe/admin/perfis/contas/{id}`.
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<AccountParams>,
) -> Response {
    let (session, profiles) = match crate::staff_profiles::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = match (params.concedidas, params.revogadas) {
        (None, None) if params.feito.as_deref() == Some("alcance") => {
            vec![ok(t.get("staff-reach-saved"))]
        }
        (None, None) if params.feito.as_deref() == Some("emergencia") => {
            vec![ok(t.get("staff-emergency-saved"))]
        }
        (None, None) => match params.feito.as_deref() {
            Some("desligada") => vec![ok(t.get("staff-link-undone"))],
            Some("codigo") => vec![ok(t.get("second-factor-removed"))],
            Some("convite-cancelado") => vec![ok(t.get("staff-invitation-taken-back"))],
            _ => Vec::new(),
        },
        (granted, revoked) => vec![ok(saved(t, granted.unwrap_or(0), revoked.unwrap_or(0)))],
    };
    let page = format!("/equipe/admin/perfis/contas/{id}");
    let invitation = match crate::after_post::take(&state, &headers, &session, &page) {
        Some(crate::after_post::Kept::Invitation(address)) => Some(address),
        _ => None,
    };
    let shown = Shown {
        ticked: None,
        revoking: Vec::new(),
        notices,
        invitation,
        status: StatusCode::OK,
    };
    show(&state, &session, profiles, StaffId(id), shown).await
}

/// The page of `staff`, saying in `why` the reason nothing changed in how it enters.
pub(crate) async fn refused_change(
    state: &AppState,
    session: &ActiveSession,
    staff: StaffId,
    why: String,
) -> Response {
    let Some(profiles) = state.staff_profiles.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let shown = Shown {
        ticked: None,
        revoking: Vec::new(),
        notices: vec![refused(why)],
        invitation: None,
        status: StatusCode::CONFLICT,
    };
    show(state, session, profiles, staff, shown).await
}

fn saved(t: &I18n, granted: u64, revoked: u64) -> String {
    t.get_numbers(
        "staff-report-branches-saved",
        &[("granted", granted), ("revoked", revoked)],
    )
}

async fn read(
    profiles: Arc<dyn StaffProfiles>,
    staff: StaffId,
) -> Result<Option<(StaffMember, Vec<ReportBranch>)>, ()> {
    match tokio::task::spawn_blocking(move || profiles.report_branches(staff)).await {
        Ok(Ok(read)) => Ok(read),
        _ => Err(()),
    }
}

async fn show(
    state: &AppState,
    session: &ActiveSession,
    profiles: Arc<dyn StaffProfiles>,
    staff: StaffId,
    shown: Shown,
) -> Response {
    let reader = Arc::clone(&profiles);
    let read_both =
        tokio::task::spawn_blocking(move || Ok((reader.profiles()?, reader.reach(staff)?))).await;
    let Ok(Ok((profile_list, reach))) = read_both.map(|read: Result<_, ProfileError>| read) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (member, branches) = match read(profiles, staff).await {
        Ok(Some(read)) => read,
        // The account of another system has a page of its own, which says so when it is not one.
        Ok(None) if state.modules.staff_api().is_some() => {
            return Redirect::to(&crate::staff_api::page_of(staff)).into_response();
        }
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let granted = branches.iter().filter(|branch| branch.granted).count();
    let profile = member
        .profile
        .and_then(|id| profile_list.iter().find(|profile| profile.id == id))
        .map_or_else(
            || t.get("staff-profiles-own"),
            |profile| profile.name.clone(),
        );
    let mut response = render(&StaffAccountPage {
        t,
        csrf: &session.csrf,
        id: member.id.0,
        login: member.login.clone(),
        profile,
        standing: t.get(if member.active {
            "staff-account-active"
        } else {
            "staff-account-inactive"
        }),
        emergency: member.emergency,
        way_in: member.is_way_in(),
        sign_in: crate::institutional_login::part_of(state, staff, shown.invitation).await,
        code: crate::second_factor::part_of(state, session, staff).await,
        reach: reach_view(t, &reach, &branches, session.identity.id == member.id),
        scope: t.get_with("staff-report-branches-scope", "count", &granted.to_string()),
        without_circulation: (!member.permissions.contains(&Permission::OperateDesk))
            .then(|| t.get("staff-report-branches-no-circulation")),
        own: (session.identity.id == member.id).then(|| t.get("staff-report-branches-own-account")),
        branches: branches
            .into_iter()
            .map(|branch| BranchBox {
                ticked: shown
                    .ticked
                    .as_ref()
                    .map_or(branch.granted, |ticked| ticked.contains(&branch.id)),
                id: branch.id.0,
                name: branch.name,
            })
            .collect(),
        revoking: shown.revoking,
        notices: shown.notices,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = shown.status;
    }
    response
}

/// Where the account works and the form that changes it; `None` when the institution has one
/// branch or none and the account is not limited, so there is nothing to choose (item 42a).
fn reach_view(t: &I18n, reach: &Reach, branches: &[ReportBranch], own: bool) -> Option<ReachView> {
    let limited = *reach != Reach::Everywhere;
    if branches.len() < 2 && !limited {
        return None;
    }
    let held: Vec<&str> = branches
        .iter()
        .filter(|branch| limited && reach.covers(branch.id))
        .map(|branch| branch.name.as_str())
        .collect();
    Some(ReachView {
        now: if !limited {
            t.get("staff-reach-now-everywhere")
        } else if held.is_empty() {
            t.get("staff-reach-nowhere")
        } else {
            t.get_with("staff-reach-holds-at", "branches", &held.join(", "))
        },
        limited,
        branches: branches
            .iter()
            .map(|branch| BranchBox {
                id: branch.id.0,
                name: branch.name.clone(),
                ticked: limited && reach.covers(branch.id),
            })
            .collect(),
        own: own.then(|| t.get("staff-reach-own")),
    })
}

/// The reach a form asks for, with its token; `None` when it is malformed.
fn read_reach(fields: &[(String, String)]) -> Option<(String, Reach)> {
    let (mut csrf, mut only) = (None, None);
    let mut ticked = BTreeSet::new();
    for (name, value) in fields {
        match (name.as_str(), value.as_str()) {
            ("csrf", _) => csrf = Some(value.clone()),
            ("reach", "everywhere") => only = Some(false),
            ("reach", "only") => only = Some(true),
            ("branch", _) => {
                ticked.insert(BranchId(value.parse().ok()?));
            }
            _ => return None,
        }
    }
    let reach = if only? {
        Reach::Only(ticked)
    } else {
        Reach::Everywhere
    };
    Some((csrf?, reach))
}

/// `POST /equipe/admin/perfis/contas/{id}/alcance`: sets the branches where the account
/// works (item 42a). It takes effect at once: the next page of an open session offers only
/// them, and the writer asks the reach of every command.
pub(crate) async fn change_reach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, profiles) = match crate::staff_profiles::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, reach)) = read_reach(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let staff = StaffId(id);
    let (writer, actor) = (Arc::clone(&profiles), session.identity.id);
    let command = ProfileCommand::SetReach { staff, reach };
    let saved = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let t = &state.inner.i18n;
    match saved {
        Ok(Ok(_)) => Redirect::to(&format!(
            "/equipe/admin/perfis/contas/{id}?feito=alcance#reach"
        ))
        .into_response(),
        Ok(Err(ProfileError::Refused(ProfileRefusal::UnknownAccount))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(ProfileError::Refused(refusal))) => {
            let shown = Shown {
                ticked: None,
                revoking: Vec::new(),
                notices: vec![refused(t.get(match refusal {
                    // The whole form is one change: nothing of it was saved.
                    ProfileRefusal::UnknownBranch => "staff-reach-branch-gone",
                    _ => refusal.message_key(),
                }))],
                invitation: None,
                status: StatusCode::CONFLICT,
            };
            show(&state, &session, profiles, staff, shown).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Fields of the emergency access form.
#[derive(Deserialize)]
pub(crate) struct EmergencyForm {
    csrf: String,
    /// `mark` or `unmark`.
    action: String,
}

/// `POST /equipe/admin/perfis/contas/{id}/emergencia`: marks the account as emergency access,
/// or takes the mark away (items 62 to 67).
pub(crate) async fn change_emergency(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<EmergencyForm>,
) -> Response {
    let (session, profiles) = match crate::staff_profiles::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let emergency = match form.action.as_str() {
        "mark" => true,
        "unmark" => false,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let staff = StaffId(id);
    let (writer, actor) = (Arc::clone(&profiles), session.identity.id);
    let command = ProfileCommand::SetEmergency { staff, emergency };
    match tokio::task::spawn_blocking(move || writer.change(actor, command)).await {
        Ok(Ok(_)) => Redirect::to(&format!(
            "/equipe/admin/perfis/contas/{id}?feito=emergencia#emergency"
        ))
        .into_response(),
        Ok(Err(ProfileError::Refused(ProfileRefusal::UnknownAccount))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(ProfileError::Refused(refusal))) => {
            let shown = Shown {
                ticked: None,
                revoking: Vec::new(),
                notices: vec![refused(state.inner.i18n.get(refusal.message_key()))],
                invitation: None,
                status: StatusCode::CONFLICT,
            };
            show(&state, &session, profiles, staff, shown).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What the form asks: the token, the ticked branches and whether a revocation is confirmed.
fn read_form(fields: &[(String, String)]) -> Option<(String, BTreeSet<BranchId>, bool)> {
    let mut csrf = None;
    let mut ticked = BTreeSet::new();
    let mut confirmed = false;
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => csrf = Some(value.clone()),
            "branch" => {
                ticked.insert(BranchId(value.parse().ok()?));
            }
            "confirm" => confirmed = value == "1",
            _ => return None,
        }
    }
    Some((csrf?, ticked, confirmed))
}

/// `POST /equipe/admin/perfis/contas/{id}`: one command per branch that changed; a
/// revocation waits for its confirmation (item 33).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, profiles) = match crate::staff_profiles::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, ticked, confirmed)) = read_form(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let staff = StaffId(id);
    let (member, branches) = match read(Arc::clone(&profiles), staff).await {
        Ok(Some(read)) => read,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let held: BTreeSet<BranchId> = branches
        .iter()
        .filter(|branch| branch.granted)
        .map(|branch| branch.id)
        .collect();
    let revoked: Vec<&ReportBranch> = branches
        .iter()
        .filter(|branch| branch.granted && !ticked.contains(&branch.id))
        .collect();
    if !revoked.is_empty() && !confirmed {
        let shown = Shown {
            revoking: revoked.iter().map(|branch| branch.name.clone()).collect(),
            ticked: Some(ticked),
            notices: Vec::new(),
            invitation: None,
            status: StatusCode::OK,
        };
        return show(&state, &session, profiles, staff, shown).await;
    }
    let changes: Vec<(BranchId, bool)> = ticked
        .difference(&held)
        .map(|branch| (*branch, true))
        .chain(revoked.iter().map(|branch| (branch.id, false)))
        .collect();
    let (writer, actor, login) = (Arc::clone(&profiles), session.identity.id, member.login);
    let Ok(outcomes) = tokio::task::spawn_blocking(move || {
        changes
            .into_iter()
            .map(|(branch, grant)| {
                (
                    grant,
                    writer.set_report_branch(actor, &login, branch, grant),
                )
            })
            .collect::<Vec<_>>()
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let (mut granted, mut revoked_now, mut notices) = (0_u64, 0_u64, Vec::new());
    for (grant, outcome) in outcomes {
        match outcome {
            Ok(()) if grant => granted += 1,
            Ok(()) => revoked_now += 1,
            Err(ProfileError::Refused(
                refusal @ (ProfileRefusal::OwnReportBranch | ProfileRefusal::UnknownBranch),
            )) => {
                let text = refused(t.get(refusal.message_key()));
                if !notices.contains(&text) {
                    notices.push(text);
                }
            }
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
    if notices.is_empty() {
        return Redirect::to(&format!(
            "/equipe/admin/perfis/contas/{id}?concedidas={granted}&revogadas={revoked_now}"
        ))
        .into_response();
    }
    notices.insert(0, ok(saved(t, granted, revoked_now)));
    let shown = Shown {
        ticked: None,
        revoking: Vec::new(),
        notices,
        invitation: None,
        status: StatusCode::CONFLICT,
    };
    show(&state, &session, profiles, staff, shown).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn the_form_reads_the_ticked_branches_and_refuses_anything_else() {
        let read = read_form(&fields(&[("csrf", "t"), ("branch", "2"), ("branch", "5")]));
        assert_eq!(
            read,
            Some(("t".to_owned(), [BranchId(2), BranchId(5)].into(), false))
        );
        let confirmed = read_form(&fields(&[("csrf", "t"), ("confirm", "1")]));
        assert_eq!(confirmed, Some(("t".to_owned(), BTreeSet::new(), true)));
        assert_eq!(read_form(&fields(&[("csrf", "t"), ("branch", "x")])), None);
        assert_eq!(read_form(&fields(&[("csrf", "t"), ("other", "1")])), None);
        assert_eq!(read_form(&fields(&[("branch", "2")])), None);
    }
}
