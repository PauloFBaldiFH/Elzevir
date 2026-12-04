// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/perfis`: the staff profiles and the profile each account follows
//! (docs/specs/operations/staff-profiles.md, item 8).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileRefusal, StaffMember,
    StaffProfile, StaffProfiles,
};
use elzevir_web_templates::{
    DeskOption, I18n, MemberView, Notice, PermissionBox, ProfileView, StaffProfilesPage,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const PATH: &str = "/equipe/admin/perfis";

/// Query string of the page: what the last change did.
#[derive(Deserialize)]
pub(crate) struct ProfilesParams {
    feito: Option<String>,
}

/// The session and the profiles, for who may change the library's settings.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn StaffProfiles>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !session.identity.can(Permission::Administration) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    let Some(profiles) = state.staff_profiles.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, profiles))
}

fn boxes(t: &I18n, ticked: &BTreeSet<Permission>) -> Vec<PermissionBox> {
    Permission::ALL
        .iter()
        .map(|permission| PermissionBox {
            value: permission.as_str(),
            label: t.get(&format!("staff-permission-{}", permission.as_str())),
            checked: ticked.contains(permission),
        })
        .collect()
}

fn shown(t: &I18n, permissions: &BTreeSet<Permission>) -> String {
    if permissions.is_empty() {
        return t.get("staff-profiles-none");
    }
    Permission::ALL
        .iter()
        .filter(|permission| permissions.contains(permission))
        .map(|permission| t.get(&format!("staff-permission-{}", permission.as_str())))
        .collect::<Vec<_>>()
        .join(", ")
}

