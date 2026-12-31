// SPDX-License-Identifier: GPL-3.0-or-later
//! The test of a provider: the administrator signs in there, and the page tells what came
//! (docs/specs/operations/institutional-login.md, section 3). Nobody enters Elzevir by it.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::sign_in_providers::{
    Answer, FlowFailure, ProviderCommand, ProviderId, ProviderRefusal, Returned, SignInProvider,
};
use elzevir_web_templates::{I18n, ProviderTested};
use jiff::Timestamp;
use serde::Deserialize;

use super::attempts::Purpose;
use super::{InstitutionalLogin, change, find, gone, open, page_of};
use crate::AppState;
use crate::after_post::{Kept, see_other};
use crate::security::random_token;
use crate::session::ActiveSession;
use crate::staff::{cookie, expired_cookie, session_cookie, set_cookie};

/// The cookie of the browser that began an attempt.
const ATTEMPT_COOKIE: &str = "elzevir_entrar";

/// How a test ended.
pub(crate) enum Tested {
    /// The provider proved this person.
    Passed(Box<Answer>),
    /// It proved nobody.
    Failed(FlowFailure),
    /// The attempt was not waiting: it took too long, was used, or is of another browser.
    Lost,
    /// The provider was changed while the test went on.
    Changed,
}

/// Where `id` sends the browser back to, at the address the staff open.
pub(super) fn return_address(staff_address: &str, id: ProviderId) -> String {
    format!("{staff_address}/equipe/entrar/{id}")
}

/// Whether `provider` has all that a test takes.
pub(super) fn can_be_tested(
    state: &AppState,
    login: &InstitutionalLogin,
    provider: &SignInProvider,
) -> bool {
    login.flow.is_some()
        && state.inner.config.staff_address.is_some()
        && provider.entry.secret != elzevir_app::sign_in_providers::SecretState::Needed
}

/// Where the provider stands, in words.
pub(super) fn standing(state: &AppState, provider: &SignInProvider) -> String {
    let t = &state.inner.i18n;
    if provider.entry.secret == elzevir_app::sign_in_providers::SecretState::Needed {
        return t.get("signin-standing-no-secret");
    }
    match provider.tested_at {
        None => t.get("signin-standing-untested"),
        Some(at) => t.get_with(
            "signin-standing-tested",
            "when",
            &crate::patrons::logged_text(t, &at.to_string()),
        ),
    }
}

/// Leaves how the test ended for the provider's page, and goes there.
fn tell(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    id: ProviderId,
    tested: Tested,
) -> Response {
    let page = page_of(id);
    let kept = Kept::SignInTest(Box::new(tested));
    see_other(state, (headers, session), (&page, &page), kept)
        // The session ended meanwhile: its page asks to sign in.
        .unwrap_or_else(|_| Redirect::to(&page).into_response())
}

/// `GET /equipe/admin/login-da-instituicao/{id}/testar`: goes to the provider. It changes
/// nothing, so it needs no token of the form.
pub(super) async fn begin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let provider = match find(&login, id).await {
        Ok(Some(provider)) => provider,
        Ok(None) => return gone(),
        Err(response) => return *response,
    };
    let address = state.inner.config.staff_address.as_deref();
    let (Some(flow), Some(address), true) = (
        login.flow.clone(),
        address,
        can_be_tested(&state, &login, &provider),
    ) else {
        return Redirect::to(&page_of(provider.id)).into_response();
    };
    let back = return_address(address, provider.id);
    let of = provider.id;
    let now = Timestamp::now();
    let begun = tokio::task::spawn_blocking(move || flow.begin(&provider, &back, true, now)).await;
    let begun = match begun {
        Ok(Ok(begun)) => begun,
        Ok(Err(failure)) => {
            return tell(&state, (&headers, &session), of, Tested::Failed(failure));
        }
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Ok(browser) = random_token() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let purpose = Purpose::Test(session.identity.id);
    state
        .institution
        .attempts
        .wait(begun.attempt, browser.clone(), purpose, now);
    let mut response = Redirect::to(&begun.address).into_response();
    let secure = state.inner.config.secure_cookies;
    set_cookie(
        &mut response,
        &session_cookie(ATTEMPT_COOKIE, &browser, secure),
    );
    response
}

/// What the provider sends the browser back with (OAuth 2.0, section 4.1.2; RFC 9207).
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Back {
    code: Option<String>,
    state: String,
    iss: Option<String>,
    error: Option<String>,
}

