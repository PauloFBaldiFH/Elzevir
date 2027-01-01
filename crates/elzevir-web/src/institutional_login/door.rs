// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff enter by the institution's sign-in
//! (docs/specs/operations/institutional-login.md, section 4): the way to the provider and
//! back, for every purpose, and the session it opens.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::sign_in_guard::Origin;
use elzevir_app::sign_in_providers::{
    ATTEMPT_LASTS, Answer, Attempt, Begun, FlowFailure, NamedProvider, Person, ProviderId,
    Returned, SignInProvider, Unfit,
};
use elzevir_app::staff::LoginRefused;
use elzevir_web_templates::{BarBranch, BranchAtSignIn};
use jiff::Timestamp;
use serde::Deserialize;

use super::attempts::{Going, Of, Proved, Purpose};
use super::testing::{self, return_address};
use super::{InstitutionalLogin, authorizing, find, linking, read};
use crate::security::{random_token, tokens_match};
use crate::staff::{
    By, Door, cookie, current_session, expired_cookie, login_page, opened, origin, session_cookie,
    set_cookie, start_at,
};
use crate::{AppState, render};

/// The cookie of the browser that began an attempt, and then of the person it proved.
const COOKIE: &str = "elzevir_entrar";

/// The connection, when a conversation with a provider can begin.
pub(super) fn ready(state: &AppState) -> Option<(&InstitutionalLogin, &str)> {
    let login = state.institution.login.as_ref()?;
    let address = state.inner.config.staff_address.as_deref()?;
    login.flow.is_some().then_some((login, address))
}

/// The providers the staff enter by now, by name. None when they cannot be read: the
/// password kept here goes on working.
pub(super) async fn providers(state: &AppState) -> Vec<SignInProvider> {
    let Some((login, _)) = ready(state) else {
        return Vec::new();
    };
    let mut providers = read(login).await.unwrap_or_default();
    providers.retain(SignInProvider::signs_staff_in);
    let named = providers.iter().map(SignInProvider::named).collect();
    state.institution.keep_offered(named);
    providers
}

/// The links of the sign-in page: the name of each provider, and where it begins.
pub(crate) async fn ways(state: &AppState) -> Vec<(String, String)> {
    providers(state)
        .await
        .into_iter()
        .map(|provider| (provider.entry.name, format!("{}/ir", page_of(provider.id))))
        .collect()
}

/// What begins with the address the provider sends the browser back to.
pub(super) fn page_of(id: ProviderId) -> String {
    format!("/equipe/entrar/{id}")
}

/// Where the person who was proved says what is missing to link the account.
pub(super) fn confirmation_of(id: ProviderId) -> String {
    format!("{}/ligar", page_of(id))
}

/// Why nobody was sent to the provider.
pub(super) enum NotSent {
    /// The provider said so.
    Failed(FlowFailure),
    /// This server could not.
    Broken,
}

/// An attempt at `provider` that comes back to the address `back`, the name of the browser
/// it is of, and when it began.
pub(super) async fn begun(
    login: &InstitutionalLogin,
    provider: SignInProvider,
    back: String,
    anew: bool,
) -> Result<(Begun, String, Timestamp), NotSent> {
    let flow = login.flow.clone().ok_or(NotSent::Broken)?;
    let now = Timestamp::now();
    let begun = tokio::task::spawn_blocking(move || flow.begin(&provider, &back, anew, now))
        .await
        .map_err(|_| NotSent::Broken)?
        .map_err(NotSent::Failed)?;
    let browser = random_token().map_err(|_| NotSent::Broken)?;
    Ok((begun, browser, now))
}

/// Sends the browser at `origin` to `provider`, for `purpose`.
pub(super) async fn go(
    state: &AppState,
    provider: SignInProvider,
    purpose: Purpose,
    origin: Origin,
) -> Result<Response, NotSent> {
    let (login, address) = ready(state).ok_or(NotSent::Broken)?;
    let back = return_address(address, provider.id);
    let anew = matches!(purpose, Purpose::Test(_));
    let (begun, browser, now) = begun(login, provider, back, anew).await?;
    let of = Of {
        key: &begun.attempt.state.clone(),
        browser: &browser,
    };
    let until = begun.attempt.until;
    let going = Going {
        attempt: begun.attempt,
        purpose,
    };
    let attempts = &state.institution.attempts;
    attempts.keep(of, going, origin, (now, until));
    let mut response = Redirect::to(&begun.address).into_response();
    give(state, &mut response, &browser);
    Ok(response)
}

fn give(state: &AppState, response: &mut Response, browser: &str) {
    let secure = state.inner.config.secure_cookies;
    set_cookie(response, &session_cookie(COOKIE, browser, secure));
}

