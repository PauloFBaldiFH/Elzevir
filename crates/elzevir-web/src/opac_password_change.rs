// SPDX-License-Identifier: GPL-3.0-or-later
//! A signed-in patron changing their own password
//! (docs/specs/opac/patron-account.md, items 59 to 63), also when the staff set it and the
//! library asks for another one (items 84 to 90).
//!
//! Koha: `opac/opac-passwd.pl` and `opac/opac-reset-password.pl`.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::account_messages::AccountMessage;
use elzevir_app::own_password::{ChangeRefused, OwnPassword, OwnPasswords, PasswordChange, change};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{OpacPasswordChange, OwnPasswordStep};
use serde::Deserialize;

use crate::account_messages::tell;
use crate::patron_login::{Place, current_patron, no_store, password_replaced, session_id};
use crate::patron_password::refusal_key;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PAGE, get(form).post(submit))
}

/// Where the patron changes the password.
const PAGE: &str = "/conta/senha/trocar";

/// Whether the page serves the patron: always when they have to change the password, and
/// otherwise when signed-in patrons may change it here (item 59). 404 when it does not, 503
/// when the library's choice cannot be read.
async fn serves(state: &AppState, must_change: bool) -> Result<(), StatusCode> {
    if must_change
        || crate::policy_in_force::read_opac(state)
            .await?
            .password_change()
            .value
    {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

fn passwords(state: &AppState) -> Option<Arc<dyn OwnPasswords>> {
    state.accounts.as_ref()?;
    state.own_passwords.clone()
}

/// The patron's password data; `Ok(None)` when the patron is gone.
async fn own_password(
    passwords: Arc<dyn OwnPasswords>,
    patron: PatronId,
) -> Result<Option<OwnPassword>, Response> {
    match tokio::task::spawn_blocking(move || passwords.own_password(patron)).await {
        Ok(Ok(own)) => Ok(own),
        // Not knowing is never taken as nothing to change.
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// Whether `patron` has to choose another password before using the account (item 84).
async fn must_change(state: &AppState, patron: PatronId) -> Result<bool, Response> {
    let Some(passwords) = passwords(state) else {
        return Ok(false);
    };
    let own = own_password(passwords, patron).await?;
    Ok(own.is_some_and(|own| own.must_change))
}

/// Whether the address stays open to a patron who has to choose another password (item 85):
/// the page where they do it, signing in and out, and what is for people who are not signed
/// in.
fn stays_open(path: &str) -> bool {
    const OPEN: [&str; 5] = [
        PAGE,
        "/conta/entrar",
        "/conta/sair",
        "/conta/senha",
        "/conta/senha/nova",
    ];
    OPEN.contains(&path)
        || path.starts_with("/conta/entrar/")
        || path == "/conta/cadastro"
        || path.starts_with("/conta/cadastro/")
}

/// Closes the account to a patron whose password the staff set, until they choose another
/// one, while the library asks for that (items 85 and 88).
///
/// Koha: `C4::Auth::checkauth` (`password_expired`)
pub(crate) async fn gate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if let Some(service) = path.strip_prefix("/api/v1/patron/") {
        // Signing in and out, and who the patron is, stay open.
        if service == "account" || service.starts_with("tokens") {
            return next.run(request).await;
        }
        let Some((_, patron)) = crate::api::bearer(&state, request.headers()) else {
            return next.run(request).await;
        };
        let (status, error) = match must_change(&state, patron.id).await {
            Ok(false) => return next.run(request).await,
            Ok(true) => (StatusCode::FORBIDDEN, "password_change_required"),
            Err(_) => (StatusCode::SERVICE_UNAVAILABLE, "unavailable"),
        };
        return no_store(crate::api::error(status, error));
    }
    if (path != "/conta" && !path.starts_with("/conta/")) || stays_open(path) {
        return next.run(request).await;
    }
    let Some(session) = current_patron(&state, request.headers()) else {
        return next.run(request).await;
    };
    let sessions = &state.inner.patron_sessions;
    if session_id(request.headers()).is_some_and(|id| sessions.by_provider(&id)) {
        // Who the institution proved used no password of here
        // (docs/specs/operations/institutional-login.md, item 29).
        return next.run(request).await;
    }
    match must_change(&state, session.identity.id).await {
        Ok(true) => {
            let to = Redirect::to(PAGE).into_response();
            if request.method() == Method::GET {
                no_store(to)
            } else {
                to
            }
        }
        Ok(false) => next.run(request).await,
        Err(response) => no_store(response),
    }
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
    if passwords(&state).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let must_change = match must_change(&state, session.identity.id).await {
        Ok(must_change) => must_change,
        Err(response) => return no_store(response),
    };
    if let Err(status) = serves(&state, must_change).await {
        return status.into_response();
    }
    let step = OwnPasswordStep::Form {
        error: None,
        must_change,
    };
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
    let Some(passwords) = passwords(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let own = match own_password(Arc::clone(&passwords), patron).await {
        Ok(Some(own)) => own,
        Ok(None) => return Redirect::to("/conta/entrar").into_response(),
        Err(response) => return response,
    };
    let must_change = own.must_change;
    if let Err(status) = serves(&state, must_change).await {
        return status.into_response();
    }
    let refused = |key: &'static str, status| {
        let step = OwnPasswordStep::Form {
            error: Some(key),
            must_change,
        };
        page(&state, &session.csrf, step, status)
    };
    let attempts = &state.inner.attempts;
    if !attempts.begin_from(&own.cardnumber, Place::Session, Instant::now()) {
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
    if !matches!(done, Ok(Ok(()) | Err(ChangeRefused::WrongCurrent))) {
        // The current password was right, or nobody looked at it.
        attempts.unjudged_from(&card, Place::Session);
    }
    match done {
        Ok(Ok(())) => {
            attempts.succeeded_from(&card, Place::Session);
            tell(&state, patron, AccountMessage::PasswordChange).await;
            password_replaced(&state, Some(patron), session_id(&headers).as_deref());
            page(&state, &session.csrf, OwnPasswordStep::Done, StatusCode::OK)
        }
        Ok(Err(ChangeRefused::WrongCurrent)) => refused(
            "opac-password-wrong-current",
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        Ok(Err(ChangeRefused::Mismatch)) => {
            refused("opac-password-mismatch", StatusCode::UNPROCESSABLE_ENTITY)
        }
        Ok(Err(ChangeRefused::Unchanged)) => {
            refused("opac-password-unchanged", StatusCode::UNPROCESSABLE_ENTITY)
        }
        Ok(Err(ChangeRefused::Rule(rule))) => {
            refused(refusal_key(rule), StatusCode::UNPROCESSABLE_ENTITY)
        }
        Ok(Err(ChangeRefused::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stays_open;

    #[test]
    fn only_the_change_of_the_password_stays_open() {
        for open in [
            "/conta/senha/trocar",
            "/conta/entrar",
            "/conta/sair",
            "/conta/senha/nova",
            "/conta/cadastro/confirmar",
        ] {
            assert!(stays_open(open), "{open}");
        }
        for closed in [
            "/conta",
            "/conta/renovar",
            "/conta/privacidade",
            "/conta/politica",
            "/conta/cadastros",
        ] {
            assert!(!stays_open(closed), "{closed}");
        }
    }
}
