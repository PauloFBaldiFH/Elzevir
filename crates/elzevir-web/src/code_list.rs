// SPDX-License-Identifier: GPL-3.0-or-later
//! Lending a list of codes on the patron record, one line of answer for each
//! (docs/specs/catalog/barcode-scan.md, items 21 to 26).
//!
//! Each code goes through the record's own checkout command, one by one, so it gets the
//! checks, the refusal lines and the audit entry it would get read alone.

use axum::http::HeaderMap;
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationDeskError, CirculationOutput, CirculationRefusal,
};
use elzevir_app::code_list::{self, CodeListRefusal};
use elzevir_app::loans::{CheckedOut, CheckoutRefusal, CheckoutRequest, LoanDesk, PatronLoan};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::checkout::Confirm;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{CodeList, I18n, ListedCode, Notice, ReadingLine};
use jiff::Zoned;
use std::sync::Arc;

use crate::AppState;
use crate::chosen_due::ChosenDue;
use crate::circulation::{Outcome, Pending, checkout_notices, now, ok, pending, refused};
use crate::session::ActiveSession;
use crate::undo_checkout::LentNow;

/// The operation of the button that lends the list.
pub(crate) const LEND: &str = "lend-list";

/// Where and to whom the list is lent.
#[derive(Clone, Copy)]
pub(crate) struct Lending {
    pub(crate) patron: PatronId,
    pub(crate) desk: BranchId,
    pub(crate) on_site: bool,
    /// The date in "Return by another date", which serves the whole list.
    pub(crate) chosen: ChosenDue,
}

/// What happened to one code.
enum Read {
    /// Lent at the given instant.
    Lent(Box<CheckedOut>, Zoned),
    Refused(CirculationRefusal),
    /// The database had stopped answering, so the code was not read.
    Unread,
}

/// Lends each code by its own command. When the database does not answer, what was lent
/// stays lent, so the rest is told apart instead of failing the page.
fn lend_each(
    (state, loans): (&AppState, &dyn LoanDesk),
    actor: StaffId,
    lending: Lending,
    codes: Vec<String>,
) -> Vec<(String, Read)> {
    let mut answers = true;
    // Whether a code of the list was lent (rental-fees.md, item 12).
    let mut later = false;
    codes
        .into_iter()
        .map(|code| {
            if !answers {
                return (code, Read::Unread);
            }
            let at = now(state);
            let command = CirculationCommand::Checkout(CheckoutRequest {
                patron: lending.patron,
                barcode: code.clone(),
                desk: lending.desk,
                on_site: lending.on_site,
                automatic_renewal: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: later,
                chosen_due: lending.chosen.day,
                at: at.clone(),
            });
            let read = match loans.circulate(actor, command) {
                Ok(CirculationOutput::CheckedOut(lent)) => {
                    later = true;
                    Read::Lent(Box::new(lent), at)
                }
                Err(CirculationDeskError::Refused(refusal)) => Read::Refused(refusal),
                Ok(_) | Err(CirculationDeskError::Busy | CirculationDeskError::Unavailable(_)) => {
                    answers = false;
                    Read::Unread
                }
            };
            (code, read)
        })
        .collect()
}

/// Whether the refusal asks to confirm `reason`.
fn asks(refusal: &CirculationRefusal, reason: &Confirm) -> bool {
    matches!(
        refusal,
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(confirms))
            if confirms.contains(reason)
    )
}

/// Whether the code was refused because the patron already has the Item: there is nothing
/// left to lend, so it does not stay in the list.
fn already_theirs(refusal: &CirculationRefusal) -> bool {
    asks(refusal, &Confirm::Renew)
}