fn member_view(t: &I18n, profiles: &[StaffProfile], member: StaffMember) -> MemberView {
    MemberView {
        id: member.id.0,
        own: member.profile.is_none(),
        profiles: profiles
            .iter()
            .map(|profile| DeskOption {
                id: profile.id.0,
                name: profile.name.clone(),
                selected: member.profile == Some(profile.id),
            })
            .collect(),
        permissions: shown(t, &member.permissions),
        login: member.login,
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    profiles: Arc<dyn StaffProfiles>,
    notices: Vec<Notice>,
    status: StatusCode,
) -> Response {
    let read =
        tokio::task::spawn_blocking(move || Ok((profiles.profiles()?, profiles.members()?))).await;
    let Ok(Ok((stored, members))) = read.map(|read: Result<_, ProfileError>| read) else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let mut response = render(&StaffProfilesPage {
        t,
        csrf: &session.csrf,
        profiles: stored
            .iter()
            .map(|profile| ProfileView {
                id: profile.id.0,
                name: profile.name.clone(),
                boxes: boxes(t, &profile.permissions),
                accounts: t.get_with(
                    "staff-profiles-followers",
                    "count",
                    &profile.accounts.to_string(),
                ),
            })
            .collect(),
        blank: boxes(t, &BTreeSet::new()),
        members: members
            .into_iter()
            .map(|member| member_view(t, &stored, member))
            .collect(),
        notices,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// `GET /equipe/admin/perfis`.
pub(crate) async fn profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ProfilesParams>,
) -> Response {
    let (session, profiles) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notices = match params.feito.as_deref() {
        Some("salvo") => vec![ok(t.get("staff-profiles-saved"))],
        Some("removido") => vec![ok(t.get("staff-profiles-removed"))],
        Some("dado") => vec![ok(t.get("staff-profiles-given"))],
        _ => Vec::new(),
    };
    page(&state, &session, profiles, notices, StatusCode::OK).await
}

/// What the form asks for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// A command for the writer, and the word the page shows after it.
    Command(ProfileCommand, &'static str),
    /// A name that cannot be a profile's.
    BadName,
}

/// Reads the form, which repeats `permission`; `None` when it is malformed.
fn read_form(fields: &[(String, String)]) -> Option<(String, Asked)> {
    let (mut csrf, mut action, mut name) = (String::new(), None, None);
    let (mut profile, mut staff) = (None, None);
    let mut permissions = BTreeSet::new();
    for (field, value) in fields {
        match field.as_str() {
            "csrf" => csrf.clone_from(value),
            "action" => action = Some(value.as_str()),
            "name" => name = Some(value.as_str()),
            "profile" if value.is_empty() => {}
            "profile" => profile = Some(ProfileId(value.parse().ok()?)),
            "staff" => staff = Some(StaffId(value.parse().ok()?)),
            "permission" => {
                permissions.insert(Permission::from_name(value)?);
            }
            _ => return None,
        }
    }
    let asked = match action? {
        "save" => match ProfileName::new(name?) {
            Ok(name) => Asked::Command(
                ProfileCommand::Save {
                    profile,
                    name,
                    permissions,
                },
                "salvo",
            ),
            Err(_) => Asked::BadName,
        },
        "remove" => Asked::Command(ProfileCommand::Remove(profile?), "removido"),
        "give" => Asked::Command(
            ProfileCommand::Give {
                staff: staff?,
                profile: profile?,
            },
            "dado",
        ),
        _ => return None,
    };
    Some((csrf, asked))
}

fn refusal_text(t: &I18n, refusal: &ProfileRefusal) -> String {
    let key = refusal.message_key();
    match refusal {
        ProfileRefusal::NameTaken(name) => t.get_with(key, "name", name),
        ProfileRefusal::InUse(count) => t.get_with(key, "count", &count.to_string()),
        _ => t.get(key),
    }
}

/// `POST /equipe/admin/perfis`: saves, removes or gives a profile, then shows the page
/// again; the open sessions of the changed accounts follow at once (item 7).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, profiles) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some((csrf, asked)) = read_form(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let (command, done) = match asked {
        Asked::Command(command, done) => (command, done),
        Asked::BadName => {
            let notices = vec![refused(t.get("staff-profiles-invalid-name"))];
            return page(
                &state,
                &session,
                profiles,
                notices,
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await;
        }
    };
    let (writer, actor) = (Arc::clone(&profiles), session.identity.id);
    match tokio::task::spawn_blocking(move || writer.change(actor, command)).await {
        Ok(Ok(output)) => {
            state.inner.sessions.follow(&output.changed);
            Redirect::to(&format!("{PATH}?feito={done}")).into_response()
        }
        Ok(Err(ProfileError::Refused(refusal))) => {
            let notices = vec![refused(refusal_text(t, &refusal))];
            let status = if matches!(
                refusal,
                ProfileRefusal::UnknownAccount | ProfileRefusal::UnknownProfile
            ) {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::CONFLICT
            };
            page(&state, &session, profiles, notices, status).await
        }
        Ok(Err(ProfileError::Busy | ProfileError::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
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
    fn the_form_reads_each_action_and_refuses_anything_else() {
        let (csrf, asked) = read_form(&fields(&[
            ("csrf", "x"),
            ("action", "save"),
            ("profile", ""),
            ("name", " Balcão "),
            ("permission", "staff_interface"),
            ("permission", "circulation"),
        ]))
        .unwrap();
        assert_eq!(csrf, "x");
        assert_eq!(
            asked,
            Asked::Command(
                ProfileCommand::Save {
                    profile: None,
                    name: ProfileName::new("Balcão").unwrap(),
                    permissions: [Permission::StaffInterface, Permission::Circulation].into(),
                },
                "salvo"
            )
        );
        let give = read_form(&fields(&[
            ("action", "give"),
            ("staff", "2"),
            ("profile", "3"),
        ]));
        assert_eq!(
            give.unwrap().1,
            Asked::Command(
                ProfileCommand::Give {
                    staff: StaffId(2),
                    profile: ProfileId(3)
                },
                "dado"
            )
        );
        let blank = read_form(&fields(&[("action", "save"), ("name", "  ")]));
        assert_eq!(blank.unwrap().1, Asked::BadName);
        assert!(read_form(&fields(&[("action", "remove")])).is_none());
        assert!(read_form(&fields(&[("action", "save"), ("permission", "root")])).is_none());
        assert!(read_form(&fields(&[("action", "give"), ("staff", "x")])).is_none());
        assert!(read_form(&fields(&[("other", "1")])).is_none());
    }
}
