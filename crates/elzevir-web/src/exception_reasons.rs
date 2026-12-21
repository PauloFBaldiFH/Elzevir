// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the reasons the desk offers for an exception
//! (docs/specs/circulation/desk-exceptions.md, items 4 to 7).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_settings::{
    CirculationSettingsCommand, CirculationSettingsError, CirculationSettingsRefusal,
    CirculationSettingsStore,
};
use elzevir_app::desk_exceptions::{ExceptionReasonChange, ExceptionReasonId};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{I18n, Notice, StaffExceptionReasons};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::circulation_choices::open_for;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The signed-in operator and the choices, for who keeps the reasons
/// (docs/specs/operations/staff-profiles.md, item 43d).
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CirculationSettingsStore>), Box<Response>> {
    open_for(state, headers, &[Permission::MoneyPolicy])
}

/// The page, with the notices of the last change.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    store: Arc<dyn CirculationSettingsStore>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(reasons)) = tokio::task::spawn_blocking(move || store.exception_reasons()).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let offered: Vec<(i64, String)> = reasons
        .into_iter()
        .filter(|reason| !reason.retired)
        .map(|reason| (reason.id.0, reason.name))
        .collect();
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffExceptionReasons {
        t,
        csrf: &session.csrf,
        notices,
        total: t.get_numbers(
            "exception-reasons-total",
            &[("count", u64::try_from(offered.len()).unwrap_or(u64::MAX))],
        ),
        reasons: offered,
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/admin/escolhas/motivos`.
pub(crate) async fn reasons(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, store)) => page(&state, &session, store, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A reason added, renamed or retired.
#[derive(Deserialize)]
pub(crate) struct ReasonForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    retire: Option<String>,
}

/// The change the form asks for, if it asks for one.
fn asked(form: ReasonForm) -> Option<ExceptionReasonChange> {
    Some(
        match (form.id.map(ExceptionReasonId), form.retire.is_some()) {
            (Some(id), true) => ExceptionReasonChange::Retire {
                id,
                name: form.name,
            },
            (Some(id), false) => ExceptionReasonChange::Rename {
                id,
                name: form.name,
            },
            (None, false) => ExceptionReasonChange::Add { name: form.name },
            (None, true) => return None,
        },
    )
}

/// What a refused change says: the fact, the name and the next step.
fn refusal_text(t: &I18n, refusal: CirculationSettingsRefusal, name: &str) -> Option<String> {
    match refusal {
        CirculationSettingsRefusal::ExceptionReason(refusal) => Some(t.get_texts(
            refusal.message_key(),
            &[
                ("name", name.trim()),
                (
                    "max",
                    &elzevir_app::desk_exceptions::MAX_REASON_CHARS.to_string(),
                ),
            ],
        )),
        _ => None,
    }
}

/// `POST /equipe/admin/escolhas/motivos`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReasonForm>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(change) = asked(form) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let name = change.name().to_owned();
    let saved = if matches!(change, ExceptionReasonChange::Retire { .. }) {
        "exception-reasons-retired"
    } else {
        "exception-reasons-saved"
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&store);
    let done = tokio::task::spawn_blocking(move || {
        writer.change(actor, CirculationSettingsCommand::ExceptionReason(change))
    })
    .await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(())) => vec![ok(t.get_with(saved, "name", name.trim()))],
        Ok(Err(CirculationSettingsError::Refused(refusal))) => {
            match refusal_text(t, refusal, &name) {
                Some(text) => vec![refused(text)],
                None => return StatusCode::BAD_REQUEST.into_response(),
            }
        }
        Ok(Err(CirculationSettingsError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationSettingsError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    page(&state, &session, store, notices).await
}
