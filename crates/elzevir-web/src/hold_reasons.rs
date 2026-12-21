// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the reasons for cancelling a hold (docs/specs/circulation/holds.md,
//! item 20).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError};
use elzevir_app::hold_reasons::{CancellationReasonId, ReasonChange};
use elzevir_app::loans::LoanDesk;
use elzevir_web_templates::{Notice, StaffHoldReasons};
use serde::Deserialize;

use crate::circulation::{back_office, ok, refusal_notices, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The page, with the notices of the last change.
async fn reasons_page(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(reasons)) = tokio::task::spawn_blocking(move || loans.cancellation_reasons()).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffHoldReasons {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notices,
        reasons: reasons
            .into_iter()
            .map(|reason| (reason.id.0, reason.name))
            .collect(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/motivos`.
pub(crate) async fn reasons(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match back_office(&state, &headers) {
        Ok((session, _, loans)) => reasons_page(&state, &session, loans, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A reason added, renamed or removed.
#[derive(Deserialize)]
pub(crate) struct ReasonForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
}

/// `POST /equipe/circulacao/motivos`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReasonForm>,
) -> Response {
    let (session, _, loans) = match back_office(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let change = match (form.id.map(CancellationReasonId), form.remove.is_some()) {
        (Some(id), true) => ReasonChange::Remove { id },
        (Some(id), false) => ReasonChange::Rename {
            id,
            name: form.name,
        },
        (None, false) => ReasonChange::Add { name: form.name },
        (None, true) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&loans);
    let done = tokio::task::spawn_blocking(move || {
        writer.circulate(actor, CirculationCommand::ChangeCancellationReason(change))
    })
    .await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(_)) => vec![ok(t.get("hold-reasons-saved"))],
        Ok(Err(CirculationDeskError::Refused(refusal))) => refusal_notices(t, &refusal),
        Ok(Err(CirculationDeskError::Busy)) => vec![refused(t.get("circulation-busy"))],
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    reasons_page(&state, &session, loans, notices).await
}
