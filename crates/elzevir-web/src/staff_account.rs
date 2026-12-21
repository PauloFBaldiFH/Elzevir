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
    ProfileError, ProfileRefusal, ReportBranch, StaffMember, StaffProfiles,
};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::{BranchBox, Notice, StaffAccountPage};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, I18n, render};

/// Query string of the page: what the last change did.
#[derive(Deserialize)]
pub(crate) struct AccountParams {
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
        (None, None) => Vec::new(),
        (granted, revoked) => vec![ok(saved(t, granted.unwrap_or(0), revoked.unwrap_or(0)))],
    };
    let shown = Shown {
        ticked: None,
        revoking: Vec::new(),
        notices,
        status: StatusCode::OK,
    };
    show(&state, &session, profiles, StaffId(id), shown).await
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
    let names = Arc::clone(&profiles);
    let Ok(Ok(profile_list)) = tokio::task::spawn_blocking(move || names.profiles()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let (member, branches) = match read(profiles, staff).await {
        Ok(Some(read)) => read,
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
