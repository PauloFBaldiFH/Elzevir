// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron signing in to the OPAC, their session and their account page
//! (docs/specs/opac/patron-account.md, items 5 to 12).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::identity::{IdentityProvider, Proof};
use elzevir_app::patron_account::{PatronIdentity, PatronLoginRefused};
use elzevir_domain::opac_policy::SignInWith;
use elzevir_domain::patron::{Cpf, PatronId};
use elzevir_web_templates::{OpacLogin, PatronPanel};
use serde::Deserialize;

use crate::security::{random_token, tokens_match};
use crate::session::Live;
use crate::staff::{cookie, expired_cookie, session_cookie, set_cookie};
use crate::{AppState, render};

/// The patron's session cookie, apart from the staff's (spec, item 9).
const SESSION_COOKIE: &str = "elzevir_patron";
/// The anti-forgery cookie of the sign-in form.
const LOGIN_CSRF_COOKIE: &str = "elzevir_patron_csrf";

/// A patron session ends after this long without use (spec, item 9).
pub(crate) const PATRON_IDLE: Duration = Duration::from_mins(30);
/// An API token ends this long after it was given, however much it is used
/// (docs/specs/opac/api.md, item 9).
pub(crate) const TOKEN_LONGEST: Duration = Duration::from_hours(12);

/// Refusals in a row that lock a card (spec, item 7).
const MAX_FAILURES: u32 = 5;
/// How long the refusals count, and how long a card stays locked.
pub(crate) const WINDOW: Duration = Duration::from_mins(15);
/// Most cards followed at once, so that random card numbers cannot fill memory.
const MAX_FOLLOWED: usize = 10_000;

/// The longest address the sign-in leads back to.
const MAX_RETURN: usize = 2_048;

/// `path` when the sign-in may lead back to it: a page of the patron's account or of a
/// catalog only for who signed in, written only with the characters our own addresses use,
/// so that the parameter cannot send the patron to another site
/// (docs/specs/opac/lists.md, item 19; docs/specs/opac/closed-catalog.md, item 4).
pub(crate) fn return_path(path: &str) -> Option<&str> {
    let ours = (path.starts_with("/conta/") || crate::opac_closed::is_catalog_page(path))
        && path.len() <= MAX_RETURN
        && path
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"/?=&%+._-".contains(&byte));
    ours.then_some(path)
}

/// The sign-in page, which leads back to `path` afterwards when it may (item 19).
pub(crate) fn sign_in_then(path: &str) -> Response {
    match return_path(path) {
        Some(path) => {
            let query = serde_urlencoded::to_string([("voltar", path)]).unwrap_or_default();
            Redirect::to(&format!("/conta/entrar?{query}")).into_response()
        }
        None => Redirect::to("/conta/entrar").into_response(),
    }
}

/// Refused sign-ins by card number, in memory (spec, item 7).
pub(crate) struct Attempts {
    failures: Mutex<HashMap<String, (u32, Instant)>>,
    /// Refusals that start the wait.
    most: AtomicU32,
}

impl Default for Attempts {
    fn default() -> Self {
        Self {
            failures: Mutex::default(),
            most: AtomicU32::new(MAX_FAILURES),
        }
    }
}

impl Attempts {
    /// Counts that start the wait at the `wrong`th refusal.
    pub(crate) fn of(wrong: u32) -> Self {
        let attempts = Self::default();
        attempts.wait_after(wrong);
        attempts
    }

