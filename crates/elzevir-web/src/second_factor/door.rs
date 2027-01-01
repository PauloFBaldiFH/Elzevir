// SPDX-License-Identifier: GPL-3.0-or-later
//! The code asked between the first proof and the session
//! (docs/specs/operations/second-factor.md, items 9 to 13).

use axum::Form;
use axum::extract::State;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::second_factor::{Asked, CodeKey, RecoveryCode, Standing, WAITS_FOR_CODE};
use elzevir_app::sign_in_guard::Origin;
use elzevir_app::staff::StaffIdentity;
use elzevir_web_templates::{CodeAtTheDoor, CodesAtTheDoor};
use jiff::Timestamp;
use serde::Deserialize;

use super::{NotProved, not_kept, prove, shown, standing, turn_on};
use crate::institutional_login::Of;
use crate::security::{random_token, tokens_match};
use crate::staff::{By, admit, cookie, expired_cookie, origin, session_cookie, set_cookie};
use crate::{AppState, render};

/// What the browser that owes a code keeps.
const COOKIE: &str = "elzevir_code";
/// The page.
const PAGE: &str = "/equipe/login/codigo";
/// Where it begins again.
const LOGIN: &str = "/equipe/login";

/// Who proved who they are, and still owes a code.
#[derive(Clone)]
pub(super) struct Halfway {
    identity: StaffIdentity,
    branch: Option<i64>,
    by: By,
    /// The anti-forgery token of the page.
    csrf: String,
    /// The key to turn it on with, when it is required and there is none.
    key: Option<CodeKey>,
}

/// What an account owes before it enters.
enum Owes {
    Nothing,
    /// A code of what it has.
    Code,
    /// To turn it on.
    TurningOn,
}

fn owes(standing: &Standing, by: &By) -> Owes {
    let asked = match by {
        By::Password => standing.asked,
        By::Provider(_) => standing.asked_after_institution,
    };
    match (asked, &standing.on) {
        (Asked::Nothing, _) | (Asked::OfWhoTurnedItOn, None) => Owes::Nothing,
        (_, Some(_)) => Owes::Code,
        (Asked::Always, None) => Owes::TurningOn,
    }
}

/// Asks for the code of an account that proved who it is: the answer sends the browser to the
/// page of it. The account comes back when nothing more is asked.
pub(crate) async fn asked_at_the_door(
    state: &AppState,
    identity: StaffIdentity,
    branch: Option<i64>,
    (origin, by): (Origin, By),
) -> Result<(StaffIdentity, By), Box<Response>> {
    let Ok(standing) = standing(state, identity.id).await else {
        // Who should be asked for a code and is not told so does not enter.
        return Err(Box::new(closed(state).await));
    };
    let key = match standing.as_ref().map(|standing| owes(standing, &by)) {
        None | Some(Owes::Nothing) => return Ok((identity, by)),
        Some(Owes::Code) => None,
        Some(Owes::TurningOn) => {
            let drawn = (state.second_factor.login.as_ref()).and_then(|one| one.keys.draw().ok());
            let Some(key) = drawn else {
                return Err(Box::new(closed(state).await));
            };
            Some(key)
        }
    };
    let (Ok(browser), Ok(csrf)) = (random_token(), random_token()) else {
        return Err(Box::new(closed(state).await));
    };
    let now = Timestamp::now();
    let halfway = Halfway {
        identity,
        branch,
        by,
        csrf,
        key,
    };
    let times = (now, now + WAITS_FOR_CODE);
    (state.second_factor.halfway).keep(of(&browser), halfway, origin, times);
    let mut response = Redirect::to(PAGE).into_response();
    let secure = state.inner.config.secure_cookies;
    set_cookie(&mut response, &session_cookie(COOKIE, &browser, secure));
    Err(Box::new(response))
}

const fn of(browser: &str) -> Of<'_> {
    Of {
        key: "door",
        browser,
    }
}

/// The sign-in page, when it cannot be told whether a code is owed.
async fn closed(state: &AppState) -> Response {
    let text = state.inner.i18n.get("staff-login-unavailable");
    let door = crate::staff::Door::read(state).await;
    crate::staff::login_page(state, &door, Some(&text), StatusCode::SERVICE_UNAVAILABLE)
}

/// The sign-in page, for who has to begin again.
async fn again(state: &AppState) -> Response {
    let text = state.inner.i18n.get("second-factor-lost");
    let door = crate::staff::Door::read(state).await;
    let mut response =
        crate::staff::login_page(state, &door, Some(&text), StatusCode::UNAUTHORIZED);
    set_cookie(&mut response, &expired_cookie(COOKIE));
    response
}

/// Who waits in this browser, and what they owe now.
async fn waiting(state: &AppState, headers: &HeaderMap) -> Result<(Halfway, Owes), Box<Response>> {
    let browser = cookie(headers, COOKIE).unwrap_or_default();
    let halfway = state
        .second_factor
        .halfway
        .see(of(&browser), Timestamp::now());
    let Some(halfway) = halfway else {
        return Err(Box::new(again(state).await));
    };
    match standing(state, halfway.identity.id).await {
        Ok(Some(standing)) => {
            let owes = owes(&standing, &halfway.by);
            Ok((halfway, owes))
        }
        _ => Err(Box::new(closed(state).await)),
    }
}

