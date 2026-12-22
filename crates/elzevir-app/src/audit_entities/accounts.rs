// SPDX-License-Identifier: GPL-3.0-or-later
//! What each command on a patron's account touches (docs/specs/circulation/account.md).

use super::{AuditEntity as E, Touched, Touches, Untouched};
use crate::accounts::{ManualEntry, PaymentRequest, ReduceCharge, UseCredits, VoidRequest};
use crate::circulation_rules::CirculationOutput;

pub(super) fn paid(payment: &PaymentRequest, output: &CirculationOutput) -> Touched {
    let credit = as_variant!(output, CirculationOutput::Paid).map(|paid| paid.credit.0);
    Touches::default()
        .id(E::Patron, payment.patron.0)
        .ids(E::AccountLine, payment.lines.iter().map(|line| line.0))
        .maybe(E::AccountLine, credit)
        .or(Untouched::Run)
}

pub(super) fn voided(void: &VoidRequest, output: &CirculationOutput) -> Touched {
    let line = as_variant!(output, CirculationOutput::Voided).map(|voided| voided.void.0);
    Touches::default()
        .id(E::Patron, void.patron.0)
        .id(E::AccountLine, void.line.0)
        .maybe(E::AccountLine, line)
        .or(Untouched::Run)
}

pub(super) fn posted(entry: &ManualEntry, output: &CirculationOutput) -> Touched {
    let posted = as_variant!(output, CirculationOutput::ManualPosted);
    // The credits the library used by itself touch the lines they paid and paid with.
    let paid = posted
        .and_then(|posted| posted.credits.as_ref())
        .map(|used| used.lines.iter().map(|line| line.0).collect::<Vec<_>>())
        .unwrap_or_default();
    let touches = Touches::default()
        .id(E::Patron, entry.patron.0)
        .maybe(E::AccountLine, posted.map(|posted| posted.line.0))
        .ids(E::AccountLine, paid);
    match &entry.barcode {
        Some(barcode) => touches.barcode(barcode.trim()),
        None => touches,
    }
    .or(Untouched::Run)
}

pub(super) fn reduced(request: &ReduceCharge, output: &CirculationOutput) -> Touched {
    let reduced = as_variant!(output, CirculationOutput::Reduced);
    let payout = reduced.and_then(|done| done.payout);
    Touches::default()
        .id(E::Patron, request.patron.0)
        .id(E::AccountLine, request.line.0)
        .maybe(E::AccountLine, reduced.map(|done| done.credit.0))
        .maybe(E::AccountLine, payout.map(|line| line.0))
        .or(Untouched::Run)
}

pub(super) fn credits_used(request: &UseCredits, output: &CirculationOutput) -> Touched {
    let lines = as_variant!(output, CirculationOutput::CreditsUsed)
        .map(|used| used.lines.iter().map(|line| line.0).collect::<Vec<_>>())
        .unwrap_or_default();
    Touches::default()
        .id(E::Patron, request.patron.0)
        .ids(E::AccountLine, lines)
        .or(Untouched::Run)
}
