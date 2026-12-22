// SPDX-License-Identifier: GPL-3.0-or-later
//! A signed-in patron changing their own password
//! (docs/specs/opac/patron-account.md, items 59 to 63).
//!
//! Koha: `opac/opac-passwd.pl`.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::account_messages::AccountMessage;
use elzevir_app::own_password::{ChangeRefused, OwnPasswords, PasswordChange, change};
use elzevir_web_templates::{OpacPasswordChange, OwnPasswordStep};
use serde::Deserialize;

use crate::account_messages::tell;
use crate::patron_login::{current_patron, no_store, session_id};
use crate::patron_password::refusal_key;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/conta/senha/trocar", get(form).post(submit))
}

/// The page's port, when signed-in patrons may change their password here (item 59): 404
/// when they may not, 503 when the library's choice cannot be read.
async fn passwords(state: &AppState) -> Result<Arc<dyn OwnPasswords>, StatusCode> {
    let (Some(_), Some(passwords)) = (state.accounts.as_ref(), state.own_passwords.clone()) else {
        return Err(StatusCode::NOT_FOUND);
    };
    if !crate::policy_in_force::read_opac(state)
        .await?
        .password_change()
        .value
    {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(passwords)
}

fn page(state: &AppState, csrf: &str, step: OwnPasswordStep, status: StatusCode) -> Response {
    let mut response = render(&OpacPasswordChange {
        t: &state.inner.i18n,
        csrf,
        step,
    });
    *response.status_mut() = status;
    no_store(response)
}

/// `GET /conta/senha/trocar`.
pub(crate) async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(status) = passwords(&state).await {
        return status.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let step = OwnPasswordStep::Form { error: None };
    page(&state, &session.csrf, step, StatusCode::OK)
}

/// Fields of the form.
#[derive(Deserialize)]
pub(crate) struct ChangeFields {
    csrf: String,
    atual: String,
    senha: String,
    repetir: String,
}

/// `POST /conta/senha/trocar`: the checks of item 61, then the change of item 62.
pub(crate) async fn submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ChangeFields>,
) -> Response {
    let passwords = match passwords(&state).await {
        Ok(passwords) => passwords,
        Err(status) => return status.into_response(),
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let reader = Arc::clone(&passwords);
    let own = match tokio::task::spawn_blocking(move || reader.own_password(patron)).await {
        Ok(Ok(Some(own))) => own,
        Ok(Ok(None)) => return Redirect::to("/conta/entrar").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let refused = |key: &'static str, status| {
        let step = OwnPasswordStep::Form { error: Some(key) };
        page(&state, &session.csrf, step, status)
    };
    let attempts = &state.inner.attempts;
    if attempts.locked(&own.cardnumber, Instant::now()) {
        return refused("opac-login-locked", StatusCode::TOO_MANY_REQUESTS);
    }
    let card = own.cardnumber.clone();
    // Argon2, twice, and the write are blocking work.
    let done = tokio::task::spawn_blocking(move || {
        let form = PasswordChange {
            current: &fields.atual,
            new: &fields.senha,
            repeated: &fields.repetir,
        };
        change(passwords.as_ref(), patron, &own, form)
    })
    .await;
    match done {
        Ok(Ok(())) => {
            attempts.succeeded(&card);
            tell(&state, patron, AccountMessage::PasswordChange).await;
            if let Some(current) = session_id(&headers) {
                state
                    .inner
                    .patron_sessions
                    .end_patron_except(patron, &current);
            }
            page(&state, &session.csrf, OwnPasswordStep::Done, StatusCode::OK)
        }
        Ok(Err(ChangeRefused::WrongCurrent)) => {
            attempts.failed(&card, Instant::now());
            refused(
                "opac-password-wrong-current",
                StatusCode::UNPROCESSABLE_ENTITY,
            )
        }
        Ok(Err(ChangeRefused::Mismatch)) => {
            refused("opac-password-mismatch", StatusCode::UNPROCESSABLE_ENTITY)
        }
        Ok(Err(ChangeRefused::Rule(rule))) => {
            refused(refusal_key(rule), StatusCode::UNPROCESSABLE_ENTITY)
        }
        Ok(Err(ChangeRefused::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
