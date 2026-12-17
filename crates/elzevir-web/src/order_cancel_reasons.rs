// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's reasons for cancelling an order line (docs/specs/acquisitions/orders.md,
//! item 19), kept as the payment methods are: added, renamed and removed on one page, by
//! staff who work with baskets.

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::order_cancellations::{CancelReasonChange, CancelReasonId};
use elzevir_app::order_lines::{LineCommand, LineOutput, OrderLines};
use elzevir_web_templates::{Notice, StaffCancelReasons};
use serde::Deserialize;

use crate::baskets::{Opened, open};
use crate::circulation::{ok, refused};
use crate::order_line_pages::{lines_of, send};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PAGE: &str = "/equipe/aquisicao/motivos-de-cancelamento";

/// The page, with the notices of the last change.
async fn page(
    state: &AppState,
    opened: &Opened,
    lines: Arc<dyn OrderLines>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(reasons)) = tokio::task::spawn_blocking(move || lines.cancel_reasons()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffCancelReasons {
        t: &state.inner.i18n,
        csrf: &opened.session.csrf,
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

/// The operator who works with baskets and the lines port; or the answer that ends the
/// request.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Opened, Arc<dyn OrderLines>), Box<Response>> {
    let opened = open(state, headers)?;
    let lines = lines_of(state)?;
    Ok((opened, lines))
}

/// `GET /equipe/aquisicao/motivos-de-cancelamento`.
pub(crate) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers) {
        Ok((opened, lines)) => page(&state, &opened, lines, Vec::new()).await,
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

impl ReasonForm {
    /// The change the form asks for.
    fn change(self) -> CancelReasonChange {
        match (self.id.map(CancelReasonId), self.remove.is_some()) {
            (Some(id), true) => CancelReasonChange::Remove { id },
            (Some(id), false) => CancelReasonChange::Rename {
                id,
                name: self.name,
            },
            (None, _) => CancelReasonChange::Add { name: self.name },
        }
    }
}

/// `POST /equipe/aquisicao/motivos-de-cancelamento`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReasonForm>,
) -> Response {
    let (opened, lines) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = LineCommand::ChangeCancelReason(form.change());
    let t = &state.inner.i18n;
    let notices = match send(&opened, &lines, command).await {
        Ok(Ok(LineOutput::CancelReasonChanged)) => vec![ok(t.get("cancel-reasons-saved"))],
        Ok(Err(refusal)) => vec![refused(t.get(refusal.message_key()))],
        Ok(Ok(_)) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => return *response,
    };
    page(&state, &opened, lines, notices).await
}
