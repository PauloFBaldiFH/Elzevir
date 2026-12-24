// SPDX-License-Identifier: GPL-3.0-or-later
//! The enrolment fee: how much, and when it is charged
//! (docs/specs/circulation/enrolment-fee.md).

use elzevir_data::RuleKind;

use crate::account::{DebitType, rule_money};
use crate::catalog::Money;
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};
use crate::patron::PatronCategoryId;

/// What a patron did that may cost the enrolment fee of a category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrolmentCharge {
    /// Enrolled in the category.
    Enrolment,
    /// Renewed the enrolment.
    Renewal,
    /// Went to the category from another one.
    CategoryChange,
}

impl EnrolmentCharge {
    /// The debit that charges it.
    ///
    /// Koha: `Koha::Patron::add_enrolment_fee_if_needed`, `$renewal`.
    #[must_use]
    pub const fn debit(self) -> DebitType {
        match self {
            Self::Enrolment => DebitType::Account,
            Self::Renewal | Self::CategoryChange => DebitType::AccountRenew,
        }
    }

    /// Whether the library charges it, `on_change` being its choice about a change of
    /// category (Koha: `FeeOnChangePatronCategory`).
    #[must_use]
    pub const fn charged(self, on_change: bool) -> bool {
        match self {
            Self::Enrolment | Self::Renewal => true,
            Self::CategoryChange => on_change,
        }
    }
}

/// The fee of `category` by the library's rules; `None` for no fee: no rule, or zero.
///
/// Koha: `Koha::Patron::add_enrolment_fee_if_needed` (`categories.enrolmentfee`).
#[must_use]
pub fn enrolment_fee(rules: &[CirculationRule], category: PatronCategoryId) -> Option<Money> {
    let scope = RuleScopeKey {
        category: Some(category),
        ..RuleScopeKey::default()
    };
    effective_rule(rules, RuleKind::EnrolmentFee, &scope)
        .and_then(|rule| rule_money(&rule.value))
        .filter(|fee| fee.0 > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(category: Option<i64>, value: &str) -> CirculationRule {
        CirculationRule {
            kind: RuleKind::EnrolmentFee,
            scope: RuleScopeKey {
                category: category.map(PatronCategoryId),
                ..RuleScopeKey::default()
            },
            value: value.to_owned(),
        }
    }

    #[test]
    fn the_rule_of_the_category_wins_over_the_one_for_any_and_zero_is_no_fee() {
        let rules = [rule(None, "3"), rule(Some(1), "5.00"), rule(Some(2), "0")];
        let fee = |category| enrolment_fee(&rules, PatronCategoryId(category));
        assert_eq!(fee(1), Some(Money(500)));
        assert_eq!(fee(2), None);
        assert_eq!(fee(3), Some(Money(300)));
        assert_eq!(enrolment_fee(&[], PatronCategoryId(1)), None);
    }

    #[test]
    fn only_a_change_of_category_waits_for_the_choice() {
        use EnrolmentCharge as C;
        for (charge, debit, off) in [
            (C::Enrolment, DebitType::Account, true),
            (C::Renewal, DebitType::AccountRenew, true),
            (C::CategoryChange, DebitType::AccountRenew, false),
        ] {
            assert_eq!(charge.debit(), debit);
            assert_eq!(charge.charged(false), off);
            assert!(charge.charged(true));
        }
    }
}
