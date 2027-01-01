// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/minha-senha`: a staff member changes their own password
//! (docs/specs/operations/staff-profiles.md, item 15b). Everything here is of whoever is
//! signed in: no address or field names another account.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Form, Router, routing::get};
use elzevir_app::staff::hash_password;
use elzevir_app::staff_profiles::{ProfileCommand, StaffProfiles};
use elzevir_domain::staff_password;
use elzevir_web_templates::StaffOwnPassword;
use serde::Deserialize;

use crate::institutional_login::refuses_password_of;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{
    PasswordRefused, SESSION_COOKIE, check_password, cookie, current_session, origin, wait_text,
};
use crate::staff_profiles::password_refusal;
use crate::{AppState, render};

pub(crate) const PATH: &str = "/equipe/minha-senha";

pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/minha-senha", get(form).post(change))
}

/// Whether the account can change its password here: every account can, where the accounts are
/// kept.
pub(crate) fn offered(state: &AppState, _: &ActiveSession) -> bool {
    state.staff_profiles.is_some()
}

type Opened = (ActiveSession, Arc<dyn StaffProfiles>);

fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let session = current_session(state, headers)
        .ok_or_else(|| Box::new(Redirect::to("/equipe/login").into_response()))?;
    let profiles = state
        .staff_profiles
        .clone()
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))?;
    Ok((session, profiles))
}

#[derive(Deserialize)]
struct Done {
    feito: Option<String>,
}

async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok((session, _)) => session,
        Err(response) => return *response,
    };
    // Who enters only by the institution's login has no use for a password kept here
    // (institutional-login.md, item 33).
    match refuses_password_of(&state, session.identity.id).await {
        Some(true) => elsewhere(&state, &session, StatusCode::OK),
        Some(false) => {
            let changed = done.feito.is_some();
            page(&state, &session, changed, None, StatusCode::OK)
        }
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    changed: bool,
    refused: Option<String>,
    status: StatusCode,
) -> Response {
    let html = render(&StaffOwnPassword {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        login: &session.identity.login,
        changed,
        refused,
        elsewhere: false,
    });
    (status, crate::patron_login::no_store(html)).into_response()
}

/// The page of who enters by the institution's login alone: where their password is changed.
fn elsewhere(state: &AppState, session: &ActiveSession, status: StatusCode) -> Response {
    let html = render(&StaffOwnPassword {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        login: &session.identity.login,
        changed: false,
        refused: None,
        elsewhere: true,
    });
    (status, crate::patron_login::no_store(html)).into_response()
}

/// The form, whose fields have no name in the browser's words, so they are ours.
#[derive(Deserialize)]
struct Fields {
    csrf: String,
    atual: String,
    senha: String,
    repetir: String,
}

/// `POST /equipe/minha-senha`. The new password is checked first, because it says nothing of
/// the one in use; the one in use counts as a sign-in does, so an open session cannot be used
/// to guess it.
///
/// Koha: `members/member-password.pl`, the page where whoever manages accounts sets one.
async fn change(
    State(state): State<AppState>,
    parts: Parts,
    Form(typed): Form<Fields>,
) -> Response {
    let (session, profiles) = match open(&state, &parts.headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let refuse = |text: String, status| page(&state, &session, false, Some(text), status);
    let wrong = StatusCode::UNPROCESSABLE_ENTITY;
    if typed.senha != typed.repetir {
        return refuse(t.get("own-password-differ"), wrong);
    }
    if typed.senha == typed.atual {
        return refuse(t.get("own-password-unchanged"), wrong);
    }
    let (login, staff) = (session.identity.login.as_str(), session.identity.id);
    if let Err(refusal) = staff_password::check(&typed.senha, login, &t.site_name()) {
        return refuse(t.get(password_refusal(refusal)), wrong);
    }
    match check_password(&state, (login, typed.atual), origin(&parts)).await {
        Ok(identity) if identity.id == staff => {}
        Ok(_) | Err(PasswordRefused::NotStaff | PasswordRefused::Disabled) => {
            return StatusCode::FORBIDDEN.into_response();
        }
        Err(PasswordRefused::Waiting(left)) => {
            let text = format!(
                "{} {}",
                t.get("own-password-waiting"),
                wait_text(&state, left)
            );
            return refuse(text, StatusCode::TOO_MANY_REQUESTS);
        }
        Err(PasswordRefused::ByInstitution) => return elsewhere(&state, &session, wrong),
        Err(PasswordRefused::Wrong(_)) => return refuse(t.get("own-password-wrong"), wrong),
        Err(PasswordRefused::Unavailable) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    }
    let new = typed.senha;
    let done = tokio::task::spawn_blocking(move || {
        let password_hash = hash_password(&new).map_err(drop)?;
        let command = ProfileCommand::ChangeOwnPassword {
            staff,
            password_hash,
        };
        profiles.change(staff, command).map_err(drop)
    })
    .await;
    if !matches!(done, Ok(Ok(_))) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let here = cookie(&parts.headers, SESSION_COOKIE);
    state.inner.sessions.end_others(staff, here.as_deref());
    Redirect::to(&format!("{PATH}?feito=1")).into_response()
}