/// How the way there is asked for.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    /// Set once the browser was sent to the address the staff open.
    daqui: String,
}

/// `GET /equipe/entrar/{id}/ir`: the link of the sign-in page. It changes nothing here.
pub(super) async fn enter_by(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
    parts: Parts,
) -> Response {
    // The provider sends the browser back to the address the staff open. One that came by
    // another would come back without its cookie, so it goes there first, once.
    if asked.daqui.is_empty()
        && let Some((_, address)) = ready(&state)
        && !is_at(&parts.headers, address)
    {
        let there = format!("{address}{}/ir?daqui=1", page_of(ProviderId(id)));
        return Redirect::to(&there).into_response();
    }
    let Some(provider) = offered(&state, id).await else {
        return refused(&state, "staff-by-provider-gone", None).await;
    };
    let name = provider.entry.name.clone();
    match go(&state, provider, Purpose::SignIn, origin(&parts)).await {
        Ok(response) => response,
        Err(NotSent::Failed(failure)) => refused(&state, words(&failure), Some(&name)).await,
        Err(NotSent::Broken) => refused(&state, "staff-login-unavailable", None).await,
    }
}

/// Whether the browser is at `address`.
pub(super) fn is_at(headers: &HeaderMap, address: &str) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let of = address.split_once("://").map_or(address, |(_, rest)| rest);
    host.is_some_and(|host| host.eq_ignore_ascii_case(of))
}

/// Provider `id`, when the staff enter by it now.
pub(super) async fn offered(state: &AppState, id: i64) -> Option<SignInProvider> {
    providers(state)
        .await
        .into_iter()
        .find(|provider| provider.id.0 == id)
}

/// The sign-in page, saying why the institution's sign-in opened nothing.
pub(super) async fn refused(state: &AppState, key: &'static str, name: Option<&str>) -> Response {
    let door = Door::read(state).await;
    let t = &state.inner.i18n;
    let text = t.get_with(key, "provider", name.unwrap_or_default());
    let status = match key {
        "staff-login-unavailable" | "staff-by-provider-down" => StatusCode::SERVICE_UNAVAILABLE,
        _ => StatusCode::UNAUTHORIZED,
    };
    login_page(state, &door, Some(&text), status)
}

/// The words of `failure` for whoever wants to enter. What to correct is told by the test, to
/// whoever keeps the provider.
pub(super) fn words(failure: &FlowFailure) -> &'static str {
    match failure {
        FlowFailure::Unreachable
        | FlowFailure::Untrusted
        | FlowFailure::NotPublic
        | FlowFailure::Configuration
        | FlowFailure::OtherIssuer(_)
        | FlowFailure::ClientRefused => "staff-by-provider-down",
        FlowFailure::Ended(code) if code == "access_denied" => "staff-by-provider-denied",
        FlowFailure::Unfit(Unfit::Organization) => "staff-by-provider-other-institution",
        FlowFailure::Ended(_) | FlowFailure::Unfit(_) => "staff-by-provider-unfit",
    }
}

/// What the provider sends the browser back with (OAuth 2.0, section 4.1.2; RFC 9207).
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Back {
    code: Option<String>,
    pub(super) state: String,
    iss: Option<String>,
    error: Option<String>,
}

/// `GET /equipe/entrar/{id}`: where a provider sends the browser back to, for every purpose.
pub(super) async fn back(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(back): Query<Back>,
    parts: Parts,
) -> Response {
    let headers = &parts.headers;
    let browser = cookie(headers, COOKIE).unwrap_or_default();
    let now = Timestamp::now();
    let of = Of {
        key: &back.state,
        browser: &browser,
    };
    let going = state.institution.attempts.take(of, now);
    let mut response = match going {
        Some(going) if going.attempt.provider.id.0 == id => {
            arrive(&state, headers, going, back, (origin(&parts), now)).await
        }
        _ => lost(&state, headers, id).await,
    };
    let given = |value: &axum::http::HeaderValue| {
        let begins = format!("{COOKIE}=");
        value.as_bytes().starts_with(begins.as_bytes())
    };
    // The step that is missing gave the browser another.
    let cookies = response.headers().get_all(header::SET_COOKIE);
    if !cookies.iter().any(given) {
        set_cookie(&mut response, &expired_cookie(COOKIE));
    }
    response
}