    /// Starts the wait at the `wrong`th refusal; the counts already kept go on.
    pub(crate) fn wait_after(&self, wrong: u32) {
        self.most.store(wrong, Ordering::Relaxed);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, (u32, Instant)>> {
        // A poisoned lock only means a request panicked mid-update of one count.
        self.failures.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `card` is locked at `now`.
    pub(crate) fn locked(&self, card: &str, now: Instant) -> bool {
        self.lock().get(card).is_some_and(|(count, last)| {
            *count >= self.most.load(Ordering::Relaxed) && now.duration_since(*last) < WINDOW
        })
    }

    /// Counts one refusal of `card` at `now`.
    pub(crate) fn failed(&self, card: &str, now: Instant) {
        let mut failures = self.lock();
        if failures.len() >= MAX_FOLLOWED {
            failures.retain(|_, (_, last)| now.duration_since(*last) < WINDOW);
        }
        if failures.len() >= MAX_FOLLOWED && !failures.contains_key(card) {
            return;
        }
        let entry = failures.entry(card.to_owned()).or_insert((0, now));
        if now.duration_since(entry.1) >= WINDOW {
            *entry = (0, now);
        }
        *entry = (entry.0.saturating_add(1), now);
    }

    /// Clears the refusals of `card` after a sign-in.
    pub(crate) fn succeeded(&self, card: &str) {
        self.lock().remove(card);
    }
}

/// The signed-in patron of this request, if any.
pub(crate) fn current_patron(
    state: &AppState,
    headers: &HeaderMap,
) -> Option<Live<PatronIdentity>> {
    let id = cookie(headers, SESSION_COOKIE)?;
    state.inner.patron_sessions.touch(&id)
}

/// The id of the patron session the request carries, live or not.
pub(crate) fn session_id(headers: &HeaderMap) -> Option<String> {
    cookie(headers, SESSION_COOKIE)
}

/// Ends what the password of `patron` opened, on the site and in applications, after another
/// one took its place; `keep` is the session on the site that changed it (item 63). Without a
/// patron, everybody signs in again.
pub(crate) fn password_replaced(state: &AppState, patron: Option<PatronId>, keep: Option<&str>) {
    state.inner.patron_sessions.end_of(patron, keep);
    state.inner.api_tokens.end_of(patron, None);
}

/// Pages with a patron's data are never stored by a cache (spec, item 11).
pub(crate) fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The "Patron account" panel for this request, and the sign-in cookie it needs.
pub(crate) fn panel(state: &AppState, headers: &HeaderMap) -> (PatronPanel, Option<String>) {
    if !state.inner.i18n.portal().accounts {
        return (PatronPanel::Absent, None);
    }
    if state.accounts.is_none() {
        return (PatronPanel::Soon, None);
    }
    if let Some(session) = current_patron(state, headers) {
        let panel = PatronPanel::SignedIn {
            greeting: session.identity.greeting,
            csrf: session.csrf,
            savings: None,
        };
        return (panel, None);
    }
    sign_in_panel(state, String::new(), None, None)
}

fn sign_in_panel(
    state: &AppState,
    card: String,
    error: Option<&'static str>,
    back: Option<String>,
) -> (PatronPanel, Option<String>) {
    match random_token() {
        Ok(csrf) => (
            PatronPanel::SignIn {
                csrf: csrf.clone(),
                card,
                error,
                back,
                recovery: crate::patron_recovery::recovery(state).is_some(),
                registration: crate::patron_registration::offered(state),
            },
            Some(csrf),
        ),
        Err(_) => (PatronPanel::Soon, None),
    }
}

/// A new token for a patron form without a session, which [`with_panel_cookie`] sets.
pub(crate) fn form_token() -> Option<String> {
    random_token().ok()
}

/// Whether `csrf` is the token of the patron form cookie.
pub(crate) fn form_token_matches(headers: &HeaderMap, csrf: &str) -> bool {
    let expected = cookie(headers, LOGIN_CSRF_COOKIE).unwrap_or_default();
    !expected.is_empty() && tokens_match(&expected, csrf)
}

/// Sends the panel's page with its cookie and no caching.
pub(crate) fn with_panel_cookie(
    state: &AppState,
    response: Response,
    csrf: Option<&str>,
) -> Response {
    let mut response = no_store(response);
    if let Some(csrf) = csrf {
        set_cookie(
            &mut response,
            &session_cookie(LOGIN_CSRF_COOKIE, csrf, state.inner.config.secure_cookies),
        );
    }
    response
}

fn login_page(
    state: &AppState,
    (card, back): (String, Option<String>),
    error: Option<&'static str>,
    status: StatusCode,
) -> Response {
    let (panel, csrf) = sign_in_panel(state, card, error, back);
    let mut response = render(&OpacLogin {
        t: &state.inner.i18n,
        panel,
    });
    *response.status_mut() = status;
    with_panel_cookie(state, response, csrf.as_deref())
}

/// Query string of the sign-in page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct LoginParams {
    /// The page of the account to come back to (item 19).
    #[serde(default)]
    voltar: String,
}

/// `GET /conta/entrar`.
pub(crate) async fn login_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<LoginParams>,
) -> Response {
    if state.accounts.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let back = return_path(&params.voltar).map(str::to_owned);
    if current_patron(&state, &headers).is_some() {
        return Redirect::to(back.as_deref().unwrap_or("/conta")).into_response();
    }
    login_page(&state, (String::new(), back), None, StatusCode::OK)
}

