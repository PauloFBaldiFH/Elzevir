// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of purchase suggestions (docs/specs/acquisitions/suggestions.md,
//! items 13 and 23).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::purchase_suggestions::{PurchaseSuggestions, ReasonChange, ReasonId, ReasonList};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{Notice, ReasonListView, StaffSuggestionReasons};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The signed-in operator with the purchase suggestions permission and the store, or the
/// answer that ends the request (item 23).
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn PurchaseSuggestions>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(suggestions) = state.suggestions.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::PurchaseSuggestions) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, suggestions))
}

/// The page, with the notices of the last change.
async fn reasons_page(
    state: &AppState,
    session: &ActiveSession,
    suggestions: Arc<dyn PurchaseSuggestions>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(reasons)) = tokio::task::spawn_blocking(move || suggestions.reasons()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let lists = [
        (ReasonList::Reader, "suggestion-reasons-reader"),
        (ReasonList::Staff, "suggestion-reasons-staff"),
    ]
    .into_iter()
    .map(|(list, key)| ReasonListView {
        list: list.as_str(),
        title: t.get(key),
        hint: t.get(&format!("{key}-hint")),
        reasons: reasons
            .iter()
            .filter(|reason| reason.list == list)
            .map(|reason| (reason.id.0, reason.name.clone()))
            .collect(),
    })
    .collect();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffSuggestionReasons {
        t,
        csrf: &session.csrf,
        notices,
        lists,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/motivos`.
pub(crate) async fn reasons(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, suggestions)) => reasons_page(&state, &session, suggestions, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A reason added to a list, renamed or removed.
#[derive(Deserialize)]
pub(crate) struct ReasonForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    list: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
}

impl ReasonForm {
    /// The change the form asks for; `None` for a form no page sends.
    fn change(self) -> Option<ReasonChange> {
        let list = self.list.as_deref().map(ReasonList::from_name);
        match (self.id.map(ReasonId), list, self.remove.is_some()) {
            (Some(id), None, true) => Some(ReasonChange::Remove { id }),
            (Some(id), None, false) => Some(ReasonChange::Rename {
                id,
                name: self.name,
            }),
            (None, Some(Some(list)), false) => Some(ReasonChange::Add {
                list,
                name: self.name,
            }),
            _ => None,
        }
    }
}

/// `POST /equipe/aquisicao/motivos`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReasonForm>,
) -> Response {
    let (session, suggestions) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(change) = form.change() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&suggestions);
    let done = tokio::task::spawn_blocking(move || writer.change_reason(actor, change)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(Ok(()))) => vec![ok(t.get("suggestion-reasons-saved"))],
        Ok(Ok(Err(refusal))) => vec![refused(t.get(refusal.message_key()))],
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    reasons_page(&state, &session, suggestions, notices).await
}