/// The attempt was not waiting: it took too long, was used, or is of another browser.
async fn lost(state: &AppState, headers: &HeaderMap, id: i64) -> Response {
    match current_session(state, headers) {
        Some(session) if super::offered(state, &session) => {
            testing::lost(state, (headers, &session), ProviderId(id))
        }
        Some(_) => Redirect::to(&format!("{}?feito=perdida", linking::OWN)).into_response(),
        None => refused(state, "staff-by-provider-lost", None).await,
    }
}

async fn arrive(
    state: &AppState,
    headers: &HeaderMap,
    going: Going,
    back: Back,
    (origin, now): (Origin, Timestamp),
) -> Response {
    if let Purpose::Test(staff) = going.purpose {
        return testing::arrive(state, headers, (going.attempt, staff), back, now).await;
    }
    if let Purpose::Authorize(operator) = going.purpose {
        return authorizing::arrive(state, headers, (going.attempt, operator), back, now).await;
    }
    let before = going.attempt.provider.clone();
    let provider = before.named();
    let refused = |key| refused(state, key, Some(&provider.name));
    let answer = match end(state, going.attempt, back, now).await {
        Ok(answer) => answer,
        Err(NotProved::Failed(failure)) => return refused(words(&failure)).await,
        Err(NotProved::Changed) => return refused("staff-by-provider-gone").await,
        Err(NotProved::Broken) => return refused("staff-login-unavailable").await,
    };
    // What was changed meanwhile counts: the provider may no longer be offered, or be another.
    let now_offered = offered(state, provider.id.0).await;
    if !now_offered.is_some_and(|one| one.entry.proves_as(&before.entry)) {
        return refused("staff-by-provider-gone").await;
    }
    let person = answer.person;
    match going.purpose {
        Purpose::LinkOwn(_) | Purpose::LinkInvited(..) => {
            let page = confirmation_of(provider.id);
            miss(
                state,
                (provider, person, going.purpose),
                &page,
                (origin, now),
            )
        }
        Purpose::SignIn | Purpose::Test(_) | Purpose::Authorize(_) => {
            enter(state, (provider, person), origin, now).await
        }
    }
}

/// Keeps the person who was proved until the step that is missing, at `page`.
fn miss(
    state: &AppState,
    (provider, person, purpose): (NamedProvider, Person, Purpose),
    page: &str,
    (origin, now): (Origin, Timestamp),
) -> Response {
    let (Ok(browser), Ok(csrf)) = (random_token(), random_token()) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let of = Of {
        key: &browser,
        browser: &browser,
    };
    let proved = Proved {
        provider,
        person,
        purpose,
        csrf,
    };
    let until = now + ATTEMPT_LASTS;
    state
        .institution
        .proved
        .keep(of, proved, origin, (now, until));
    let mut response = Redirect::to(page).into_response();
    give(state, &mut response, &browser);
    response
}

/// The person that this browser proved and that misses a step at provider `id`.
pub(super) fn proved(state: &AppState, headers: &HeaderMap, id: i64) -> Option<Proved> {
    let browser = cookie(headers, COOKIE)?;
    let of = Of {
        key: &browser,
        browser: &browser,
    };
    let proved = state.institution.proved.see(of, Timestamp::now())?;
    (proved.provider.id.0 == id).then_some(proved)
}

/// The same person, once: whatever is done next, is done by whoever took it.
pub(super) fn take_proved(state: &AppState, headers: &HeaderMap) -> Option<Proved> {
    let browser = cookie(headers, COOKIE)?;
    let of = Of {
        key: &browser,
        browser: &browser,
    };
    state.institution.proved.take(of, Timestamp::now())
}

/// Why the way back proved nobody.
pub(super) enum NotProved {
    Failed(FlowFailure),
    /// The secret went with a change made meanwhile.
    Changed,
    Broken,
}

/// Ends `attempt` with what the browser brought `back`.
pub(super) async fn end(
    state: &AppState,
    attempt: Attempt,
    back: Back,
    now: Timestamp,
) -> Result<Answer, NotProved> {
    let login = state.institution.login.as_ref().ok_or(NotProved::Broken)?;
    let flow = login.flow.clone().ok_or(NotProved::Broken)?;
    let providers = Arc::clone(&login.providers);
    let returned = Returned {
        code: back.code,
        issuer: back.iss,
        error: back.error,
    };
    tokio::task::spawn_blocking(move || {
        let secret = providers
            .secret(&attempt.provider)
            .ok_or(NotProved::Changed)?;
        flow.finish(&attempt, &secret, &returned, now)
            .map_err(NotProved::Failed)
    })
    .await
    .map_err(|_| NotProved::Broken)?
}

