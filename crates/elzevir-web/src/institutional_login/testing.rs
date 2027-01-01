// SPDX-License-Identifier: GPL-3.0-or-later
//! The test of a provider: the administrator signs in there, and the page tells what came
//! (docs/specs/operations/institutional-login.md, section 3). It opens nothing.

use axum::extract::{Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::sign_in_providers::{
    Answer, Attempt, FlowFailure, ProviderCommand, ProviderId, ProviderRefusal, SecretState,
    SignInProvider,
};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::{I18n, ProviderTested};
use jiff::Timestamp;

use super::attempts::Purpose;
use super::door::{self, Back, NotProved, NotSent};
use super::{InstitutionalLogin, change, find, gone, open, page_of};
use crate::AppState;
use crate::after_post::{Kept, see_other};
use crate::session::ActiveSession;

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
        && provider.entry.secret != SecretState::Needed
}

/// Where the provider stands, in words.
pub(super) fn standing(state: &AppState, provider: &SignInProvider) -> String {
    let t = &state.inner.i18n;
    if provider.entry.secret == SecretState::Needed {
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

/// Tells that the attempt was not waiting.
pub(super) fn lost(state: &AppState, of: (&HeaderMap, &ActiveSession), id: ProviderId) -> Response {
    tell(state, of, id, Tested::Lost)
}

/// `GET /equipe/admin/login-da-instituicao/{id}/testar`: goes to the provider. It changes
/// nothing, so it needs no token of the form.
pub(super) async fn begin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    parts: Parts,
) -> Response {
    let headers = &parts.headers;
    let (session, login) = match open(&state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let provider = match find(&login, id).await {
        Ok(Some(provider)) => provider,
        Ok(None) => return gone(),
        Err(response) => return *response,
    };
    let of = provider.id;
    if !can_be_tested(&state, &login, &provider) {
        return Redirect::to(&page_of(of)).into_response();
    }
    let purpose = Purpose::Test(session.identity.id);
    match door::go(&state, provider, purpose, crate::staff::origin(&parts)).await {
        Ok(response) => response,
        Err(NotSent::Failed(failure)) => {
            tell(&state, (headers, &session), of, Tested::Failed(failure))
        }
        Err(NotSent::Broken) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The browser of `staff` came back from a test.
pub(super) async fn arrive(
    state: &AppState,
    headers: &HeaderMap,
    (attempt, staff): (Attempt, StaffId),
    back: Back,
    now: Timestamp,
) -> Response {
    let (session, login) = match open(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let id = attempt.provider.id;
    let of = (headers, &session);
    if session.identity.id != staff {
        return lost(state, of, id);
    }
    match end(state, (&login, &session), attempt, back, now).await {
        Ok(tested) => tell(state, of, id, tested),
        Err(response) => *response,
    }
}

/// Ends `attempt`, and keeps that the test passed.
async fn end(
    state: &AppState,
    (login, session): (&InstitutionalLogin, &ActiveSession),
    attempt: Attempt,
    back: Back,
    now: Timestamp,
) -> Result<Tested, Box<Response>> {
    let unavailable = || Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response());
    let command = ProviderCommand::Tested {
        id: attempt.provider.id,
        row_version: attempt.provider.row_version,
        at: now,
    };
    let answer = match door::end(state, attempt, back, now).await {
        Ok(answer) => answer,
        Err(NotProved::Failed(failure)) => return Ok(Tested::Failed(failure)),
        Err(NotProved::Changed) => return Ok(Tested::Changed),
        Err(NotProved::Broken) => return Err(unavailable()),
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
    // Whoever offers it to the patrons picks among these the one with their number.
    let fields = (!answer.fields.is_empty()).then(|| answer.fields.join(", "));
    [
        ("signin-test-name", or_missing(&person.name)),
        ("signin-test-email", email),
        ("signin-test-username", or_missing(&person.username)),
        ("signin-test-subject", person.subject.clone()),
        ("signin-test-fields", or_missing(&fields)),
        ("signin-test-says-when", yes_or_no(answer.offers.says_when)),
        (
            "signin-test-signs-out",
            yes_or_no(answer.offers.leaves_at.is_some()),
        ),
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
