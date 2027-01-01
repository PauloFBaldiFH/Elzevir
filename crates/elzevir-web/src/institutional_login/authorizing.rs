// SPDX-License-Identifier: GPL-3.0-or-later
//! Whoever authorizes a desk exception at the desk of somebody else proves who they are at the
//! institution's sign-in, for the next exception alone
//! (docs/specs/operations/institutional-login.md, item 38). The session of the desk goes on
//! as it was.

use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::desk_exceptions::Authorizer;
use elzevir_app::sign_in_providers::{Attempt, NotConfirmed, ProviderId};
use elzevir_app::staff::StaffId;
use elzevir_web_templates::ExceptionAuthorized;
use jiff::Timestamp;

use super::attempts::Purpose;
use super::door::{self, Back, NotProved, NotSent};
use super::patrons::leave_address;
use crate::session::ProvedAgain;
use crate::staff::{current_session, origin};
use crate::{AppState, render};

/// How long the page is read before it goes on to leave the provider, in seconds.
const READ_FOR: u8 = 8;

/// Where an exception is authorized: the name of each provider, and where it begins.
pub(crate) fn ways_to_authorize(state: &AppState) -> Vec<(String, String)> {
    let offered = state.institution.offered();
    let way = |id: ProviderId| format!("{}/autorizar", door::page_of(id));
    let ways = offered.iter().map(|one| (one.name.clone(), way(one.id)));
    ways.collect()
}

/// `GET /equipe/entrar/{id}/autorizar`: the link of the form of an exception, in a page of its
/// own. It changes nothing here.
pub(super) async fn begin(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    parts: Parts,
) -> Response {
    let Some(session) = current_session(&state, &parts.headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(provider) = door::offered(&state, id).await else {
        return refused(&state, "staff-by-provider-gone", None);
    };
    let name = provider.entry.name.clone();
    let purpose = Purpose::Authorize(session.identity.id);
    match door::go(&state, provider, purpose, origin(&parts)).await {
        Ok(response) => response,
        Err(NotSent::Failed(failure)) => refused(&state, door::words(&failure), Some(&name)),
        Err(NotSent::Broken) => refused(&state, "staff-login-unavailable", None),
    }
}

/// The page of an authorization, saying why there is none.
fn refused(state: &AppState, key: &'static str, name: Option<&str>) -> Response {
    let t = &state.inner.i18n;
    let text = t.get_with(key, "provider", name.unwrap_or_default());
    page(state, Err(text), None)
}

fn page(state: &AppState, said: Result<&Authorizer, String>, leaves_at: Option<&str>) -> Response {
    let (login, refused) = match said {
        Ok(authorizer) => (Some(authorizer.login.as_str()), None),
        Err(why) => (None, Some(why)),
    };
    let status = match refused {
        Some(_) => StatusCode::UNPROCESSABLE_ENTITY,
        None => StatusCode::OK,
    };
    let mut response = render(&ExceptionAuthorized {
        t: &state.inner.i18n,
        login,
        refused,
        leaves_at,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    // The desk is not the computer of who authorized: their sign-in does not stay in it.
    if let Some(goes_on) =
        leaves_at.and_then(|at| HeaderValue::try_from(format!("{READ_FOR}; url={at}")).ok())
    {
        response.headers_mut().insert(header::REFRESH, goes_on);
    }
    response
}

/// The browser of the desk of `operator` came back with somebody proved.
pub(super) async fn arrive(
    state: &AppState,
    headers: &HeaderMap,
    (attempt, operator): (Attempt, StaffId),
    back: Back,
    now: Timestamp,
) -> Response {
    let before = attempt.provider.clone();
    let (sent, provider) = (attempt.sent_at(), before.named());
    let name = Some(provider.name.as_str());
    let answer = match door::end(state, attempt, back, now).await {
        Ok(answer) => answer,
        Err(NotProved::Failed(failure)) => return refused(state, door::words(&failure), name),
        Err(NotProved::Changed) => return refused(state, "staff-by-provider-gone", name),
        Err(NotProved::Broken) => return refused(state, "staff-login-unavailable", name),
    };
    // From here on somebody is signed in there, whatever becomes of the authorization.
    let leaves_at = leave_address(&answer, &before);
    let leaves_at = leaves_at.as_deref();
    let t = &state.inner.i18n;
    let refused = |key: &str| {
        let text = t.get_with(key, "provider", &provider.name);
        page(state, Err(text), leaves_at)
    };
    let still = door::offered(state, provider.id.0).await;
    if !still.is_some_and(|one| one.entry.proves_as(&before.entry)) {
        return refused("staff-by-provider-gone");
    }
    if let Err(why) = answer.confirms(sent) {
        return refused(match why {
            NotConfirmed::Unsaid => "authorize-by-provider-unsaid",
            NotConfirmed::Before => "authorize-by-provider-before",
        });
    }
    let identity = match door::admitted(state, &provider, &answer.person).await {
        Ok(identity) => identity,
        Err(key) => return refused(key),
    };
    let authorizer = match crate::on_the_spot::authorizer(state, identity) {
        Ok(authorizer) => authorizer,
        Err(why) => return page(state, Err(why), leaves_at),
    };
    let kept = current_session(state, headers)
        .filter(|session| session.identity.id == operator)
        .is_some_and(|session| {
            let what = ProvedAgain::Exception(authorizer.clone());
            let now = (None, Instant::now());
            state.inner.sessions.prove_again(&session.csrf, what, now)
        });
    if kept {
        page(state, Ok(&authorizer), leaves_at)
    } else {
        refused("authorize-by-provider-session")
    }
}
