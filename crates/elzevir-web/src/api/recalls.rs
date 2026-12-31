// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron asks, through the API, for the book of their own hold to be returned sooner
//! (docs/specs/opac/api.md, item 16d; docs/specs/circulation/recall.md, items 32 to 35).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::recalls::{AskRecall, RecallCommand, RecallOfHold, RecallRefused, RowRecall};
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::PatronId;
use elzevir_domain::recall::RecallRefusal;
use serde::Serialize;

use super::patron::{bearer, no_content, not_found, refused, unauthorized, unavailable};
use crate::AppState;
use crate::circulation::now;

/// What the list of the holds says of asking for the book back.
#[derive(Serialize)]
pub(super) struct RecallJson {
    /// `possible` or `asked`.
    state: &'static str,
    /// When the loan asked back is due.
    due: Option<String>,
}

impl From<RowRecall> for RecallJson {
    fn from(recall: RowRecall) -> Self {
        match recall {
            RowRecall::Offered => Self {
                state: "possible",
                due: None,
            },
            RowRecall::Asked(due) => Self {
                state: "asked",
                due: Some(due.date().to_string()),
            },
        }
    }
}

const fn reason(refusal: &RecallRefused) -> &'static str {
    match refusal {
        RecallRefused::Changed => "loan_changed",
        RecallRefused::NoRecall => "not_asked",
        RecallRefused::Rules(refusal) => match refusal {
            RecallRefusal::NotInQueue => "set_aside",
            RecallRefusal::NotNow => "not_now",
            RecallRefusal::NotAllowed { .. } => "not_allowed",
            RecallRefusal::TooMany { .. } | RecallRefusal::TooManyOnRecord { .. } => "too_many",
            RecallRefusal::OnShelf { .. } => "on_shelf",
            RecallRefusal::NothingOnLoan => "no_loan",
            RecallRefusal::AlreadyRecalled => "already_asked",
            RecallRefusal::NotFirst { .. } => "not_first",
        },
    }
}

/// The desk, the patron and the hold, while the module is on; otherwise the answer.
fn target(
    state: &AppState,
    headers: &HeaderMap,
    hold: &str,
) -> Result<(Arc<dyn LoanDesk>, PatronId, HoldId), Box<Response>> {
    let Some(desk) = state.loans.clone().filter(|_| state.modules.has_recalls()) else {
        return Err(Box::new(not_found()));
    };
    let Some((_, patron)) = bearer(state, headers) else {
        return Err(Box::new(unauthorized()));
    };
    match hold.parse() {
        Ok(hold) => Ok((desk, patron.id, HoldId(hold))),
        Err(_) => Err(Box::new(not_found())),
    }
}

async fn send(desk: Arc<dyn LoanDesk>, command: RecallCommand) -> Response {
    let command = CirculationCommand::Recall(command);
    match tokio::task::spawn_blocking(move || desk.patron_hold(command)).await {
        Ok(Ok(_)) => no_content(),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::Recall(refusal)))) => {
            refused(reason(&refusal))
        }
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}

/// `PUT /api/v1/patron/holds/{id}/recall`: asks for the book.
pub(crate) async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
) -> Response {
    let (desk, patron, hold) = match target(&state, &headers, &hold) {
        Ok(target) => target,
        Err(response) => return *response,
    };
    let at = now(&state);
    let (reader, moment) = (Arc::clone(&desk), at.clone());
    let read =
        tokio::task::spawn_blocking(move || reader.patron_recall(patron, hold, &moment)).await;
    let may = match read {
        Ok(Ok(Some(RecallOfHold::Possible(may)))) => may,
        Ok(Ok(Some(RecallOfHold::Open(_)))) => {
            return refused(reason(&RecallRefusal::AlreadyRecalled.into()));
        }
        Ok(Ok(Some(RecallOfHold::Refused { refusal, .. }))) => {
            return refused(reason(&refusal.into()));
        }
        // Someone else's hold, or one already gone.
        Ok(Ok(None)) => return not_found(),
        Ok(Err(_)) | Err(_) => return unavailable(),
    };
    let asked = AskRecall {
        hold,
        loan: may.loan,
        due: may.due,
        at,
        patron: Some(patron),
    };
    send(desk, RecallCommand::Ask(asked)).await
}

/// `DELETE /api/v1/patron/holds/{id}/recall`: withdraws the request.
pub(crate) async fn withdraw(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(hold): Path<String>,
) -> Response {
    let (desk, patron, hold) = match target(&state, &headers, &hold) {
        Ok(target) => target,
        Err(response) => return *response,
    };
    let (reader, at) = (Arc::clone(&desk), now(&state));
    match tokio::task::spawn_blocking(move || reader.patron_recall(patron, hold, &at)).await {
        Ok(Ok(Some(_))) => {
            let patron = Some(patron);
            send(desk, RecallCommand::OwnWithdraw { hold, patron }).await
        }
        Ok(Ok(None)) => not_found(),
        Ok(Err(_)) | Err(_) => unavailable(),
    }
}
