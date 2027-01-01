// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron choosing a new password from a link sent by e-mail
//! (docs/specs/opac/patron-account.md, items 28 to 34).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Form};
use elzevir_app::account_messages::AccountMessage;
use elzevir_app::notices::MailNow;
use elzevir_app::password_recovery::{
    MAX_KEY_TEXT, PasswordRecoveries, RecoveryCommand, RecoveryKey, RecoveryLink, RecoveryOutput,
    key_hash, recipient,
};
use elzevir_app::patrons::check_password_of;
use elzevir_app::staff::hash_password;
use elzevir_web_templates::{NewPasswordStep, OpacPasswordAsk, OpacPasswordNew};
use jiff::Timestamp;
use serde::Deserialize;

use crate::account_messages::tell;
use crate::patron_login::{
    Place, form_token, form_token_matches, password_replaced, with_panel_cookie,
};
use crate::patron_password::refusal_key;
use crate::security::random_token;
use crate::{AppState, render};

/// What password recovery needs: the links, the mail server and the OPAC's public address.
pub(crate) struct Recovery {
    pub(crate) links: Arc<dyn PasswordRecoveries>,
    pub(crate) mail: Arc<dyn MailNow>,
    /// Where the e-mailed link points, without a trailing `/` (item 28).
    pub(crate) address: String,
}

/// The recovery, when the library turned it on, the server has what it needs, and patrons
/// have accounts (item 28).
pub(crate) fn recovery(state: &AppState) -> Option<Arc<Recovery>> {
    state.accounts.as_ref()?;
    let chosen = state.inner.i18n.portal().password_reset;
    chosen.then(|| state.recovery.clone()).flatten()
}

fn ask_page(state: &AppState, sent: bool) -> Response {
    let csrf = form_token();
    let response = render(&OpacPasswordAsk {
        t: &state.inner.i18n,
        csrf: csrf.clone().unwrap_or_default(),
        sent,
    });
    with_panel_cookie(state, response, csrf.as_deref())
}

/// `GET /conta/senha`.
pub(crate) async fn ask_form(State(state): State<AppState>) -> Response {
    if recovery(&state).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    ask_page(&state, false)
}

/// The requests of one address, in 15 minutes, after which its next ones wait (item 30). The
/// computers of a library reach the server by one address, so it is not a small number.
pub(crate) const MOST_ASKED: u32 = 20;

/// Fields of the request form.
#[derive(Deserialize)]
pub(crate) struct AskFields {
    csrf: String,
    who: String,
}