/// Ends the wait and starts the session, once: two answers of the same page open one.
async fn enter(state: &AppState, headers: &HeaderMap, origin: Origin, with_code: bool) -> Response {
    let browser = cookie(headers, COOKIE).unwrap_or_default();
    let halfway = state
        .second_factor
        .halfway
        .take(of(&browser), Timestamp::now());
    let Some(halfway) = halfway else {
        return again(state).await;
    };
    // The account may have been disabled, or have lost a permission, while the page was open.
    let directory = std::sync::Arc::clone(&state.inner.staff);
    let login = halfway.identity.login.clone();
    let read = tokio::task::spawn_blocking(move || directory.by_login(&login)).await;
    let Ok(Ok(account)) = read else {
        return closed(state).await;
    };
    let identity = account
        .filter(|account| account.id == halfway.identity.id)
        .and_then(|account| account.admitted().ok());
    let Some(identity) = identity else {
        return again(state).await;
    };
    let how = (origin, halfway.by, with_code);
    let mut response = admit(state, identity, halfway.branch, how).await;
    set_cookie(&mut response, &expired_cookie(COOKIE));
    response
}

fn code_page(
    state: &AppState,
    halfway: &Halfway,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let login = &halfway.identity.login;
    let key = halfway
        .key
        .as_ref()
        .and_then(|key| shown(state, login, key));
    let (status, refused) = refused.map_or((StatusCode::OK, None), |(status, text)| {
        (status, Some(text))
    });
    let mut response = render(&CodeAtTheDoor {
        t: &state.inner.i18n,
        csrf: &halfway.csrf,
        page: PAGE,
        again: LOGIN,
        login,
        key,
        refused,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    not_kept(response)
}

/// `GET /equipe/login/codigo`.
pub(super) async fn page(State(state): State<AppState>, parts: Parts) -> Response {
    let headers = &parts.headers;
    let (halfway, owes) = match waiting(&state, headers).await {
        Ok(waiting) => waiting,
        Err(response) => return *response,
    };
    match (owes, &halfway.key) {
        (Owes::Nothing, _) => enter(&state, headers, origin(&parts), false).await,
        // Taken away while the page was open.
        (Owes::TurningOn, None) => again(&state).await,
        (Owes::Code, _) => {
            let gone = super::keys_gone(&state, halfway.identity.id).await;
            let words = gone.then(|| NotProved::KeysGone.words(&state));
            let halfway = Halfway {
                key: None,
                ..halfway
            };
            code_page(&state, &halfway, words)
        }
        (Owes::TurningOn, Some(_)) => code_page(&state, &halfway, None),
    }
}

/// The code typed.
#[derive(Deserialize)]
pub(super) struct Typed {
    csrf: String,
    code: String,
}

/// `POST /equipe/login/codigo`.
pub(super) async fn answer(
    State(state): State<AppState>,
    parts: Parts,
    Form(form): Form<Typed>,
) -> Response {
    let headers = &parts.headers;
    let (halfway, owes) = match waiting(&state, headers).await {
        Ok(waiting) => waiting,
        Err(response) => return *response,
    };
    if !tokens_match(&halfway.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (staff, origin) = (halfway.identity.id, origin(&parts));
    match (owes, halfway.key.clone()) {
        (Owes::Nothing, _) => enter(&state, headers, origin, false).await,
        (Owes::TurningOn, None) => again(&state).await,
        (Owes::TurningOn, Some(key)) => match turn_on(&state, staff, key, form.code).await {
            Ok(codes) => {
                let entered = enter(&state, headers, origin, true).await;
                with_codes(&state, entered, &codes)
            }
            Err(refused) => code_page(&state, &halfway, Some(refused.words(&state))),
        },
        (Owes::Code, _) => {
            let halfway = Halfway {
                key: None,
                ..halfway
            };
            let who = (staff, halfway.identity.login.as_str());
            match prove(&state, who, form.code, origin).await {
                Ok(()) => enter(&state, headers, origin, true).await,
                Err(refused) => {
                    let mut response = code_page(&state, &halfway, Some(refused.words(&state)));
                    if let NotProved::Waiting(left) = refused {
                        let seconds = crate::staff::wait_seconds(left).into();
                        response.headers_mut().insert(header::RETRY_AFTER, seconds);
                    }
                    response
                }
            }
        }
    }
}

/// The recovery codes, in the place of the first page of the session that `entered` starts:
/// the page leads there.
fn with_codes(state: &AppState, entered: Response, codes: &[RecoveryCode]) -> Response {
    let next = entered.headers().get(header::LOCATION);
    let Some(next) = next.and_then(|next| next.to_str().ok()) else {
        // The session did not start, and the answer says why.
        return entered;
    };
    let mut response = render(&CodesAtTheDoor {
        t: &state.inner.i18n,
        codes: codes.iter().map(RecoveryCode::shown).collect(),
        next,
    });
    for one in entered.headers().get_all(header::SET_COOKIE) {
        (response.headers_mut()).append(header::SET_COOKIE, one.clone());
    }
    not_kept(response)
}
