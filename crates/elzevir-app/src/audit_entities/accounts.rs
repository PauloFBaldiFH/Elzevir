// SPDX-License-Identifier: GPL-3.0-or-later
//! What each command on a patron's account touches (docs/specs/circulation/account.md).

use elzevir_domain::catalog::ItemId;

use super::{AuditEntity as E, Touched, Touches, Untouched};
use crate::accounts::{
    ManualEntry, PaidRenewal, PaymentRequest, ReduceCharge, UseCredits, VoidRequest,
};
use crate::circulation_rules::CirculationOutput;
use crate::interlibrary::requests::RequestId;

/// The Items whose loss was settled, which may have changed with it.
fn settled(items: Option<&Vec<ItemId>>) -> impl Iterator<Item = i64> + '_ {
    items.into_iter().flatten().map(|item| item.0)
}

/// The Items whose loan was renewed because the fine was paid.
fn renewed(renewals: Option<&Vec<PaidRenewal>>) -> impl Iterator<Item = i64> + '_ {
    renewals
        .into_iter()
        .flatten()
        .filter(|renewal| renewal.outcome.is_ok())
        .map(|renewal| renewal.item.0)
}

pub(super) fn paid(payment: &PaymentRequest, output: &CirculationOutput) -> Touched {
    let paid = as_variant!(output, CirculationOutput::Paid);
    Touches::default()
        .id(E::Patron, payment.patron.0)
        .ids(E::AccountLine, payment.lines.iter().map(|line| line.0))
        .maybe(E::AccountLine, paid.map(|paid| paid.credit.0))
        .ids(E::Item, settled(paid.map(|paid| &paid.items)))
        .ids(E::Item, renewed(paid.map(|paid| &paid.renewals)))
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

/// The account, and the request to another library a charge is about.
pub(super) fn posted(
    (entry, request): (&ManualEntry, Option<RequestId>),
    output: &CirculationOutput,
) -> Touched {
    let posted = as_variant!(output, CirculationOutput::ManualPosted);
    // The credits the library used by itself touch the lines they paid and paid with.
    let used = posted.and_then(|posted| posted.credits.as_ref());
    let paid = used
        .map(|used| used.lines.iter().map(|line| line.0).collect::<Vec<_>>())
        .unwrap_or_default();
    let touches = Touches::default()
        .id(E::Patron, entry.patron.0)
        .maybe(E::InterlibraryRequest, request.map(|request| request.0))
        .maybe(E::AccountLine, posted.map(|posted| posted.line.0))
        .ids(E::AccountLine, paid)
        .ids(E::Item, settled(used.map(|used| &used.items)))
        .ids(E::Item, renewed(used.map(|used| &used.renewals)));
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
        .ids(E::Item, settled(reduced.map(|done| &done.items)))
        .ids(E::Item, renewed(reduced.map(|done| &done.renewals)))
        .or(Untouched::Run)
}

pub(super) fn credits_used(request: &UseCredits, output: &CirculationOutput) -> Touched {
    let used = as_variant!(output, CirculationOutput::CreditsUsed);
    let lines = used
        .map(|used| used.lines.iter().map(|line| line.0).collect::<Vec<_>>())
        .unwrap_or_default();
    Touches::default()
        .id(E::Patron, request.patron.0)
        .ids(E::AccountLine, lines)
        .ids(E::Item, settled(used.map(|used| &used.items)))
        .ids(E::Item, renewed(used.map(|used| &used.renewals)))
        .or(Untouched::Run)
}
