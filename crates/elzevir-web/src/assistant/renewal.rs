// SPDX-License-Identifier: GPL-3.0-or-later
//! The proposal to renew a patron's loans (docs/specs/interface/assistant.md, sections 5.9
//! and 7): its card, and the renewals once the person confirmed it.

use elzevir_app::assistant::{RenewalShown, Shown};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::loans::LoanDesk;
use elzevir_app::staff::StaffId;
use elzevir_web_templates::{AssistantRenewalCard, AssistantRenewalRow};
use jiff::Zoned;

use super::answering::Asker;
use super::proposal::{Outcome, until};
use crate::AppState;
use crate::circulation::{due_text, money, now};
use crate::patron_loans::{Batch, NotRenewed, lines, reasons, renew_all};
use crate::patrons::{full_name, shown as shown_day};
use crate::session::ActiveSession;

/// The renewals a turn prepared, the last one of each patron.
pub(super) fn prepared(shown: &[Shown]) -> Vec<RenewalShown> {
    let mut renewals: Vec<RenewalShown> = Vec::new();
    for one in shown {
        if let Shown::Renewal(renewal) = one {
            renewals.retain(|other| other.patron != renewal.patron);
            renewals.push((**renewal).clone());
        }
    }
    renewals
}

/// The card as it was prepared. What became of it is added each time it is shown.
pub(super) async fn draw(
    state: &AppState,
    session: &ActiveSession,
    shown: &RenewalShown,
) -> AssistantRenewalCard {
    let t = &state.inner.i18n;
    let (mut rows, mut not_renewed) = (Vec::new(), Vec::new());
    for one in &shown.loans {
        match &one.outcome {
            Ok(renewal) => rows.push(AssistantRenewalRow {
                title: one.title.clone(),
                barcode: one.barcode.clone(),
                before: due_text(t, &one.before),
                after: shown_day(t, renewal.after),
                fine: renewal.fine.map(|fine| money(t, fine)),
                still_overdue: renewal.after < shown.read_at.date(),
            }),
            Err(refusal) => not_renewed.push(NotRenewed {
                barcode: one.barcode.clone(),
                title: one.title.clone(),
                refusal: CirculationRefusal::Renew(refusal.clone()),
            }),
        }
    }
    AssistantRenewalCard {
        href: format!("/equipe/leitores/{}", shown.patron.0),
        name: full_name(&shown.surname, shown.first_name.as_deref()),
        cardnumber: shown.cardnumber.clone(),
        rows,
        not_renewed: reasons(state, session, not_renewed).await,
        until: until(t, &shown.read_at),
    }
}

/// How the renewals ended.
enum Ended {
    /// Each loan had its own answer.
    Each(Batch),
    /// The loans are not as they were shown, so none was renewed.
    Changed,
    /// The writer had no room, so none was tried.
    Busy,
}

/// Does what the card shows, and says what came of it.
pub(super) async fn carry_out(state: &AppState, asker: &Asker, shown: RenewalShown) -> Outcome {
    let (loans, at, actor) = (state.loans.clone(), now(state), asker.identity.id);
    let ended = match loans {
        Some(loans) => {
            tokio::task::spawn_blocking(move || renew(&*loans, actor, &shown, &at)).await
        }
        None => Ok(Err(CirculationDeskError::Busy)),
    };
    let none = |key| Outcome::refused(&state.inner.i18n, key);
    match ended {
        Ok(Ok(Ended::Each(batch))) => {
            let session = asker.session_of(asker.identity.clone());
            Outcome {
                notices: lines(state, &session, batch).await,
                undo: None,
            }
        }
        Ok(Ok(Ended::Changed)) => none("assistant-renewal-changed"),
        Ok(Ok(Ended::Busy) | Err(CirculationDeskError::Busy)) => none("assistant-renewal-busy"),
        // It may have failed after some of them.
        Ok(Err(_)) | Err(_) => none("assistant-renewal-unsure"),
    }
}

/// Renews what the card shows, if a second rehearsal still gives the same. Each command
/// also refuses by itself what is not as shown, whatever happens after the rehearsal
/// (docs/specs/circulation/renewal.md, items 24 and 25).
fn renew(
    loans: &dyn LoanDesk,
    actor: StaffId,
    shown: &RenewalShown,
    at: &Zoned,
) -> Result<Ended, CirculationDeskError> {
    let rehearsal = CirculationCommand::RehearseRenewals(shown.rehearsal(at.clone()));
    match loans.circulate(actor, rehearsal) {
        Ok(CirculationOutput::RenewalsRehearsed(again)) if again == shown.loans => {}
        Ok(_) | Err(CirculationDeskError::Refused(_)) => return Ok(Ended::Changed),
        Err(CirculationDeskError::Busy) => return Ok(Ended::Busy),
        Err(error) => return Err(error),
    }
    let requests = shown.loans.iter().filter_map(|one| {
        let request = one.renewal(shown.desk, at)?;
        Some((one.title.clone(), request))
    });
    renew_all(loans, actor, requests.collect()).map(Ended::Each)
}
