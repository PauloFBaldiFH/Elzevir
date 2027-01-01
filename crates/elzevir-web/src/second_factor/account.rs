// SPDX-License-Identifier: GPL-3.0-or-later
//! The second factor on the page of a staff account, for whoever keeps the accounts
//! (docs/specs/operations/second-factor.md, items 16 and 18).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::second_factor::{
    Asked, SecondFactorCommand, SecondFactorError, SecondFactorRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_app::staff_profiles::ProfileRefusal;
use elzevir_web_templates::AccountCode;
use serde::Deserialize;

use super::own::{left, since};
use super::{run, standing};
use crate::AppState;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The part of the page of `staff` about it, seen by `session`; `None` when the library asks
/// nobody for one and the account has none.
pub(crate) async fn part_of(
    state: &AppState,
    session: &ActiveSession,
    staff: StaffId,
) -> Option<AccountCode> {
    let standing = standing(state, staff).await.ok()??;
    if standing.asked == Asked::Nothing && standing.on.is_none() {
        return None;
    }
    let t = &state.inner.i18n;
    let now = match (&standing.on, standing.asked) {
        (Some(on), _) => since(t, on.since),
        (None, Asked::Always) => t.get("second-factor-owed"),
        (None, _) => t.get("second-factor-off"),
    };
    Some(AccountCode {
        now,
        left: standing.on.as_ref().map(|on| left(t, on.codes_left)),
        own: session.identity.id == staff,
    })
}

/// The anti-forgery token.
#[derive(Deserialize)]
pub(super) struct Removing {
    csrf: String,
}

/// `POST /equipe/admin/perfis/contas/{id}/codigo`: takes it away from the account, and ends
/// its open sessions.
pub(super) async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<Removing>,
) -> Response {
    let (session, _) = match crate::staff_profiles::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let staff = StaffId(id);
    let removed = run(
        &state,
        session.identity.id,
        SecondFactorCommand::Remove(staff),
    )
    .await;
    match removed {
        // Somebody took it away just before: what was asked for is so.
        Ok(()) | Err(SecondFactorError::Refused(SecondFactorRefusal::NotOn)) => {
            state.inner.sessions.end_accounts(&[staff]);
            let page = format!("/equipe/admin/perfis/contas/{id}?feito=codigo#second-factor");
            Redirect::to(&page).into_response()
        }
        Err(SecondFactorError::Refused(refusal)) => {
            let t = &state.inner.i18n;
            let why = match refusal {
                SecondFactorRefusal::BeyondOwn(missing) => {
                    crate::staff_profiles::refusal_text(t, &ProfileRefusal::BeyondOwn(missing))
                }
                _ => t.get(refusal.message_key()),
            };
            crate::staff_account::refused_change(&state, &session, staff, why).await
        }
        Err(SecondFactorError::Denied) => crate::refusal::lacks(&[Permission::StaffAccounts]),
        Err(SecondFactorError::Unavailable) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
