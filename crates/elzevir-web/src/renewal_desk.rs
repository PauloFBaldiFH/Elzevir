// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal desk: renewal by the Item's barcode alone, the destination of the header's
//! Renewal scope (docs/specs/circulation/renewal.md, items 10 to 14; interface §22 item 2).
//!
//! It sends the patron record's renewal command and words its refusals with the record's
//! lines, so a barcode gets the same answer at both places.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::{LoanDesk, RenewRefusal, RenewRequest};
use elzevir_web_templates::{Notice, StaffRenewal};
use serde::Deserialize;

use crate::after_post::{self, Kept};
use crate::circulation::{due_text, fined, now, ok, open, refused};
use crate::patrons::clock;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff_bar::query_value;
use crate::{AppState, render};

/// The barcode the staff header sends to the desk.
#[derive(Deserialize)]
pub(crate) struct Prefill {
    #[serde(default)]
    codigo: String,
}

/// `GET /equipe/circulacao/renovacao`: the desk, with the header's code filled in.
pub(crate) async fn desk(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(prefill): Query<Prefill>,
) -> Response {
    match open(&state, &headers) {
        Ok((session, _, _)) => {
            let left = after_post::take(&state, &headers, &session, after_post::RENEWAL_DESK);
            let answer = match left {
                Some(Kept::Renewal(answer)) => answer,
                _ => Answer::default(),
            };
            page(&state, &session, answer, prefill.codigo.trim())
        }
        Err(response) => *response,
    }
}

/// One scanned renewal.
#[derive(Deserialize)]
pub(crate) struct RenewalForm {
    csrf: String,
    barcode: String,
}

/// `POST /equipe/circulacao/renovacao`: renews the scanned Item's loan with the record's
/// command and shows the desk again, the field empty, with what happened. No patron data
/// is shown.
pub(crate) async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RenewalForm>,
) -> Response {
    let (session, _, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    renew_code(&state, (&headers, &session), loans, &form.barcode).await
}

/// Renews the loan of the Item with `barcode` and answers with the desk, the field empty,
/// saying what happened: the desk's own form and the header's Renewal scope without
/// scripts (interface §22 item 2) both end here. No patron data is shown.
pub(crate) async fn renew_code(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    loans: Arc<dyn LoanDesk>,
    barcode: &str,
) -> Response {
    let mut answer = match renewed(state, session, loans, barcode).await {
        Ok(answer) => answer,
        Err(response) => return response,
    };
    // Once renewed, the desk itself says it, opened again, so reloading never renews twice
    // (docs/specs/catalog/barcode-scan.md, item 31); a refusal shows the desk at once.
    if !answer.refused() {
        let page_of = (after_post::RENEWAL_DESK, after_post::RENEWAL_DESK);
        let kept = Kept::Renewal(answer);
        answer = match after_post::see_other(state, (headers, session), page_of, kept) {
            Ok(response) => return response,
            Err(Kept::Renewal(back)) => back,
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        };
    }
    page(state, session, answer, "")
}

/// Renews the loan of the Item with `barcode` and says what happened, as the desk shows it
/// and as the header's result strip shows it (interface §22 item 2). No patron data.
pub(crate) async fn renewed(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    barcode: &str,
) -> Result<Answer, Response> {
    let barcode = barcode.trim().to_owned();
    // Where it happened: the session's active branch, as on the record (item 15).
    let desk = crate::active_branch::active(state, session).await;
    // The record's renewal, field for field (item 11): no limit override, no patron. Only a
    // second reading within minutes is told apart (item 13).
    let command = CirculationCommand::Renew(RenewRequest {
        barcode: barcode.clone(),
        override_limit: false,
        exception: None,
        desk,
        at: now(state),
        by_patron: None,
        as_shown: None,
        self_check: false,
        at_desk: true,
        through_api: false,
        chosen_due: None,
    });
    let actor = session.identity.id;
    let done = tokio::task::spawn_blocking(move || loans.circulate(actor, command)).await;
    let t = &state.inner.i18n;
    let answer = match done {
        Ok(Ok(CirculationOutput::Renewed(renewed))) => {
            let mut answer = Answer::line(ok(t.get_texts(
                "renewal-desk-done",
                &[("barcode", &barcode), ("date", &due_text(t, &renewed.due))],
            )));
            let fine = fined(t, (renewed.fine, renewed.fine_owed, renewed.overpaid));
            answer.notices.extend(fine);
            let fee = crate::rental_fee_texts::renewed(t, renewed.rental.total());
            answer.notices.extend(fee);
            answer
        }
        Ok(Ok(_)) => Answer::default(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Renew(
            RenewRefusal::NotOnLoan,
        )))) => Answer {
            notices: vec![refused(t.get_with(
                "renewal-desk-not-on-loan",
                "barcode",
                &barcode,
            ))],
            look_up: Some(format!(
                "/equipe/circulacao/exemplar?codigo={}",
                query_value(&barcode)
            )),
        },
        // Nothing was refused: the reading repeats one that renewed.
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Renew(
            RenewRefusal::MomentsAgo { at, due },
        )))) => Answer::line(ok(t.get_texts(
            "renewal-desk-moments-ago",
            &[
                ("barcode", &barcode),
                ("time", &clock(t, at.time())),
                ("date", &due_text(t, &due)),
            ],
        ))),
        Ok(Err(CirculationDeskError::Refused(refusal))) => {
            let mut notices = vec![refused(t.get_with(
                "renewal-desk-refused",
                "barcode",
                &barcode,
            ))];
            notices.extend(crate::loan_refusals::explained(state, session, &refusal).await);
            Answer::from(notices)
        }
        Ok(Err(CirculationDeskError::Busy)) => Answer::line(refused(t.get("circulation-busy"))),
        Ok(Err(CirculationDeskError::Unavailable(_))) | Err(_) => {
            return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
        }
    };
    Ok(answer)
}

/// What the desk shows under its field.
#[derive(Default)]
pub(crate) struct Answer {
    /// The lines, the first saying whether it renewed.
    pub(crate) notices: Vec<Notice>,
    /// Where to look the Item up, when it was not on loan.
    pub(crate) look_up: Option<String>,
}

impl Answer {
    fn line(notice: Notice) -> Self {
        Self::from(vec![notice])
    }

    /// Whether nothing was renewed: the first line says so.
    fn refused(&self) -> bool {
        self.notices.first().is_some_and(|notice| notice.refused)
    }
}

impl From<Vec<Notice>> for Answer {
    fn from(notices: Vec<Notice>) -> Self {
        Self {
            notices,
            look_up: None,
        }
    }
}

/// The desk; a refusal answers 422, so a script sees it without reading the page.
fn page(state: &AppState, session: &ActiveSession, answer: Answer, barcode: &str) -> Response {
    let refused = answer.refused();
    let mut response = render(&StaffRenewal {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        notices: answer.notices,
        look_up: answer.look_up,
        barcode,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}