/// `POST /conta/senha`: the same answer whatever the text matched (items 29 and 30).
pub(crate) async fn ask(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    Form(form): Form<AskFields>,
) -> Response {
    let Some(recovery) = recovery(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !form_token_matches(&headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    if let Some(key) = RecoveryKey::parse(&form.who) {
        let counted = key.counted().to_owned();
        let now = Instant::now();
        // Where the address is not known, everybody shares one count.
        let from = peer.map_or_else(String::new, |peer| peer.0.0.ip().to_canonical().to_string());
        let asked = &state.inner.recoveries_asked;
        if asked.begin(&from, now)
            && state
                .inner
                .attempts
                .begin_from(&counted, Place::Recovery, now)
            && let Ok(secret) = random_token()
        {
            let t = &state.inner.i18n;
            let link = format!("{}/conta/senha/nova?chave={secret}", recovery.address);
            let mail = Mail {
                key_hash: key_hash(&secret),
                subject: t.get("opac-password-mail-subject"),
                body: t.get_with("opac-password-mail-body", "link", &link),
            };
            // The answer does not wait for the lookup, the write and the mail, because neither
            // their outcome nor how long they take is shown (item 29); the binary logs a mail
            // that does not go.
            drop(tokio::spawn(send_link(state.clone(), recovery, key, mail)));
        }
    }
    ask_page(&state, true)
}

/// The mail of one request, written before the lookup.
struct Mail {
    key_hash: String,
    subject: String,
    body: String,
}

/// Sends a link to the patron the request matched, if any (items 30 and 31). A mail that
/// does not go takes the link back; the binary logs why.
async fn send_link(
    state: AppState,
    recovery: Arc<Recovery>,
    key: RecoveryKey,
    mail: Mail,
) -> Option<()> {
    let (links, hash) = (Arc::clone(&recovery), mail.key_hash.clone());
    let to = tokio::task::spawn_blocking(move || keep_link(&links, &key, hash))
        .await
        .ok()??;
    let text = (mail.subject, mail.body);
    if state.inner.mail_lane.send(&recovery.mail, to, text).await {
        return Some(());
    }
    // Withdrawing can fail as well; the link then lapses on its own in 2 days.
    let _withdrawn = tokio::task::spawn_blocking(move || {
        recovery.links.apply(RecoveryCommand::Withdraw {
            key_hash: mail.key_hash,
        })
    })
    .await;
    None
}

/// Keeps the link of the patron the request matched and gives the address it goes to.
fn keep_link(recovery: &Recovery, key: &RecoveryKey, key_hash: String) -> Option<String> {
    let now = Timestamp::now();
    let targets = recovery.links.targets(key).ok()?;
    let target = recipient(&targets, now)?;
    let to = target.email.as_deref()?.trim().to_owned();
    recovery
        .links
        .apply(RecoveryCommand::Start {
            patron: target.id,
            key_hash,
            at: now,
        })
        .ok()?;
    Some(to)
}

/// The key of a link in the query string.
#[derive(Deserialize)]
pub(crate) struct KeyQuery {
    #[serde(default)]
    chave: String,
}

/// The patron of a working key, `None` for one that does not work (item 32).
async fn working(recovery: &Arc<Recovery>, key: &str) -> Result<Option<RecoveryLink>, StatusCode> {
    if key.is_empty() || key.len() > MAX_KEY_TEXT {
        return Ok(None);
    }
    let (recovery, hash) = (Arc::clone(recovery), key_hash(key));
    tokio::task::spawn_blocking(move || recovery.links.link(&hash, Timestamp::now()))
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

fn new_page(state: &AppState, step: NewPasswordStep, status: StatusCode) -> Response {
    let mut response = render(&OpacPasswordNew {
        t: &state.inner.i18n,
        step,
    });
    *response.status_mut() = status;
    response
}

fn form_step(state: &AppState, key: String, error: Option<&'static str>) -> Response {
    let csrf = form_token();
    let step = NewPasswordStep::Form {
        csrf: csrf.clone().unwrap_or_default(),
        key,
        error,
    };
    let status = if error.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let response = new_page(state, step, status);
    with_panel_cookie(state, response, csrf.as_deref())
}

/// `GET /conta/senha/nova?chave=...`.
pub(crate) async fn new_form(
    State(state): State<AppState>,
    Query(query): Query<KeyQuery>,
) -> Response {
    let Some(recovery) = recovery(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match working(&recovery, &query.chave).await {
        Ok(Some(_)) => form_step(&state, query.chave, None),
        Ok(None) => new_page(&state, NewPasswordStep::Gone, StatusCode::GONE),
        Err(status) => status.into_response(),
    }
}

/// Fields of the new password form.
#[derive(Deserialize)]
pub(crate) struct NewFields {
    csrf: String,
    chave: String,
    senha: String,
    repetir: String,
}

/// `POST /conta/senha/nova`: the new password, under the rule of item 3 (items 32 and 33).
pub(crate) async fn choose(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NewFields>,
) -> Response {
    let Some(recovery) = recovery(&state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !form_token_matches(&headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let link = match working(&recovery, &form.chave).await {
        Ok(Some(link)) => link,
        Ok(None) => return new_page(&state, NewPasswordStep::Gone, StatusCode::GONE),
        Err(status) => return status.into_response(),
    };
    if form.senha != form.repetir {
        return form_step(&state, form.chave, Some("opac-password-mismatch"));
    }
    if let Err(refusal) = check_password_of(&form.senha, &link.cardnumber, link.cpf.as_ref()) {
        return form_step(&state, form.chave, Some(refusal_key(refusal)));
    }
    let hash = key_hash(&form.chave);
    let links = Arc::clone(&recovery.links);
    // Argon2 and the write are blocking work.
    let done = tokio::task::spawn_blocking(move || {
        let password_hash = hash_password(&form.senha).ok()?;
        links
            .apply(RecoveryCommand::Finish {
                key_hash: hash,
                password_hash,
                at: Timestamp::now(),
            })
            .ok()
    })
    .await;
    match done {
        Ok(Some(RecoveryOutput::Finished(Some(patron)))) => {
            password_replaced(&state, Some(patron), None);
            tell(&state, patron, AccountMessage::PasswordChange).await;
            state
                .inner
                .attempts
                .succeeded_from(&link.cardnumber, Place::Recovery);
            new_page(&state, NewPasswordStep::Done, StatusCode::OK)
        }
        Ok(Some(_)) => new_page(&state, NewPasswordStep::Gone, StatusCode::GONE),
        Ok(None) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
