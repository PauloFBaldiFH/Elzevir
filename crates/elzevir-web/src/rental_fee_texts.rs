// SPDX-License-Identifier: GPL-3.0-or-later
//! What the screens say of the fees of loans and renewals
//! (docs/specs/circulation/rental-fees.md, items 9 to 11).

use elzevir_domain::catalog::Money;
use elzevir_domain::rental_fee::RentalFees;
use elzevir_web_templates::{I18n, Notice};

use crate::circulation::{money, ok};

/// The fee a loan was just charged, with where the amount comes from.
pub(crate) fn lent(t: &I18n, fees: RentalFees) -> Option<Notice> {
    fees.total()
        .map(|fee| ok(t.get_with("checkout-rental-fee", "amount", &money(t, fee))))
}

/// The fee a renewal was just charged, with where the amount comes from.
pub(crate) fn renewed(t: &I18n, fees: Option<Money>) -> Option<Notice> {
    fees.map(|fee| ok(t.get_with("renewal-rental-fee", "amount", &money(t, fee))))
}

/// `text`, about a loan not made yet, with what it would cost.
pub(crate) fn with_fee(t: &I18n, text: String, fees: RentalFees) -> String {
    match fees.total() {
        Some(fee) => format!(
            "{text} · {}",
            t.get_with("rental-fee-of-loan", "amount", &money(t, fee))
        ),
        None => text,
    }
}
