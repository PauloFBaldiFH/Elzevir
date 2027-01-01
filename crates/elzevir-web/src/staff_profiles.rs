// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/admin/perfis`: the staff profiles and the profile each account follows
//! (docs/specs/operations/staff-profiles.md, item 8).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::{Permission, StaffId, hash_password};
use elzevir_app::staff_profiles::{
    ProfileCommand, ProfileError, ProfileId, ProfileName, ProfileRefusal, StaffMember,
    StaffProfile, StaffProfiles,
};
use elzevir_domain::staff_password::{self, StaffPasswordRefusal};
use elzevir_web_templates::{
    DeskOption, I18n, MemberView, Notice, PermissionBox, ProfileView, StaffProfilesPage,
    UndecidedView,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render, staff_account};

const PATH: &str = "/equipe/admin/perfis";

/// The addresses of the profiles and of the page of each account.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/admin/perfis", get(profiles).post(change))
        .route(
            "/equipe/admin/perfis/contas/{id}",
            get(staff_account::page).post(staff_account::change),
        )
        .route(
            "/equipe/admin/perfis/contas/{id}/alcance",
            post(staff_account::change_reach),
        )
        .route(
            "/equipe/admin/perfis/contas/{id}/emergencia",
            post(staff_account::change_emergency),
        )
}

/// Query string of the page: what the last change did.
#[derive(Deserialize)]
pub(crate) struct ProfilesParams {
    feito: Option<String>,
}

/// The session and the profiles, for who may manage staff accounts.
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn StaffProfiles>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !session.identity.can(Permission::StaffAccounts) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::StaffAccounts,
        ])));
    }
    let Some(profiles) = state.staff_profiles.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, profiles))
}

/// The boxes of a profile. The permission of a module that is off has none, and one the
/// profile already has goes along unseen, so that saving the others does not take it away.
fn boxes(state: &AppState, ticked: &BTreeSet<Permission>) -> Vec<PermissionBox> {
    let t = &state.inner.i18n;
    let there = |permission: Permission| state.modules.has_permission(permission.as_str());
    Permission::ALL
        .iter()
        .filter(|permission| there(**permission) || ticked.contains(permission))
        .map(|permission| PermissionBox {
            value: permission.as_str(),
            label: t.get(&format!("staff-permission-{}", permission.as_str())),
            about: t.get(&format!("staff-permission-about-{}", permission.as_str())),
            checked: ticked.contains(permission),
            hidden: !there(*permission),
        })
        .collect()
}

fn shown(state: &AppState, permissions: &BTreeSet<Permission>) -> String {
    let t = &state.inner.i18n;
    if permissions.is_empty() {
        return t.get("staff-profiles-none");
    }
    Permission::ALL
        .iter()
        .filter(|permission| permissions.contains(permission))
        .filter(|permission| state.modules.has_permission(permission.as_str()))
        .map(|permission| t.get(&format!("staff-permission-{}", permission.as_str())))
        .collect::<Vec<_>>()
        .join(", ")
}

