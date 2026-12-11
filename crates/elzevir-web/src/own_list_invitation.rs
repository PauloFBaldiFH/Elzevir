// SPDX-License-Identifier: GPL-3.0-or-later
//! Accepting an invitation link to a patron's list (docs/specs/opac/lists.md, item 23):
//! the patron signs in, sees the list's name and its owner's given name, and accepts. A
//! link works once, for 14 days; the server keeps only its key's hash.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::patron_lists::{
    Invitation, PatronListChange, PatronListOutput, PatronListRefusal, PatronListsError,
};
use elzevir_app::record_lists::ListId;
use elzevir_domain::record_list::ListStanding;
use elzevir_web_templates::{InvitedList, Notice, OpacListInvitation};
use jiff::Timestamp;
use serde::Deserialize;

use crate::circulation::refused;
use crate::own_lists::{Opened, page_of, send};
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::security::tokens_match;
use crate::{AppState, render};

/// Where an invitation link leads.
const INVITATION: &str = "/conta/listas/convite";

/// The page of an invitation link (item 23).
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(INVITATION, get(open_link).post(accept))
}

/// The key of a link as the server makes it: 64 lowercase hexadecimal characters
/// (item 22); `None` for anything else, which no link carries.
fn key(text: &str) -> Option<&str> {
    let fits = text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    fits.then_some(text)
}

/// The signed-in patron and the lists, or the answer that ends the request: 404 while
/// patrons do not share lists, the sign-in page that comes back to the link without a
/// session.
fn opened(state: &AppState, headers: &HeaderMap, key: &str) -> Result<Opened, Box<Response>> {
    let (Some(lists), Some(_)) = (
        state.patron_lists.clone(),
        state.inner.config.list_sharing.as_ref(),
    ) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Box::new(sign_in_then(&format!("{INVITATION}?chave={key}"))));
    };
    Ok((session, lists))
}

/// The page with `notice`, the list while it can be accepted and the list's page when the
/// patron owns or shares it already, answered with `status`.
fn page(
    state: &AppState,
    csrf: &str,
    (notice, invited, href): (Option<Notice>, Option<InvitedList>, Option<String>),
    status: StatusCode,
) -> Response {
    let mut response = render(&OpacListInvitation {
        t: &state.inner.i18n,
        csrf,
        notice,
        invited,
        href,
    });
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    no_store(response)
}

/// The answer to a link that cannot be accepted: gone (410), or the patron's own or
/// shared list (409) with a way to it.
fn refusal_page(state: &AppState, csrf: &str, refusal: PatronListRefusal) -> Response {
    let t = &state.inner.i18n;
    let notice = Some(refused(t.get(refusal.message_key())));
    match refusal {
        PatronListRefusal::OwnList(list) | PatronListRefusal::AlreadyShared(list) => page(
            state,
            csrf,
            (notice, None, Some(page_of(list))),
            StatusCode::CONFLICT,
        ),
        PatronListRefusal::Invalid(_) => page(
            state,
            csrf,
            (notice, None, None),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        PatronListRefusal::LinkGone
        | PatronListRefusal::Unknown(_)
        | PatronListRefusal::OwnerOnly(_)
        | PatronListRefusal::UnknownInstance(_)
        | PatronListRefusal::NotSharee(_)
        | PatronListRefusal::OwnerStays(_) => {
            page(state, csrf, (notice, None, None), StatusCode::GONE)
        }
    }
}

/// Query string and form of the link.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct LinkFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    chave: String,
}

/// `GET /conta/listas/convite?chave=...`: the list's name and its owner's given name with
/// "Accept", after signing in (item 23).
pub(crate) async fn open_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(fields): Query<LinkFields>,
) -> Response {
    let typed = key(&fields.chave).unwrap_or_default();
    let (session, lists) = match opened(&state, &headers, typed) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if typed.is_empty() {
        return refusal_page(&state, &session.csrf, PatronListRefusal::LinkGone);
    }
    let (patron, hash) = (session.identity.id, key_hash(typed));
    let read = tokio::task::spawn_blocking(move || {
        let Some(invitation) = lists.invitation(&hash, Timestamp::now())? else {
            return Ok(None);
        };
        let standing = lists
            .patron_list(patron, invitation.list)?
            .map(|list| list.standing);
        Ok::<_, PatronListsError>(Some((invitation, standing)))
    })
    .await;
    let (invitation, standing) = match read {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => return refusal_page(&state, &session.csrf, PatronListRefusal::LinkGone),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let list = invitation.list;
    match standing {
        Some(ListStanding::Owner) => {
            refusal_page(&state, &session.csrf, PatronListRefusal::OwnList(list))
        }
        Some(ListStanding::Sharee) => refusal_page(
            &state,
            &session.csrf,
            PatronListRefusal::AlreadyShared(list),
        ),
        Some(ListStanding::Stranger) | None => {
            let invited = invited(&state, &invitation, typed);
            page(
                &state,
                &session.csrf,
                (None, Some(invited), None),
                StatusCode::OK,
            )
        }
    }
}

/// What the page says about `invitation`, with the key "Accept" sends.
fn invited(state: &AppState, invitation: &Invitation, key: &str) -> InvitedList {
    let t = &state.inner.i18n;
    let text = match invitation.owner_name.as_deref() {
        Some(name) => t.get_texts(
            "opac-list-invitation-from",
            &[("name", name), ("list", &invitation.name)],
        ),
        None => t.get_with("opac-list-invitation-list", "list", &invitation.name),
    };
    InvitedList {
        text,
        key: key.to_owned(),
    }
}

/// `POST /conta/listas/convite`: the patron accepts and sees the list (item 23).
pub(crate) async fn accept(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<LinkFields>,
) -> Response {
    let typed = key(&fields.chave).unwrap_or_default();
    let (session, lists) = match opened(&state, &headers, typed) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&fields.csrf, &session.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if typed.is_empty() {
        return refusal_page(&state, &session.csrf, PatronListRefusal::LinkGone);
    }
    let change = PatronListChange::Accept {
        key_hash: key_hash(typed),
    };
    match send(Arc::clone(&lists), &session, change).await {
        Ok(PatronListOutput::Saved(list)) => accepted(list),
        Err(PatronListsError::Refused(refusal)) => refusal_page(&state, &session.csrf, refusal),
        Ok(PatronListOutput::Deleted(_))
        | Err(PatronListsError::Busy | PatronListsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The list just shared with the patron.
fn accepted(list: ListId) -> Response {
    Redirect::to(&format!("{}?aviso=aceita", page_of(list))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_key_the_server_could_make_is_read() {
        let made = "0123456789abcdef".repeat(4);
        assert_eq!(key(&made), Some(made.as_str()));
        assert_eq!(key(&made.to_uppercase()), None);
        assert_eq!(key(made.get(1..).unwrap()), None);
        assert_eq!(key(&format!("{made}0")), None);
        assert_eq!(key(&"g".repeat(64)), None);
        assert_eq!(key(""), None);
    }
}
