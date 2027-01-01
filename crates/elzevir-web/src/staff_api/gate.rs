// SPDX-License-Identifier: GPL-3.0-or-later
//! The way in of every address of the staff API: who calls, whether they may, and the record
//! of the call (docs/specs/operations/staff-api.md, items 9, 11 to 13, 16 and 26).
//!
//! It stands before all the routes and reads what each address needs from [`OPERATIONS`], so an
//! address nobody declared there answers nothing.
//!
//! Koha: `Koha::REST::V1::Auth::authenticate_api_request` and `x-koha-authorization`.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{MatchedPath, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::system_accounts::{Call, Caller, SystemKeyId, may_call_from};
use elzevir_domain::patron::PatronId;
use serde::Serialize;

use super::limits::Of;
use super::{OPERATIONS, PREFIX, StaffApi, retry_after, unavailable};
use crate::AppState;
use crate::api::{bearer_text, error, unauthorized};

/// What an operation asks of who calls it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Needs {
    /// Nothing: it is the same for everybody, and is not on record.
    Nothing,
    /// A key, which the operation itself checks.
    Key,
    /// A token of any enabled account.
    Account,
    /// A token of an account with this permission.
    Permission(Permission),
}

/// Left in an answer by an operation that found out by itself who called.
#[derive(Debug, Clone, Copy)]
pub(super) struct Identified(pub(super) StaffId, pub(super) SystemKeyId);

/// Left in an answer by an operation that opened patrons.
#[derive(Debug, Clone, Default)]
pub(super) struct OpenedPatrons(pub(super) Vec<PatronId>);

/// `403` for who lacks `permission` (item 13).
fn lacks(permission: Permission) -> Response {
    #[derive(Serialize)]
    struct Body {
        error: &'static str,
        permission: &'static str,
    }
    let body = Json(Body {
        error: "forbidden",
        permission: permission.as_str(),
    });
    (StatusCode::FORBIDDEN, body).into_response()
}

/// `403` for an address that is not one of the account's (item 9).
pub(super) fn from_elsewhere() -> Response {
    #[derive(Serialize)]
    struct Body {
        error: &'static str,
        reason: &'static str,
    }
    let body = Json(Body {
        error: "forbidden",
        reason: "address",
    });
    (StatusCode::FORBIDDEN, body).into_response()
}

/// The account and the key, read again now: a key that ended, an account that was disabled and a
/// permission that was taken away count at once.
pub(super) async fn caller(
    api: &StaffApi,
    (staff, key): (StaffId, SystemKeyId),
    today: jiff::civil::Date,
) -> Result<Option<Caller>, ()> {
    let accounts = Arc::clone(&api.accounts);
    tokio::task::spawn_blocking(move || accounts.caller(staff, key, today))
        .await
        .map_err(drop)?
        .map_err(drop)
}

/// Who calls with the token in `headers`.
async fn bearer(
    state: &AppState,
    api: &StaffApi,
    headers: &HeaderMap,
) -> Result<Option<Caller>, ()> {
    let named = bearer_text(headers).and_then(|token| api.tokens.find(token, Instant::now()));
    match named {
        Some(named) => caller(api, named, crate::circulation::now(state).date()).await,
        None => Ok(None),
    }
}

/// Lets through what is not of the staff API, and answers for all that is.
pub(crate) async fn gate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = (request.extensions().get::<MatchedPath>())
        .map(MatchedPath::as_str)
        .filter(|path| path.starts_with(PREFIX));
    let Some(path) = path.map(str::to_owned) else {
        return next.run(request).await;
    };
    let Some(api) = state.modules.staff_api().cloned() else {
        return crate::api::unknown().await;
    };
    let method = request.method().as_str().to_owned();
    let needs = OPERATIONS
        .iter()
        .find(|operation| operation.path == path && operation.method == method)
        .map(|operation| operation.needs);
    if needs == Some(Needs::Nothing) {
        return next.run(request).await;
    }
    // On its own: whoever hangs up in the middle does not take a call out of the record.
    let answer = tokio::spawn(answered(state, api, (path, method, needs), request, next));
    answer.await.unwrap_or_else(|_| unavailable())
}

async fn answered(
    state: AppState,
    api: StaffApi,
    (path, method, needs): (String, String, Option<Needs>),
    mut request: Request,
    next: Next,
) -> Response {
    let (started, at) = (Instant::now(), crate::circulation::now(&state).timestamp());
    let origin = (request.extensions())
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|peer| peer.0.ip().to_canonical());
    let caller = match needs {
        Some(Needs::Account | Needs::Permission(_)) => {
            bearer(&state, &api, request.headers()).await
        }
        _ => Ok(None),
    };
    let Ok(caller) = caller else {
        return unavailable();
    };
    let of = match (&caller, needs) {
        (Some(caller), _) => Of::Account(caller.staff),
        (None, Some(Needs::Key)) => Of::Key(origin),
        (None, _) => Of::Nobody(origin),
    };
    let place = match api.limits.enter(of, started) {
        Ok(place) => place,
        Err(left) => return retry_after(left),
    };
    let named = caller.as_ref().map(|caller| (caller.staff, caller.key));
    let mut response = match (caller, needs) {
        (_, None) => error(StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"),
        (None, Some(Needs::Key)) => next.run(request).await,
        (None, _) => unauthorized(),
        (Some(caller), _) if !may_call_from(&caller.networks, origin) => from_elsewhere(),
        (Some(caller), Some(Needs::Permission(needed)))
            if !caller.permissions.contains(&needed) =>
        {
            lacks(needed)
        }
        (Some(caller), _) => {
            request.extensions_mut().insert(caller);
            next.run(request).await
        }
    };
    let identified = response.extensions().get::<Identified>();
    let patrons = response.extensions().get::<OpenedPatrons>().cloned();
    let call = Call {
        at,
        caller: named.or_else(|| identified.map(|&Identified(staff, key)| (staff, key))),
        origin,
        method,
        path,
        status: response.status().as_u16(),
        took_ms: u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX),
        patrons: patrons.unwrap_or_default().0,
        busy_before: place.busy_before,
    };
    let accounts = Arc::clone(&api.accounts);
    let kept = tokio::task::spawn_blocking(move || accounts.record(call)).await;
    if !matches!(kept, Ok(Ok(()))) {
        // An answer that is not on record does not leave.
        return unavailable();
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
