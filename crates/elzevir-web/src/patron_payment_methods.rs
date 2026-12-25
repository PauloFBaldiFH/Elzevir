// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the methods the library receives payments in
//! (docs/specs/circulation/account.md, item 50).

use std::sync::Arc;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_payment_methods::{PaymentMethodChange, PaymentMethodId};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{Notice, PaymentMethodRow, StaffPatronPaymentMethods};
use serde::Deserialize;

use crate::circulation::{ok, open_for};
use crate::patron_account::circulate;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Whether the account keeps the register (docs/specs/operations/staff-profiles.md,
/// item 41).
pub(crate) fn keeps_methods(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some()
        && state.loans.is_some()
        && session.identity.can(Permission::MoneyPolicy)
}

/// The page, with the notices of the last change.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    notices: Vec<Notice>,
) -> Response {
    let Ok(Ok(methods)) = tokio::task::spawn_blocking(move || loans.payment_methods()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let refusal = notices.iter().any(|notice| notice.refused);
    let mut response = render(&StaffPatronPaymentMethods {
        t,
        csrf: &session.csrf,
        notices,
        total: t.get_numbers(
            "patron-methods-total",
            &[("count", u64::try_from(methods.len()).unwrap_or(u64::MAX))],
        ),
        methods: methods
            .into_iter()
            .map(|method| PaymentMethodRow {
                id: method.id.0,
                name: method.name,
                is_cash: method.is_cash,
            })
            .collect(),
        cash: state.modules.cash().is_some(),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/circulacao/formas-de-pagamento`.
pub(crate) async fn methods(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open_for(&state, &headers, Permission::MoneyPolicy) {
        Ok((session, _, loans)) => page(&state, &session, loans, Vec::new()).await,
        Err(response) => *response,
    }
}

/// A method added, renamed, removed, or marked as cash.
#[derive(Deserialize)]
pub(crate) struct MethodForm {
    csrf: String,
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    remove: Option<String>,
    /// `yes` or `no`: whether the method is cash.
    #[serde(default)]
    cash: Option<String>,
}

/// `POST /equipe/circulacao/formas-de-pagamento`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<MethodForm>,
) -> Response {
    let (session, _, loans) = match open_for(&state, &headers, Permission::MoneyPolicy) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let is_cash = match form.cash.as_deref() {
        None => None,
        Some("yes") => Some(true),
        Some("no") => Some(false),
        Some(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let change = match (form.id.map(PaymentMethodId), form.remove.is_some()) {
        (Some(id), false) if let Some(is_cash) = is_cash => {
            PaymentMethodChange::SetCash { id, is_cash }
        }
        (Some(id), true) => PaymentMethodChange::Remove { id },
        (Some(id), false) => PaymentMethodChange::Rename {
            id,
            name: form.name,
        },
        (None, false) => PaymentMethodChange::Add { name: form.name },
        (None, true) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let t = &state.inner.i18n;
    let command = CirculationCommand::ChangePaymentMethod(change);
    let notices = match circulate(&loans, session.identity.id, command, t).await {
        Ok(Ok(_)) => vec![ok(t.get("patron-methods-saved"))],
        Ok(Err(not_done)) => not_done.notices,
        Err(response) => return response,
    };
    page(&state, &session, loans, notices).await
}