/// Fields of the sign-in form.
#[derive(Deserialize)]
pub(crate) struct LoginFields {
    csrf: String,
    card: String,
    password: String,
    /// The page of the account to come back to (item 19).
    #[serde(default)]
    voltar: String,
}

/// Why a sign-in failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotSignedIn {
    /// Too many refusals of what was typed (spec, item 7).
    Locked,
    /// The pair is wrong, or stands for a card that is locked (item 5a).
    Invalid,
    /// The accounts did not answer.
    Unavailable,
}

/// What the refusals of `typed` are counted under: one text for the ways of writing the same
/// address or ID number (item 5a).
fn counted_as(typed: &str, with: SignInWith) -> String {
    if with.email() && typed.contains('@') {
        return typed.to_lowercase();
    }
    match Cpf::parse(typed) {
        Ok(cpf) if with.id_number() => cpf.digits().to_owned(),
        _ => typed.to_owned(),
    }
}

/// The patron of the pair, by the page of the OPAC or by the API (items 5a, 6 and 7).
///
/// The refusals count for what was typed and for the card it stands for, so an address and
/// an ID number give no more tries than the card. A card locked by another way of writing it
/// answers as a wrong pair: "locked" at the first try would tell that the address has a card.
pub(crate) async fn checked(
    state: &AppState,
    typed: &str,
    password: String,
) -> Result<PatronIdentity, NotSignedIn> {
    let with = state.inner.i18n.portal().sign_in_with;
    let attempts = &state.inner.attempts;
    let counted = counted_as(typed, with);
    if attempts.locked(&counted, Instant::now()) {
        return Err(NotSignedIn::Locked);
    }
    // Argon2 and the lookups are blocking work.
    let (accounts, identities) = (state.accounts.clone(), state.identities());
    let name = typed.to_owned();
    let answer = tokio::task::spawn_blocking(move || {
        let behind =
            match accounts {
                Some(accounts) if with != SignInWith::CardNumber => accounts
                    .card_behind(&name, with)
                    .map_err(|_| None::<Option<String>>)?,
                _ => None,
            };
        let found = identities.patron(Proof::Password {
            name: behind.as_deref().unwrap_or(&name),
            password: &password,
        });
        match found {
            Ok(identity) => Ok((behind, identity)),
            Err(PatronLoginRefused::InvalidCredentials) => Err(Some(behind)),
            Err(PatronLoginRefused::Unavailable(_)) => Err(None),
        }
    })
    .await;
    let now = Instant::now();
    match answer {
        Ok(Ok((behind, identity))) => {
            if let Some(card) = &behind {
                if attempts.locked(card, now) {
                    return Err(NotSignedIn::Invalid);
                }
                attempts.succeeded(card);
            }
            attempts.succeeded(&counted);
            Ok(identity)
        }
        Ok(Err(Some(behind))) => {
            attempts.failed(&counted, now);
            if let Some(card) = &behind {
                attempts.failed(card, now);
            }
            Err(NotSignedIn::Invalid)
        }
        Ok(Err(None)) | Err(_) => Err(NotSignedIn::Unavailable),
    }
}

/// `POST /conta/entrar`.
pub(crate) async fn log_in_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LoginFields>,
) -> Response {
    if state.accounts.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !form_token_matches(&headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let card = form.card.trim().to_owned();
    let back = return_path(&form.voltar).map(str::to_owned);
    let identity = match checked(&state, &card, form.password).await {
        Ok(identity) => identity,
        Err(refused) => {
            let (error, status) = match refused {
                NotSignedIn::Locked => ("opac-login-locked", StatusCode::TOO_MANY_REQUESTS),
                NotSignedIn::Invalid => (
                    state.inner.i18n.portal().sign_in_refused(),
                    StatusCode::UNAUTHORIZED,
                ),
                NotSignedIn::Unavailable => {
                    ("opac-login-unavailable", StatusCode::SERVICE_UNAVAILABLE)
                }
            };
            return login_page(&state, (card, back), Some(error), status);
        }
    };
    let patron = identity.id;
    let Ok(id) = state.inner.patron_sessions.start(identity) else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response();
    };
    count(&state, patron).await;
    let mut response = Redirect::to(back.as_deref().unwrap_or("/conta")).into_response();
    set_cookie(
        &mut response,
        &session_cookie(SESSION_COOKIE, &id, state.inner.config.secure_cookies),
    );
    set_cookie(&mut response, &expired_cookie(LOGIN_CSRF_COOKIE));
    response
}