fn member_view(state: &AppState, profiles: &[StaffProfile], member: StaffMember) -> MemberView {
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
        permissions: shown(state, &member.permissions),
        active: member.active,
        emergency: member.emergency,
        login: member.login,
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    profiles: Arc<dyn StaffProfiles>,
    notices: Vec<Notice>,
    status: StatusCode,
    typed: Option<&Typed>,
) -> Response {
    let read = tokio::task::spawn_blocking(move || {
        Ok((
            profiles.profiles()?,
            profiles.members()?,
            profiles.undecided()?,
        ))
    })
    .await;
    let Ok(Ok((stored, members, undecided))) = read.map(|read: Result<_, ProfileError>| read)
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let by_profile = state.second_factor.goes_by_profile();
    let mut response = render(&StaffProfilesPage {
        t,
        csrf: &session.csrf,
        profiles: stored
            .iter()
            .map(|profile| (profile, typed.filter(|typed| typed.profile == profile.id)))
            .map(|(profile, typed)| ProfileView {
                id: profile.id.0,
                name: typed.map_or_else(|| profile.name.clone(), |typed| typed.name.clone()),
                boxes: boxes(
                    state,
                    typed.map_or(&profile.permissions, |typed| &typed.permissions),
                ),
                read: typed
                    .and_then(|typed| typed.read.clone())
                    .unwrap_or_else(|| profile.mark())
                    .as_str()
                    .to_owned(),
                accounts: t.get_with(
                    "staff-profiles-followers",
                    "count",
                    &profile.accounts.to_string(),
                ),
                second_factor: by_profile.then_some(
                    typed
                        .and_then(|typed| typed.second_factor)
                        .unwrap_or(profile.requires_second_factor),
                ),
            })
            .collect(),
        undecided: undecided
            .into_iter()
            .map(|grants| UndecidedView {
                id: grants.profile.0,
                permissions: shown(state, &grants.permissions),
                name: grants.name,
            })
            .collect(),
        blank: boxes(state, &BTreeSet::new()),
        members: members
            .into_iter()
            .map(|member| member_view(state, &stored, member))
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
        Some("aberta") => vec![ok(t.get("staff-account-opened"))],
        Some("senha") => vec![ok(t.get("staff-account-password-set"))],
        Some("desativada") => vec![ok(t.get("staff-account-disabled"))],
        Some("ativada") => vec![ok(t.get("staff-account-enabled"))],
        _ => Vec::new(),
    };
    page(&state, &session, profiles, notices, StatusCode::OK, None).await
}

/// The form of a stored profile as it was sent, shown again when the change is refused.
struct Typed {
    profile: ProfileId,
    name: String,
    permissions: BTreeSet<Permission>,
    /// What its sender had read, so that a second click on "Save" is refused as well.
    read: Option<ReadMark>,
    second_factor: Option<bool>,
}

impl Typed {
    fn of(asked: &Asked) -> Option<Self> {
        match asked {
            Asked::Command(
                ProfileCommand::Save {
                    profile: Some(profile),
                    name,
                    permissions,
                    read,
                    second_factor,
                },
                _,
            ) => Some(Self {
                profile: *profile,
                name: name.as_str().to_owned(),
                permissions: permissions.clone(),
                read: read.clone(),
                second_factor: *second_factor,
            }),
            _ => None,
        }
    }
}

/// What the form asks for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    /// A command for the writer, and the word the page shows after it.
    Command(ProfileCommand, &'static str),
    /// A password to hash before the command can be built (items 13 and 15).
    Password(String, NeedsPassword),
    /// A value the form cannot take, by the key of its message.
    Invalid(&'static str),
}

/// The account command that waits for a hashed password.
#[derive(Debug, PartialEq, Eq)]
enum NeedsPassword {
    /// A new account with this login, following this profile.
    Open(String, ProfileId),
    /// A new password for this account.
    Replace(StaffId),
}

/// The message that refuses a new password (item 26b).
pub(crate) fn password_refusal(refusal: StaffPasswordRefusal) -> &'static str {
    match refusal {
        StaffPasswordRefusal::Length => "staff-account-invalid-password",
        StaffPasswordRefusal::Login => "staff-account-password-is-login",
        StaffPasswordRefusal::Library => "staff-account-password-is-library",
        StaffPasswordRefusal::Common => "staff-account-password-common",
    }
}

/// Reads the form, which repeats `permission`; `None` when it is malformed.
fn read_form(fields: &[(String, String)]) -> Option<(String, Asked)> {
    let (mut csrf, mut action, mut name) = (String::new(), None, None);
    let (mut login, mut password) = (None, None);
    let (mut profile, mut staff, mut read) = (None, None, None);
    let (mut asks_code, mut requires_code) = (false, false);
    let mut permissions = BTreeSet::new();
    for (field, value) in fields {
        match field.as_str() {
            "csrf" => csrf.clone_from(value),
            "action" => action = Some(value.as_str()),
            "name" => name = Some(value.as_str()),
            "login" => login = Some(value.trim()),
            "password" => password = Some(value.as_str()),
            "profile" if value.is_empty() => {}
            "profile" => profile = Some(ProfileId(value.parse().ok()?)),
            "read" => read = ReadMark::sent(value),
            "staff" => staff = Some(StaffId(value.parse().ok()?)),
            "permission" => {
                permissions.insert(Permission::from_name(value)?);
            }
            // An unticked box sends nothing, so the form says that it had one.
            "second-factor-shown" => asks_code = true,
            "second-factor" => requires_code = true,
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
                    read,
                    second_factor: asks_code.then_some(requires_code),
                },
                "salvo",
            ),
            Err(_) => Asked::Invalid("staff-profiles-invalid-name"),
        },
        "remove" => Asked::Command(ProfileCommand::Remove(profile?), "removido"),
        "give" => Asked::Command(
            ProfileCommand::Give {
                staff: staff?,
                profile: profile?,
            },
            "dado",
        ),
        "open" if staff_login_ok(login?) => Asked::Password(
            password?.to_owned(),
            NeedsPassword::Open(login?.to_owned(), profile?),
        ),
        "open" => Asked::Invalid("staff-account-invalid-login"),
        "password" => Asked::Password(password?.to_owned(), NeedsPassword::Replace(staff?)),
        "disable" | "enable" => Asked::Command(
            ProfileCommand::SetActive {
                staff: staff?,
                active: action == Some("enable"),
            },
            if action == Some("enable") {
                "ativada"
            } else {
                "desativada"
            },
        ),
        _ => return None,
    };
    Some((csrf, asked))
}

fn staff_login_ok(login: &str) -> bool {
    elzevir_app::staff::valid_login(login)
}

