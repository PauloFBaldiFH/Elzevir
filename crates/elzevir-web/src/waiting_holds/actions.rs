// SPDX-License-Identifier: GPL-3.0-or-later
//! `POST /equipe/circulacao/aguardando`: notifies again, moves the last day of, or cancels
//! the holds ticked on the list, and shows the list again under one line per outcome
//! (docs/specs/circulation/holds.md, items 32 to 40).

use std::sync::Arc;

use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::hold_reasons::CancellationReasonId;
use elzevir_app::holds::HoldRefused;
use elzevir_app::waiting_holds::{
    MOST_HOLDS_AT_ONCE, WaitingAction, WaitingHoldsActed, WaitingHoldsChange, WaitingRefusal,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::hold::HoldId;
use jiff::civil::Date;

use elzevir_web_templates::{I18n, Notice};

use super::{Answer, collect, number, sees_waiting_holds, show};
use crate::AppState;
use crate::circulation::{now, ok};
use crate::security::tokens_match;

/// The posted form, field by field.
#[derive(Default)]
pub(super) struct Posted {
    csrf: String,
    action: String,
    holds: Vec<HoldId>,
    last_day: String,
    reason: String,
    branch: Option<BranchId>,
    page: usize,
    /// The barcode read, for `recolher`.
    pub(super) barcode: String,
    /// The barcode collected just before.
    pub(super) collected: String,
}

/// Reads the form; `None` for a field the page never sends or a value it never writes.
fn read(fields: Vec<(String, String)>) -> Option<Posted> {
    let mut posted = Posted {
        page: 1,
        ..Posted::default()
    };
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => posted.csrf = value,
            "acao" => posted.action = value,
            "reserva" => posted.holds.push(HoldId(value.trim().parse().ok()?)),
            "ultimo_dia" => posted.last_day = value,
            "motivo" => posted.reason = value,
            "codigo" => posted.barcode = value,
            "recolhido" => posted.collected = value,
            "biblioteca" if value.trim().is_empty() => {}
            "biblioteca" => posted.branch = Some(BranchId(value.trim().parse().ok()?)),
            "pagina" => posted.page = value.trim().parse().ok()?,
            _ => return None,
        }
    }
    // A page that posts more than the most one action takes was not written by the list;
    // the writer refuses it too.
    (posted.holds.len() <= MOST_HOLDS_AT_ONCE * 2).then_some(posted)
}

/// The action asked for, or the line that says what is missing.
fn action(t: &I18n, posted: &Posted) -> Result<WaitingAction, Notice> {
    match posted.action.as_str() {
        "avisar" => Ok(WaitingAction::NotifyAgain),
        "ultimo-dia" => posted
            .last_day
            .trim()
            .parse::<Date>()
            .map(WaitingAction::ChangeLastDay)
            .map_err(|_| refused(t.get("waiting-error-no-day"))),
        "cancelar" => match posted.reason.trim() {
            "" => Ok(WaitingAction::Cancel(None)),
            id => id
                .parse()
                .map(|id| WaitingAction::Cancel(Some(CancellationReasonId(id))))
                .map_err(|_| refused(t.get("hold-reason-error-unknown"))),
        },
        _ => Err(refused(t.get("waiting-error-no-action"))),
    }
}

pub(super) fn refused(text: String) -> Notice {
    Notice {
        refused: true,
        text,
    }
}

/// `POST /equipe/circulacao/aguardando`.
pub(crate) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, patrons) = match crate::patrons::open(&state, &headers, sees_waiting_holds) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(loans) = state.loans.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(posted) = read(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let place = (posted.branch, posted.page.clamp(1, super::MAX_PAGE));
    if posted.action == "recolher" {
        return match collect::collect(&state, &session, loans, posted).await {
            Ok(answer) => show(&state, &session, patrons, place, answer).await,
            Err(status) => status.into_response(),
        };
    }
    let t = &state.inner.i18n;
    let notices = match (action(t, &posted), posted.holds.is_empty()) {
        (Err(notice), _) => vec![notice],
        (Ok(_), true) => vec![refused(t.get("waiting-error-none-ticked"))],
        (Ok(action), false) => {
            let command = CirculationCommand::ActOnWaitingHolds(WaitingHoldsChange {
                holds: posted.holds.clone(),
                action,
                at: now(&state),
            });
            let actor = session.identity.id;
            let writer = Arc::clone(&loans);
            match tokio::task::spawn_blocking(move || writer.circulate(actor, command)).await {
                Ok(Ok(CirculationOutput::WaitingHoldsActed(acted))) => {
                    outcome_lines(t, action, &acted)
                }
                Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal)))) => {
                    vec![refused(hold_refusal(t, &refusal))]
                }
                Ok(Ok(_) | Err(_)) | Err(_) => {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
    };
    let answer = Answer {
        notices,
        ..Answer::default()
    };
    show(&state, &session, patrons, place, answer).await
}

fn hold_refusal(t: &I18n, refusal: &HoldRefused) -> String {
    match refusal {
        HoldRefused::TooManyAtOnce { most } => {
            t.get_numbers("waiting-error-too-many", &[("most", number(*most))])
        }
        other => t.get(other.message_key()),
    }
}

/// One line for what was done, then one per kind of hold left as it was, each with its
/// count, what it means and the next step (holds.md, item 32).
fn outcome_lines(t: &I18n, action: WaitingAction, acted: &WaitingHoldsActed) -> Vec<Notice> {
    let mut lines = Vec::new();
    let done = number(acted.done.len());
    if done > 0 {
        lines.push(ok(match action {
            WaitingAction::NotifyAgain => t.get_numbers("waiting-notified", &[("count", done)]),
            WaitingAction::ChangeLastDay(day) => t.get_count_and_texts(
                "waiting-last-day-changed",
                ("count", done),
                &[("date", &crate::patrons::shown(t, day))],
            ),
            WaitingAction::Cancel(_) => t.get_numbers("waiting-cancelled", &[("count", done)]),
        }));
    }
    let sent = number(acted.sent.len());
    if sent > 0 {
        lines.push(ok(t.get_numbers("waiting-sent", &[("count", sent)])));
    }
    let count = |wanted: fn(&WaitingRefusal) -> bool| {
        number(
            acted
                .refused
                .iter()
                .filter(|(_, refusal)| wanted(refusal))
                .count(),
        )
    };
    let gone = count(|refusal| matches!(refusal, WaitingRefusal::NotWaiting));
    if gone > 0 {
        lines.push(refused(
            t.get_numbers("waiting-refused-not-waiting", &[("count", gone)]),
        ));
    }
    let silent = count(|refusal| matches!(refusal, WaitingRefusal::NoNotice));
    if silent > 0 {
        lines.push(refused(
            t.get_numbers("waiting-refused-no-notice", &[("count", silent)]),
        ));
    }
    if let Some(day) = acted.refused.iter().find_map(|(_, refusal)| match refusal {
        WaitingRefusal::DayPassed(day) => Some(*day),
        _ => None,
    }) {
        lines.push(refused(t.get_with(
            "waiting-refused-day-passed",
            "date",
            &crate::patrons::shown(t, day),
        )));
    }
    lines
}
