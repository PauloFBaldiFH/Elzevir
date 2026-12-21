// SPDX-License-Identifier: GPL-3.0-or-later
//! Collecting by barcode: the Item read leaves the hold shelf, its hold past the last day
//! is cancelled, and the line says where the Item goes
//! (docs/specs/circulation/holds.md, items 37 to 40).

use std::sync::Arc;

use axum::http::StatusCode;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::holds::HoldRefused;
use elzevir_app::loans::LoanDesk;
use elzevir_app::waiting_holds::{CollectWaitingHold, CollectedDestination};
use elzevir_domain::catalog::BranchId;
use elzevir_web_templates::I18n;

use super::Answer;
use super::actions::{Posted, refused};
use crate::AppState;
use crate::circulation::{now, ok};
use crate::session::ActiveSession;

/// Collects the Item read. `Err` is an answer without a page.
pub(super) async fn collect(
    state: &AppState,
    session: &ActiveSession,
    loans: Arc<dyn LoanDesk>,
    posted: Posted,
) -> Result<Answer, StatusCode> {
    let t = &state.inner.i18n;
    let barcode = posted.barcode.trim().to_owned();
    let last = posted.collected;
    if barcode.is_empty() {
        return Ok(Answer {
            notices: vec![refused(t.get("waiting-collect-error-empty"))],
            collected: last,
        });
    }
    let command = CirculationCommand::CollectWaitingHold(CollectWaitingHold {
        barcode: barcode.clone(),
        at: now(state),
    });
    let actor = session.identity.id;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let done = tokio::task::spawn_blocking(move || {
        let branches = catalog.codes().map(|codes| codes.branches);
        (loans.circulate(actor, command), branches)
    })
    .await
    .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    match done {
        (Ok(CirculationOutput::WaitingHoldCollected(done)), branches) => {
            // The hold is already cancelled: without the names the line still says what to do.
            let branches = branches.unwrap_or_default();
            let name = |id: BranchId| {
                branches
                    .iter()
                    .find(|branch| branch.id == id)
                    .map_or_else(|| id.0.to_string(), |branch| branch.name.clone())
            };
            Ok(Answer {
                notices: vec![ok(destination_line(t, &barcode, done.destination, name))],
                collected: barcode,
            })
        }
        (
            Err(CirculationDeskError::Refused(CirculationRefusal::Hold(
                HoldRefused::NoWaitingHold,
            ))),
            _,
        ) if barcode == last => Ok(Answer {
            notices: vec![ok(t.get_with("waiting-collect-again", "barcode", &barcode))],
            collected: last,
        }),
        (Err(CirculationDeskError::Refused(CirculationRefusal::Hold(refusal))), _) => Ok(Answer {
            notices: vec![refused(refusal_line(t, &barcode, &refusal))],
            collected: last,
        }),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn destination_line(
    t: &I18n,
    barcode: &str,
    destination: CollectedDestination,
    name: impl Fn(BranchId) -> String,
) -> String {
    let (key, branch) = match destination {
        CollectedDestination::NextHold { pickup, here: true } => {
            ("waiting-collect-next-here", name(pickup))
        }
        CollectedDestination::NextHold {
            pickup,
            here: false,
        } => ("waiting-collect-next-away", name(pickup)),
        CollectedDestination::Transfer { to } => ("waiting-collect-transfer", name(to)),
        CollectedDestination::Lost => ("waiting-collect-lost", String::new()),
        CollectedDestination::Shelf => ("waiting-collect-shelf", String::new()),
    };
    t.get_texts(key, &[("barcode", barcode), ("branch", &branch)])
}

fn refusal_line(t: &I18n, barcode: &str, refusal: &HoldRefused) -> String {
    let key = match refusal {
        HoldRefused::UnknownBarcode => "waiting-collect-error-unknown",
        other => other.message_key(),
    };
    let date = match refusal {
        HoldRefused::NotPastLastDay(Some(day)) => crate::patrons::shown(t, *day),
        _ => String::new(),
    };
    t.get_texts(key, &[("barcode", barcode), ("date", &date)])
}