/// The command `asked` stands for, hashing its password away from the async threads;
/// otherwise the key of the message that refuses it.
async fn command_of(
    asked: Asked,
    profiles: Arc<dyn StaffProfiles>,
    library: String,
) -> Result<(ProfileCommand, &'static str), &'static str> {
    let (password, then) = match asked {
        Asked::Command(command, done) => return Ok((command, done)),
        Asked::Invalid(key) => return Err(key),
        Asked::Password(password, then) => (password, then),
    };
    let (checked, then) = tokio::task::spawn_blocking(move || {
        let login = match &then {
            NeedsPassword::Open(login, _) => login.clone(),
            // An account that is gone is refused by the command itself.
            NeedsPassword::Replace(staff) => profiles
                .members()
                .unwrap_or_default()
                .into_iter()
                .find(|member| member.id == *staff)
                .map(|member| member.login)
                .unwrap_or_default(),
        };
        let checked = staff_password::check(&password, &login, &library)
            .map_err(password_refusal)
            .and_then(|()| hash_password(&password).map_err(|_| "staff-account-invalid-password"));
        (checked, then)
    })
    .await
    .map_err(|_| "staff-account-invalid-password")?;
    let password_hash = checked?;
    Ok(match then {
        NeedsPassword::Open(login, profile) => (
            ProfileCommand::Open {
                login,
                password_hash,
                profile,
            },
            "aberta",
        ),
        NeedsPassword::Replace(staff) => (
            ProfileCommand::SetPassword {
                staff,
                password_hash,
            },
            "senha",
        ),
    })
}

pub(crate) fn refusal_text(t: &I18n, refusal: &ProfileRefusal) -> String {
    let key = refusal.message_key();
    match refusal {
        ProfileRefusal::NameTaken(name) | ProfileRefusal::LoginTaken(name) => {
            t.get_with(key, "name", name)
        }
        ProfileRefusal::InUse(count) => t.get_with(key, "count", &count.to_string()),
        ProfileRefusal::BeyondOwn(missing) => {
            let name = t.get(&format!("staff-permission-{}", missing.as_str()));
            t.get_with(key, "permission", &name)
        }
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
    let typed = Typed::of(&asked);
    let (command, done) = match command_of(asked, Arc::clone(&profiles), t.site_name()).await {
        Ok(command) => command,
        Err(key) => {
            let notices = vec![refused(t.get(key))];
            return page(
                &state,
                &session,
                profiles,
                notices,
                StatusCode::UNPROCESSABLE_ENTITY,
                None,
            )
            .await;
        }
    };
    let (writer, actor) = (Arc::clone(&profiles), session.identity.id);
    match tokio::task::spawn_blocking(move || writer.change(actor, command)).await {
        Ok(Ok(output)) => {
            state.inner.sessions.follow(&output.changed);
            state.inner.sessions.end_accounts(&output.signed_out);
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
            page(&state, &session, profiles, notices, status, typed.as_ref()).await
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
            ("read", "seen"),
            ("permission", "staff_interface"),
            ("permission", "operate_desk"),
        ]))
        .unwrap();
        assert_eq!(csrf, "x");
        assert_eq!(
            asked,
            Asked::Command(
                ProfileCommand::Save {
                    profile: None,
                    name: ProfileName::new("Balcão").unwrap(),
                    permissions: [Permission::StaffInterface, Permission::OperateDesk].into(),
                    read: ReadMark::sent("seen"),
                    second_factor: None,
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
        assert_eq!(
            blank.unwrap().1,
            Asked::Invalid("staff-profiles-invalid-name")
        );
        let opened = read_form(&fields(&[
            ("action", "open"),
            ("login", " eva "),
            ("password", "long enough"),
            ("profile", "3"),
        ]));
        assert_eq!(
            opened.unwrap().1,
            Asked::Password(
                "long enough".to_owned(),
                NeedsPassword::Open("eva".to_owned(), ProfileId(3))
            )
        );
        let replaced = read_form(&fields(&[
            ("action", "password"),
            ("staff", "2"),
            ("password", "short"),
        ]));
        assert_eq!(
            replaced.unwrap().1,
            Asked::Password("short".to_owned(), NeedsPassword::Replace(StaffId(2)))
        );
        let spaced = read_form(&fields(&[
            ("action", "open"),
            ("login", "eva souza"),
            ("password", "long enough"),
            ("profile", "3"),
        ]));
        assert_eq!(
            spaced.unwrap().1,
            Asked::Invalid("staff-account-invalid-login")
        );
        let disabled = read_form(&fields(&[("action", "disable"), ("staff", "2")]));
        assert_eq!(
            disabled.unwrap().1,
            Asked::Command(
                ProfileCommand::SetActive {
                    staff: StaffId(2),
                    active: false
                },
                "desativada"
            )
        );
        assert!(read_form(&fields(&[("action", "remove")])).is_none());
        assert!(read_form(&fields(&[("action", "save"), ("permission", "root")])).is_none());
        assert!(read_form(&fields(&[("action", "give"), ("staff", "x")])).is_none());
        assert!(read_form(&fields(&[("other", "1")])).is_none());
    }
}