/// `GET /equipe/entrar/{id}`: where a provider sends the browser back to.
pub(super) async fn back(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(back): Query<Back>,
) -> Response {
    let (session, login) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = ProviderId(id);
    let browser = cookie(&headers, ATTEMPT_COOKIE).unwrap_or_default();
    let now = Timestamp::now();
    let attempts = &state.institution.attempts;
    let tested = match attempts.take(id, &back.state, &browser, now) {
        Some((attempt, Purpose::Test(staff))) if staff == session.identity.id => {
            match end(&login, &session, attempt, back, now).await {
                Ok(tested) => tested,
                Err(response) => return *response,
            }
        }
        _ => Tested::Lost,
    };
    let mut response = tell(&state, (&headers, &session), id, tested);
    set_cookie(&mut response, &expired_cookie(ATTEMPT_COOKIE));
    response
}

/// Ends `attempt`, and keeps that the test passed.
async fn end(
    login: &InstitutionalLogin,
    session: &ActiveSession,
    attempt: elzevir_app::sign_in_providers::Attempt,
    back: Back,
    now: Timestamp,
) -> Result<Tested, Box<Response>> {
    let unavailable = || Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response());
    let flow = login.flow.clone().ok_or_else(unavailable)?;
    let (id, row_version) = (attempt.provider.id, attempt.provider.row_version);
    let providers = Arc::clone(&login.providers);
    let returned = Returned {
        code: back.code,
        issuer: back.iss,
        error: back.error,
    };
    let ended = tokio::task::spawn_blocking(move || {
        let secret = providers.secret(&attempt.provider)?;
        Some(flow.finish(&attempt, &secret, &returned, now))
    });
    let answer = match ended.await {
        Ok(Some(Ok(answer))) => answer,
        Ok(Some(Err(failure))) => return Ok(Tested::Failed(failure)),
        // The secret went with a change made meanwhile.
        Ok(None) => return Ok(Tested::Changed),
        Err(_) => return Err(unavailable()),
    };
    let command = ProviderCommand::Tested {
        id,
        row_version,
        at: now,
    };
    match change(login, session, command, None).await? {
        Ok(_) => Ok(Tested::Passed(Box::new(answer))),
        Err(ProviderRefusal::Stale { .. } | ProviderRefusal::Gone) => Ok(Tested::Changed),
        Err(_) => Err(unavailable()),
    }
}

impl Tested {
    /// What the page tells.
    pub(super) fn view(self, t: &I18n) -> ProviderTested {
        let failed = |text: String| ProviderTested {
            failed: true,
            text,
            lines: Vec::new(),
        };
        match self {
            Self::Passed(answer) => ProviderTested {
                failed: false,
                text: t.get("signin-test-passed"),
                lines: lines(t, &answer),
            },
            Self::Failed(failure) => failed(why(t, &failure)),
            Self::Lost => failed(t.get("signin-test-lost")),
            Self::Changed => failed(t.get("signin-test-changed")),
        }
    }
}

/// What came with the person, each with its name, and what the provider can do.
fn lines(t: &I18n, answer: &Answer) -> Vec<(String, String)> {
    let person = &answer.person;
    let missing = || t.get("signin-test-missing");
    let or_missing = |text: &Option<String>| text.clone().unwrap_or_else(missing);
    let yes_or_no = |yes: bool| t.get(if yes { "trail-yes" } else { "trail-no" });
    let email = person.email.as_ref().map_or_else(missing, |email| {
        let key = if email.verified {
            "signin-test-email-verified"
        } else {
            "signin-test-email-unverified"
        };
        t.get_with(key, "email", &email.address)
    });
    [
        ("signin-test-name", or_missing(&person.name)),
        ("signin-test-email", email),
        ("signin-test-username", or_missing(&person.username)),
        ("signin-test-subject", person.subject.clone()),
        ("signin-test-says-when", yes_or_no(answer.offers.says_when)),
        ("signin-test-signs-out", yes_or_no(answer.offers.signs_out)),
    ]
    .into_iter()
    .map(|(key, value)| (t.get(key), value))
    .collect()
}

/// Why nobody was proved, and what to do.
fn why(t: &I18n, failure: &FlowFailure) -> String {
    match failure {
        FlowFailure::Unreachable => t.get("signin-test-unreachable"),
        FlowFailure::Untrusted => t.get("signin-test-untrusted"),
        FlowFailure::NotPublic => t.get("signin-test-not-public"),
        FlowFailure::Configuration => t.get("signin-test-configuration"),
        FlowFailure::OtherIssuer(issuer) => {
            t.get_with("signin-test-other-issuer", "issuer", issuer)
        }
        FlowFailure::ClientRefused => t.get("signin-test-client"),
        FlowFailure::Ended(code) if code == "access_denied" => t.get("signin-test-denied"),
        FlowFailure::Ended(code) => t.get_with("signin-test-ended", "code", code),
        FlowFailure::Unfit(unfit) => t.get(&format!("signin-test-unfit-{}", unfit.as_str())),
    }
}
