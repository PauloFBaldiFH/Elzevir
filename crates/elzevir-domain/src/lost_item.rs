// SPDX-License-Identifier: GPL-3.0-or-later
//! What finding a lost Item does to the charges of its loss
//! (docs/specs/circulation/lost-items.md, items 10 to 14).

use serde::{Deserialize, Serialize};

use crate::catalog::Money;

/// The rule `lostreturn` or `processingreturn` of the branch that finds the Item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LostReturn {
    /// "0": nothing is given back.
    NoRefund,
    /// `refund`, Koha's default: what is owed and what was paid.
    Refund,
    /// `refund_unpaid`: only what is still owed.
    RefundUnpaid,
    /// `restore`: as `refund`, and the fine stopped by the loss counts again.
    Restore,
    /// `charge`: as `refund`, and the fine of the last loan is charged up to the return.
    Charge,
}

impl LostReturn {
    /// The policy a stored rule value names; no rule means `refund`.
    ///
    /// Koha: `Koha::CirculationRules::get_lostreturn_policy` defaults to `refund`, and
    /// `Koha::Item::_set_found_trigger` gives back nothing for a false value ("0" or
    /// empty) and treats any other value it does not name like `refund`.
    #[must_use]
    pub fn from_rule(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some("" | "0") => Self::NoRefund,
            Some("refund_unpaid") => Self::RefundUnpaid,
            Some("restore") => Self::Restore,
            Some("charge") => Self::Charge,
            None | Some(_) => Self::Refund,
        }
    }

    /// Whether the charge is given back at all.
    #[must_use]
    pub const fn refunds(self) -> bool {
        !matches!(self, Self::NoRefund)
    }
}

/// What the library chose about the money of a lost Item
/// (docs/specs/circulation/lost-items.md, items 4 and 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LostSettings {
    /// The patron is charged the replacement price and the processing fee (Koha:
    /// `WhenLostChargeReplacementFee`).
    pub charges: bool,
    /// The overdue fine still owed is forgiven when the Item is lost (Koha:
    /// `WhenLostForgiveFine`).
    pub forgives_fine: bool,
    /// An Item back after this many days gives nothing back; zero is no term (Koha:
    /// `NoRefundOnLostReturnedItemsAge`).
    pub refund_days: u32,
    /// A replacement charge paid more than this many days ago is not given back; zero is
    /// no term (Koha: `NoRefundOnLostFinesPaidAge`).
    pub paid_refund_days: u32,
}

impl LostSettings {
    /// Whether an Item lost `days` ago comes back too late. The day the term is reached is
    /// already late.
    ///
    /// Koha: `Koha::Item::_set_found_trigger`, which refunds while
    /// `$lost_age_in_days < $no_refund_after_days`.
    #[must_use]
    pub const fn came_back_late(self, days: u32) -> bool {
        self.refund_days > 0 && days >= self.refund_days
    }

    /// Whether a charge paid `days` ago was paid too long ago. The day the term is reached
    /// still counts, unlike [`Self::came_back_late`].
    ///
    /// Koha: `Koha::Item::_set_found_trigger`, which refuses when
    /// `$payment_age_in_days > $no_refund_if_lost_fee_paid_age`.
    #[must_use]
    pub const fn paid_long_ago(self, days: u32) -> bool {
        self.paid_refund_days > 0 && days > self.paid_refund_days
    }
}

/// How much a found Item gives back of one charge: what is still owed and, unless the
/// policy is `refund_unpaid`, what was paid on it (written off amounts are not paid).
///
/// Koha: `Koha::Item::_set_found_trigger` (`$credit_total`).
#[must_use]
pub fn refund(policy: LostReturn, amount: Money, outstanding: Money, paid: Money) -> Money {
    if !policy.refunds() {
        return Money(0);
    }
    if amount.0 > outstanding.0 && policy != LostReturn::RefundUnpaid {
        Money(outstanding.0 + paid.0)
    } else {
        outstanding
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rule_values_name_the_policy() {
        assert_eq!(LostReturn::from_rule(None), LostReturn::Refund);
        assert_eq!(LostReturn::from_rule(Some("0")), LostReturn::NoRefund);
        assert_eq!(LostReturn::from_rule(Some("")), LostReturn::NoRefund);
        assert_eq!(
            LostReturn::from_rule(Some("refund_unpaid")),
            LostReturn::RefundUnpaid
        );
        assert_eq!(LostReturn::from_rule(Some("restore")), LostReturn::Restore);
        assert_eq!(LostReturn::from_rule(Some("charge")), LostReturn::Charge);
        assert_eq!(LostReturn::from_rule(Some("refund")), LostReturn::Refund);
        assert_eq!(LostReturn::from_rule(Some("other")), LostReturn::Refund);
    }

    #[test]
    fn the_two_terms_end_on_different_days() {
        let terms = LostSettings {
            charges: true,
            forgives_fine: false,
            refund_days: 30,
            paid_refund_days: 30,
        };
        assert_eq!(
            [29, 30, 31].map(|days| (terms.came_back_late(days), terms.paid_long_ago(days))),
            [(false, false), (true, false), (true, true)]
        );
        let none = LostSettings {
            refund_days: 0,
            paid_refund_days: 0,
            ..terms
        };
        assert!(!none.came_back_late(u32::MAX) && !none.paid_long_ago(u32::MAX));
    }

    #[test]
    fn a_refund_gives_back_what_is_owed_and_what_was_paid() {
        let (amount, paid) = (Money(4500), Money(4500));
        // Paid in full.
        assert_eq!(
            refund(LostReturn::Refund, amount, Money(0), paid),
            Money(4500)
        );
        assert_eq!(
            refund(LostReturn::RefundUnpaid, amount, Money(0), paid),
            Money(0)
        );
        // Not paid at all.
        assert_eq!(
            refund(LostReturn::Refund, amount, amount, Money(0)),
            Money(4500)
        );
        assert_eq!(
            refund(LostReturn::RefundUnpaid, amount, amount, Money(0)),
            Money(4500)
        );
        // 1000 paid and 500 written off: the written off part is not given back.
        assert_eq!(
            refund(LostReturn::Restore, amount, Money(3000), Money(1000)),
            Money(4000)
        );
        assert_eq!(
            refund(LostReturn::NoRefund, amount, amount, Money(0)),
            Money(0)
        );
    }
}