/// Counts the sign-in for the reports of the library, without keeping who.
async fn count(state: &AppState, patron: PatronId) {
    let (Some(accounts), day) = (state.accounts.clone(), crate::patrons::today(state)) else {
        return;
    };
    // A count that cannot be written is given up: a busy store does not keep a patron out.
    let _uncounted = tokio::task::spawn_blocking(move || accounts.count_sign_in(patron, day)).await;
}

/// Fields of the sign-out button.
#[derive(Deserialize)]
pub(crate) struct LogoutFields {
    csrf: String,
}

/// Ends the session of the request and goes to the public search.
pub(crate) fn signed_out(state: &AppState, headers: &HeaderMap) -> Response {
    if let Some(id) = cookie(headers, SESSION_COOKIE) {
        state.inner.patron_sessions.end(&id);
    }
    let mut response = Redirect::to("/").into_response();
    set_cookie(&mut response, &expired_cookie(SESSION_COOKIE));
    response
}

/// `POST /conta/sair`.
pub(crate) async fn log_out_patron(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<LogoutFields>,
) -> Response {
    let Some(id) = cookie(&headers, SESSION_COOKIE) else {
        return Redirect::to("/").into_response();
    };
    match state.inner.patron_sessions.touch(&id) {
        Some(session) if tokens_match(&session.csrf, &form.csrf) => signed_out(&state, &headers),
        Some(_) => (StatusCode::FORBIDDEN, "invalid form token").into_response(),
        None => Redirect::to("/").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn five_refusals_lock_a_card_for_the_window_and_a_sign_in_clears_them() {
        let attempts = Attempts::default();
        let start = Instant::now();
        for _ in 0..4 {
            attempts.failed("0042", start);
        }
        assert!(!attempts.locked("0042", start));
        attempts.failed("0042", start);
        assert!(attempts.locked("0042", start));
        assert!(!attempts.locked("0043", start));
        assert!(!attempts.locked("0042", start + WINDOW));
        attempts.succeeded("0042");
        assert!(!attempts.locked("0042", start));
        // Refusals older than the window start the count again.
        for _ in 0..4 {
            attempts.failed("0044", start);
        }
        attempts.failed("0044", start + WINDOW);
        assert!(!attempts.locked("0044", start + WINDOW));

        // The library chose two.
        attempts.wait_after(2);
        attempts.failed("0045", start);
        assert!(!attempts.locked("0045", start));
        attempts.failed("0045", start);
        assert!(attempts.locked("0045", start));
    }

    #[test]
    fn the_sign_in_leads_back_only_to_pages_for_readers() {
        let adding = "/conta/listas/adicionar?registro=12&registro=7";
        assert_eq!(return_path(adding), Some(adding));
        assert_eq!(return_path("/conta/listas/3"), Some("/conta/listas/3"));
        // A catalog only for who signed in asks for it before its own pages too.
        for page in ["/", "/search?q=farol+antigo", "/record/7", "/page/horarios"] {
            assert_eq!(return_path(page), Some(page));
        }
        for elsewhere in [
            "",
            "/conta",
            "https://example.org/conta/",
            "//example.org/conta/",
            "//example.org/record/7",
            "/\\example.org",
            "/equipe",
            "/equipe/leitores/3",
            "/api/v1/search?q=x",
            "/conta/\\example.org",
            "/conta/x y",
            "/conta/\"\u{e9}",
        ] {
            assert_eq!(return_path(elsewhere), None, "{elsewhere}");
        }
        assert_eq!(
            return_path(&format!("/conta/{}", "a".repeat(MAX_RETURN))),
            None
        );
    }
}