/// The button of a refused code's line, for a refusal the staff can go past. An Item on
/// loan is refused even with confirmation (docs/specs/circulation/checkout.md, item 15).
fn action(session: &ActiveSession, refusal: &CirculationRefusal) -> Option<&'static str> {
    let away = [Confirm::IssuedToAnother, Confirm::WithPartner];
    if already_theirs(refusal) || away.iter().any(|one| asks(refusal, one)) {
        return None;
    }
    match pending(refusal)? {
        Pending::Confirm => Some("checkout-confirm"),
        // Confirming a code that needs an exception answers with its form.
        Pending::Exception(_) if session.identity.can(Permission::DeskException) => {
            Some("code-list-exception")
        }
        Pending::Exception(_) => None,
    }
}

/// What a list that was not read says.
fn not_read(t: &I18n, refusal: CodeListRefusal) -> Notice {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    refused(match refusal {
        CodeListRefusal::Empty => t.get("code-list-empty"),
        CodeListRefusal::TooMany { count } => t.get_numbers(
            "code-list-too-many",
            &[
                ("count", number(count)),
                ("limit", number(code_list::LIMIT)),
            ],
        ),
    })
}

/// Lends the codes of `text` in order and answers what the record shows: how many were
/// lent, a line for each code, and the list with what was not lent.
pub(crate) async fn lend(
    (state, session, headers): (&AppState, &ActiveSession, &HeaderMap),
    loans: &Arc<dyn LoanDesk>,
    lending: Lending,
    text: String,
) -> Outcome {
    let t = &state.inner.i18n;
    let mut outcome = Outcome {
        desk: Some(lending.desk),
        on_site: lending.on_site,
        chosen_due: Some(lending.chosen),
        ..Outcome::default()
    };
    let codes = match code_list::read(&text) {
        Ok(codes) => codes,
        Err(refusal) => {
            outcome.notices.push(not_read(t, refusal));
            outcome.codes.text = text;
            return outcome;
        }
    };
    let (writer, own, actor) = (Arc::clone(loans), state.clone(), session.identity.id);
    let sent = codes.clone();
    let read =
        tokio::task::spawn_blocking(move || lend_each((&own, &*writer), actor, lending, sent))
            .await
            .unwrap_or_else(|_| codes.into_iter().map(|code| (code, Read::Unread)).collect());
    let total = read.len();
    let (mut lent, mut kept, mut noted) = (0_usize, Vec::new(), Vec::new());
    for (code, read) in read {
        let (notices, action) = match read {
            Read::Lent(done, at) => {
                noted.push(LentNow::of(&code, (lending.desk, at), &done));
                lent += 1;
                (checkout_notices(t, &code, &done), None)
            }
            Read::Refused(refusal) => {
                if !already_theirs(&refusal) {
                    kept.push(code.clone());
                }
                (
                    crate::loan_refusals::explained(state, session, &refusal).await,
                    action(session, &refusal),
                )
            }
            Read::Unread => {
                kept.push(code.clone());
                (vec![refused(t.get("code-list-unread"))], None)
            }
        };
        outcome.codes.listed.push(ListedCode {
            line: ReadingLine::of(&code, notices),
            action,
        });
    }
    crate::undo_checkout::note(state, session, headers, lending.patron, noted).await;
    let count = t.get_texts(
        "code-list-done",
        &[("lent", &lent.to_string()), ("total", &total.to_string())],
    );
    outcome
        .notices
        .push(if lent == 0 { refused(count) } else { ok(count) });
    outcome.codes.text = kept.join("\n");
    outcome.chosen_due = Some(lending.chosen.after_checkout(&outcome.codes.text));
    // The box goes with the codes still to lend, as the chosen date does.
    if outcome.codes.text.is_empty() {
        outcome.on_site = crate::circulation::keeps_on_site(state, lending.on_site).await;
    }
    outcome
}

/// The list as the record shows it: its lines with the titles of the Items the patron now
/// has, and the limit.
pub(crate) fn shown(mut codes: CodeList, loans: &[PatronLoan]) -> CodeList {
    codes.limit = code_list::LIMIT;
    for code in &mut codes.listed {
        code.line.title = loans
            .iter()
            .find(|loan| loan.barcode == code.line.code)
            .map(|loan| loan.title.clone());
    }
    codes
}
