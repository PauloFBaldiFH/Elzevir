// SPDX-License-Identifier: GPL-3.0-or-later
//! What was lent in the service in progress, and undoing a checkout made by mistake
//! (docs/specs/circulation/checkout.md, items 38 to 45; interface §24.2, item 10).
//!
//! The session keeps, beside the service it points at, what each checkout found. Ending
//! the service forgets it, so nothing can be undone after that.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::{CheckedOut, LoanId, PatronLoan};
use elzevir_app::staff::Permission;
use elzevir_app::undo_checkout::{BeforeCheckout, CheckoutUndone, UndoCheckout, UndoRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, LentNowRow, Notice};
use jiff::Zoned;
use serde::Deserialize;

use crate::AppState;
use crate::active_branch::within_reach;
use crate::circulation::{Outcome, answer, due_text, now, offered_reasons, ok, open, refused};
use crate::on_the_spot::PostedException;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie};

/// A checkout of the service in progress, as the session keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LentNow {
    pub(crate) loan: LoanId,
    /// The branch of the desk that lent, where the undo happens too.
    pub(crate) desk: BranchId,
    pub(crate) barcode: String,
    pub(crate) at: Zoned,
    pub(crate) before: BeforeCheckout,
}

impl LentNow {
    pub(crate) fn of((desk, at): (BranchId, Zoned), lent: &CheckedOut) -> Self {
        Self {
            loan: lent.loan,
            desk,
            barcode: lent.barcode.clone(),
            at,
            before: lent.before.clone(),
        }
    }
}

/// Keeps what was `lent` to `patron` with the service in progress, which it starts when the
/// time without activity had ended it on a page still open.
pub(crate) async fn note(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    patron: PatronId,
    lent: impl IntoIterator<Item = LentNow>,
) {
    crate::service::begin(state, session, headers, patron).await;
    if let Some(id) = cookie(headers, SESSION_COOKIE) {
        let sessions = &state.inner.sessions;
        for lent in lent {
            sessions.note_lent(&id, &session.identity, patron, lent);
        }
    }
}

/// What the session keeps of the service of `patron`.
fn kept(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    patron: PatronId,
) -> Vec<LentNow> {
    cookie(headers, SESSION_COOKIE).map_or_else(Vec::new, |id| {
        state.inner.sessions.lent(&id, &session.identity, patron)
    })
}

/// The list "Lent in this service": what the session keeps that is still on loan to the
/// patron, the latest first.
pub(crate) fn rows(
    state: &AppState,
    session: &ActiveSession,
    headers: &HeaderMap,
    (patron, current): (PatronId, &[PatronLoan]),
) -> Vec<LentNowRow> {
    let t = &state.inner.i18n;
    kept(state, session, headers, patron)
        .iter()
        .rev()
        .filter_map(|lent| {
            let loan = current
                .iter()
                .find(|loan| loan.barcode == lent.barcode && loan.issued == lent.at)?;
            Some(LentNowRow {
                title: loan.title.clone(),
                barcode: loan.barcode.clone(),
                due: due_text(t, &loan.due),
                undo: loan.renewals == 0 && !lent.before.settled,
            })
        })
        .collect()
}

/// The posted form: `ask:{barcode}` asks why, `undo:{barcode}` undoes with the reason. It
/// is the record's own form, so the other fields of the desk come too and are not read.
#[derive(Deserialize)]
pub(crate) struct UndoForm {
    csrf: String,
    op: String,
    desk: Option<i64>,
    #[serde(default)]
    exception_reason: String,
    #[serde(default)]
    exception_note: String,
}

/// `POST /equipe/leitores/{id}/desfazer`: asks why a checkout of this service is undone,
/// then undoes it, and shows the record again.
pub(crate) async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<UndoForm>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let (asks, barcode) = match form.op.split_once(':') {
        Some(("ask", barcode)) => (true, barcode),
        Some(("undo", barcode)) => (false, barcode),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let why = PostedException {
        reason: form.exception_reason,
        note: form.exception_note,
        ..PostedException::default()
    };
    let t = &state.inner.i18n;
    let mut outcome = Outcome {
        desk: form.desk.map(BranchId),
        ..Outcome::default()
    };
    let found = kept(&state, &session, &headers, patron)
        .into_iter()
        .find(|lent| lent.barcode == barcode);
    let mut asks_why = asks && found.is_some();
    if let Some(lent) = found.filter(|_| !asks) {
        let permission = Permission::OperateDesk;
        if let Err(refusal) = within_reach(&state, &session, lent.desk, permission).await {
            return refusal;
        }
        let command = CirculationCommand::UndoCheckout(Box::new(UndoCheckout {
            patron,
            desk: lent.desk,
            barcode: lent.barcode,
            loan: lent.loan,
            before: lent.before,
            reason: why.exception(),
            at: now(&state),
        }));
        let (actor, writer) = (session.identity.id, Arc::clone(&loans));
        let done = tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await;
        match done {
            Ok(Ok(CirculationOutput::CheckoutUndone(undone))) => {
                outcome.notices = undone_notices(t, barcode, undone);
            }
            Ok(Ok(_)) => {}
            Ok(Err(CirculationDeskError::Refused(refusal))) => {
                // Without a reason the register accepts, the form stays to choose one.
                asks_why = matches!(
                    refusal,
                    CirculationRefusal::UndoCheckout(UndoRefusal::Reason(_))
                );
                outcome.notices.push(refused(t.get(refusal.message_key())));
            }
            Ok(Err(CirculationDeskError::Busy)) => {
                outcome.notices.push(refused(t.get("circulation-busy")));
            }
            Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
        }
    } else if !asks_why {
        let gone = t.get_with("undo-checkout-error-other-service", "barcode", barcode);
        outcome.notices.push(refused(gone));
    }
    if asks_why {
        barcode.clone_into(&mut outcome.barcode);
        outcome.exception_op = "undo";
        outcome.exception_focus = true;
        outcome.exception = match offered_reasons(&state).await {
            Ok(reasons) => Some(why.why(reasons)),
            Err(response) => return response,
        };
    }
    answer(
        &state,
        &session,
        &headers,
        (patrons, loans),
        patron,
        outcome,
    )
    .await
}

/// What an undo says: the checkout is undone, the patron's hold is back, the Item is again aside
/// for whoever had it before, and the patron's on-site loan goes on.
fn undone_notices(t: &I18n, barcode: &str, undone: CheckoutUndone) -> Vec<Notice> {
    let mut notices = vec![ok(t.get_with("undo-checkout-done", "barcode", barcode))];
    if undone.hold.is_some() {
        notices.push(ok(t.get("undo-checkout-hold-back")));
    }
    if undone.aside_again.is_some() {
        notices.push(ok(t.get("undo-checkout-aside-again")));
    }
    if undone.on_site_again {
        notices.push(ok(t.get("undo-checkout-on-site-again")));
    }
    notices
}
