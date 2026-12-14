// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's list of payment methods (docs/specs/acquisitions/vendors.md, item 18),
//! kept as the suggestion reasons are: added, renamed and removed on one page, with the
//! vendors permission.

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::vendors::{
    PaymentMethodChange, PaymentMethodId, VendorCommand, VendorOutput, Vendors, VendorsError,
};
use elzevir_web_templates::{Notice, StaffPaymentMethods};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::vendors::open;
use crate::{AppState, render};

/// The page's address.
pub(crate) const PAGE: &str = "/equipe/aquisicao/formas-de-pagamento";

/// The page, with the notices of the last change.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    vendors: Arc<dyn Vendors>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(methods)) = tokio::task::spawn_blocking(move || vendors.payment_methods()).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffPaymentMethods {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notices,
        methods: methods
            .into_iter()
            .map(|method| (method.id.0, method.name))
            .collect(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/formas-de-pagamento`.
pub(crate) async fn show(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, vendors)) => page(&state, &session, vendors, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A payment method added, renamed or removed.
#[derive(Deserialize)]
pub(crate) struct MethodForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
}

impl MethodForm {
    /// The change the form asks for.
    fn change(self) -> PaymentMethodChange {
        match (self.id.map(PaymentMethodId), self.remove.is_some()) {
            (Some(id), true) => PaymentMethodChange::Remove { id },
            (Some(id), false) => PaymentMethodChange::Rename {
                id,
                name: self.name,
            },
            (None, _) => PaymentMethodChange::Add { name: self.name },
        }
    }
}

/// `POST /equipe/aquisicao/formas-de-pagamento`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<MethodForm>,
) -> Response {
    let (session, vendors) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = VendorCommand::ChangePaymentMethod(form.change());
    let actor = session.identity.id;
    let writer = Arc::clone(&vendors);
    let done = tokio::task::spawn_blocking(move || writer.change(actor, command)).await;
    let t = &state.inner.i18n;
    let notices = match done {
        Ok(Ok(VendorOutput::PaymentMethodChanged)) => vec![ok(t.get("payment-methods-saved"))],
        Ok(Err(VendorsError::Refused(refusal))) => vec![refused(t.get(refusal.message_key()))],
        Ok(Ok(_) | Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    page(&state, &session, vendors, notices).await
}