/// The account linked to `person`, when the library lets it in; otherwise the words of the
/// refusal (items 16 and 21).
pub(super) async fn admitted(
    state: &AppState,
    provider: &NamedProvider,
    person: &Person,
) -> Result<elzevir_app::staff::StaffIdentity, &'static str> {
    let unavailable = "staff-login-unavailable";
    let login = state.institution.login.as_ref().ok_or(unavailable)?;
    let links = Arc::clone(&login.links);
    let (id, subject) = (provider.id, person.subject.clone());
    let found = tokio::task::spawn_blocking(move || links.linked(id, &subject)).await;
    let Ok(Ok(found)) = found else {
        return Err(unavailable);
    };
    let account = found.ok_or("staff-by-provider-nobody")?;
    account.admitted().map_err(|refused| match refused {
        LoginRefused::Disabled => "staff-login-disabled",
        LoginRefused::NotStaff => "staff-login-not-staff",
        LoginRefused::InvalidCredentials | LoginRefused::Unavailable(_) => unavailable,
    })
}

/// Opens the session of the account linked to the person, or asks for the branch first.
pub(super) async fn enter(
    state: &AppState,
    (provider, person): (NamedProvider, Person),
    origin: Origin,
    now: Timestamp,
) -> Response {
    let identity = match admitted(state, &provider, &person).await {
        Ok(identity) => identity,
        Err(key) => return refused(state, key, Some(&provider.name)).await,
    };
    if !crate::active_branch::asked(state).await.is_empty() {
        let page = format!("{}/unidade", page_of(provider.id));
        let missing = (provider, person, Purpose::SignIn);
        return miss(state, missing, &page, (origin, now));
    }
    match start_at(state, identity.id, None, origin).await {
        Ok(branch) => opened(state, identity, branch, (origin, By::Provider(provider))).await,
        Err(key) => refused(state, key, None).await,
    }
}

/// `GET /equipe/entrar/{id}/unidade`: the branch, when the library asks for it.
pub(super) async fn branch(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> Response {
    let proved = proved(&state, &headers, id).filter(|one| one.purpose == Purpose::SignIn);
    let Some(proved) = proved else {
        return refused(&state, "staff-by-provider-lost", None).await;
    };
    let asked = crate::active_branch::asked(&state).await;
    branch_page(&state, &proved, &asked, None)
}

fn branch_page(
    state: &AppState,
    proved: &Proved,
    branches: &[BarBranch],
    error: Option<&'static str>,
) -> Response {
    let mut response = render(&BranchAtSignIn {
        t: &state.inner.i18n,
        csrf: &proved.csrf,
        provider: &proved.provider.name,
        action: format!("{}/unidade", page_of(proved.provider.id)),
        branches,
        error,
    });
    if error.is_some() {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The branch chosen.
#[derive(Deserialize)]
pub(super) struct BranchForm {
    csrf: String,
    #[serde(default)]
    unidade: String,
}

/// `POST /equipe/entrar/{id}/unidade`.
pub(super) async fn at_branch(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    parts: Parts,
    Form(form): Form<BranchForm>,
) -> Response {
    let headers = &parts.headers;
    let proved = proved(&state, headers, id).filter(|one| one.purpose == Purpose::SignIn);
    let Some(proved) = proved else {
        return refused(&state, "staff-by-provider-lost", None).await;
    };
    if !tokens_match(&proved.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut asked = crate::active_branch::asked(&state).await;
    for branch in &mut asked {
        branch.selected = branch.id.to_string() == form.unidade;
    }
    let chosen = asked.iter().find(|branch| branch.selected).map(|b| b.id);
    if chosen.is_none() && !asked.is_empty() {
        return branch_page(&state, &proved, &asked, Some("staff-login-branch-needed"));
    }
    // The account may have been disabled while the page was open.
    let identity = match admitted(&state, &proved.provider, &proved.person).await {
        Ok(identity) => identity,
        Err(key) => return refused(&state, key, Some(&proved.provider.name)).await,
    };
    let origin = origin(&parts);
    let branch = match start_at(&state, identity.id, chosen, origin).await {
        Ok(branch) => branch,
        Err(key) => return branch_page(&state, &proved, &asked, Some(key)),
    };
    // Once: two answers of the same page open one session.
    let Some(proved) = take_proved(&state, headers) else {
        return refused(&state, "staff-by-provider-lost", None).await;
    };
    let by = By::Provider(proved.provider);
    let mut response = opened(&state, identity, branch, (origin, by)).await;
    set_cookie(&mut response, &expired_cookie(COOKIE));
    response
}

/// Provider `id` as it is registered, offered or not.
pub(super) async fn registered(state: &AppState, id: i64) -> Option<SignInProvider> {
    find(state.institution.login.as_ref()?, id).await.ok()?
}
