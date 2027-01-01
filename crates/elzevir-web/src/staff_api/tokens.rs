// SPDX-License-Identifier: GPL-3.0-or-later
//! `POST /api/v1/staff/tokens`: a key for a token of one hour
//! (docs/specs/operations/staff-api.md, items 6 to 9).
//!
//! Koha: `Koha::REST::V1::OAuth::token`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use axum::Form;
use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::staff::StaffId;
use elzevir_app::system_accounts::{KeyHolder, SystemKeyId, from_basic, may_call_from};
use serde::{Deserialize, Serialize};

use super::gate::{Identified, caller, from_elsewhere};
use super::{StaffApi, retry_after, unavailable};
use crate::AppState;
use crate::security::{random_token, tokens_match};

/// How long a token lasts (item 7).
const LASTS: Duration = Duration::from_hours(1);
/// The most tokens a key has at once. A system that asks for one at each call loses the
/// oldest, and not the memory of the server.
const MOST: usize = 20;

struct Token {
    staff: StaffId,
    key: SystemKeyId,
    until: Instant,
}

/// The tokens, in memory alone, under the digest of each.
#[derive(Default)]
pub(super) struct Tokens(Mutex<HashMap<String, Token>>);

impl Tokens {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Token>> {
        // A poisoned lock only means a request panicked while it added or removed one.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn issue(
        &self,
        (staff, key): (StaffId, SystemKeyId),
        now: Instant,
    ) -> Result<String, getrandom::Error> {
        let token = random_token()?;
        let mut live = self.lock();
        live.retain(|_, token| now < token.until);
        let mut of_key: Vec<(Instant, String)> = live
            .iter()
            .filter(|(_, token)| token.key == key)
            .map(|(digest, token)| (token.until, digest.clone()))
            .collect();
        of_key.sort_unstable();
        for (_, oldest) in of_key.iter().rev().skip(MOST - 1) {
            live.remove(oldest);
        }
        let until = now + LASTS;
        live.insert(key_hash(&token), Token { staff, key, until });
        Ok(token)
    }

    /// Whose `token` is, while it lasts.
    pub(super) fn find(&self, token: &str, now: Instant) -> Option<(StaffId, SystemKeyId)> {
        let live = self.lock();
        let found = live.get(&key_hash(token))?;
        (now < found.until).then_some((found.staff, found.key))
    }
}

/// The body of the request, as the standard names its fields.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    grant_type: String,
    client_id: String,
    client_secret: String,
}

#[derive(Serialize)]
struct Issued {
    access_token: String,
    token_type: &'static str,
    expires_in: u64,
}

/// A refusal with the words of the standard (RFC 6749, section 5.2).
fn no(status: StatusCode, error: &'static str) -> Response {
    crate::api::error(status, error)
}

fn invalid_client() -> Response {
    let mut response = no(StatusCode::UNAUTHORIZED, "invalid_client");
    response
        .headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Basic"));
    response
}

/// The identifier and the secret, in the header or in the form, and not in both.
fn credentials(parts: &Parts, asked: Asked) -> Result<(String, String), Box<Response>> {
    let in_form = !asked.client_id.is_empty() || !asked.client_secret.is_empty();
    let Some(header) = parts.headers.get(header::AUTHORIZATION) else {
        return if in_form {
            Ok((asked.client_id, asked.client_secret))
        } else {
            Err(invalid_client().into())
        };
    };
    if in_form {
        return Err(no(StatusCode::BAD_REQUEST, "invalid_request").into());
    }
    (header.to_str().ok())
        .and_then(from_basic)
        .ok_or_else(|| invalid_client().into())
}

/// `POST /api/v1/staff/tokens`.
pub(super) async fn issue(
    State(state): State<AppState>,
    parts: Parts,
    body: Result<Form<Asked>, FormRejection>,
) -> Response {
    let Some(api) = state.modules.staff_api().cloned() else {
        return crate::api::unknown().await;
    };
    let Ok(Form(asked)) = body else {
        return no(StatusCode::BAD_REQUEST, "invalid_request");
    };
    if asked.grant_type != "client_credentials" {
        return no(StatusCode::BAD_REQUEST, "unsupported_grant_type");
    }
    let (identifier, secret) = match credentials(&parts, asked) {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let origin = crate::staff::origin(&parts);
    // The library's number of wrong passwords counts for the keys too (item 8).
    api.refusals.wait_as(&state.sign_ins);
    let started = Instant::now();
    if let Err(left) = api.refusals.attempt(&identifier, origin, started) {
        return retry_after(left);
    }
    let today = crate::circulation::now(&state).date();
    let Ok(holder) = holder(&api, identifier.clone(), today).await else {
        api.refusals.not_refused(&identifier, origin, started);
        return unavailable();
    };
    // An identifier that is not there is compared too, and answered with the same words.
    let kept = (holder.as_ref()).map_or_else(|| key_hash(""), |holder| holder.secret_hash.clone());
    let right = tokens_match(&kept, &key_hash(&secret));
    let named = (holder.as_ref()).map(|holder| Identified(holder.staff, holder.key));
    let Some(holder) = holder.filter(|_| right) else {
        // The library sees on the account's page that someone tried its key.
        let mut response = invalid_client();
        if let Some(named) = named {
            response.extensions_mut().insert(named);
        }
        return response;
    };
    api.refusals.signed_in(&identifier, origin, started);
    let who = (holder.staff, holder.key);
    let refused = match caller(&api, who, today).await {
        Ok(Some(caller)) if may_call_from(&caller.networks, origin) => None,
        Ok(Some(_)) => Some(from_elsewhere()),
        // Ended since it was read.
        Ok(None) => Some(invalid_client()),
        Err(()) => Some(unavailable()),
    };
    if let Some(mut response) = refused {
        response.extensions_mut().insert(Identified(who.0, who.1));
        return response;
    }
    let Ok(access_token) = api.tokens.issue(who, Instant::now()) else {
        return unavailable();
    };
    let mut response = Json(Issued {
        access_token,
        token_type: "Bearer",
        expires_in: LASTS.as_secs(),
    })
    .into_response();
    response
        .extensions_mut()
        .insert(Identified(holder.staff, holder.key));
    response
}

async fn holder(
    api: &StaffApi,
    identifier: String,
    today: jiff::civil::Date,
) -> Result<Option<KeyHolder>, ()> {
    let accounts = Arc::clone(&api.accounts);
    tokio::task::spawn_blocking(move || accounts.holder(&identifier, today))
        .await
        .map_err(drop)?
        .map_err(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_lasts_an_hour_and_the_oldest_of_a_key_give_way() {
        let tokens = Tokens::default();
        let start = Instant::now();
        let (one, other) = ((StaffId(1), SystemKeyId(1)), (StaffId(2), SystemKeyId(2)));
        let first = tokens.issue(one, start).unwrap();
        let kept = tokens.issue(other, start).unwrap();
        assert_eq!(tokens.find(&first, start), Some(one));
        assert_eq!(tokens.find("another", start), None);
        for turn in 1..=20 {
            tokens
                .issue(one, start + Duration::from_secs(turn))
                .unwrap();
        }
        assert_eq!(tokens.find(&first, start + Duration::from_secs(30)), None);
        assert_eq!(tokens.lock().len(), MOST + 1);
        assert_eq!(tokens.find(&kept, start + LASTS), None);
        assert_eq!(
            tokens.find(&kept, start + Duration::from_secs(LASTS.as_secs() - 1)),
            Some(other)
        );
    }
}
