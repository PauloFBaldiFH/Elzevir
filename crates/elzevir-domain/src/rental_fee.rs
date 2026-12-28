// SPDX-License-Identifier: GPL-3.0-or-later
//! What a loan costs: the fixed fee with its discount, and the fee by day or by hour
//! (docs/specs/circulation/rental-fees.md; ADR 0023).

use elzevir_data::RuleKind;
use jiff::Zoned;

use crate::account::rule_money;
use crate::calendar::Calendar;
use crate::catalog::{BranchId, Money};
use crate::circulation_rules::{CirculationRule, RuleScopeKey, effective_rule};

/// The fees of a loan, or of a renewal of it. Each is `None` when there is none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RentalFees {
    /// The fixed fee, its discount taken off (Koha: `RENT`, `RENT_RENEW`).
    pub fixed: Option<Money>,
    /// The fee of the days or hours of the loan (Koha: `RENT_DAILY`, `RENT_DAILY_RENEW`).
    pub by_time: Option<Money>,
}

impl RentalFees {
    /// Both fees together; `None` when the loan costs nothing.
    #[must_use]
    pub fn total(&self) -> Option<Money> {
        let sum = [self.fixed, self.by_time]
            .into_iter()
            .flatten()
            .fold(0_i64, |sum, fee| sum.saturating_add(fee.0));
        (sum > 0).then_some(Money(sum))
    }
}

/// When a loan happens: from the checkout, or the due date it had, to its due date.
#[derive(Debug, Clone, Copy)]
pub struct RentalPeriod<'a> {
    /// The checkout, or the due date before the renewal.
    pub from: &'a Zoned,
    /// The due date.
    pub to: &'a Zoned,
    /// The calendar of the branch whose rules lend the Item, when its closed days cost
    /// nothing.
    pub open_days: Option<&'a Calendar>,
}

/// The fees of a loan by the rules at `at`. The discount is the one of the branch of the
/// desk, and with no desk the one for any branch.
///
/// Koha: `C4::Circulation::GetIssuingCharges` and
/// `Koha::Charges::Fees::accumulate_rentalcharge`.
#[must_use]
pub fn rental_fees(
    rules: &[CirculationRule],
    at: &RuleScopeKey,
    desk: Option<BranchId>,
    period: RentalPeriod<'_>,
) -> RentalFees {
    let some = |fee: Money| (fee.0 > 0).then_some(fee);
    let discounted = RuleScopeKey {
        branch: desk,
        ..*at
    };
    let discount = effective_rule(rules, RuleKind::Rentaldiscount, &discounted)
        .map_or("0", |rule| rule.value.as_str());
    RentalFees {
        fixed: price(rules, RuleKind::RentalFee, at)
            .and_then(|fee| some(discounted_fee(fee, discount))),
        by_time: fee_by_time(rules, at, period).and_then(some),
    }
}

/// The amount of the rule of `kind`, when it is above zero.
fn price(rules: &[CirculationRule], kind: RuleKind, at: &RuleScopeKey) -> Option<Money> {
    effective_rule(rules, kind, at)
        .and_then(|rule| rule_money(&rule.value))
        .filter(|fee| fee.0 > 0)
}

/// `fee` without `percent` of it.
///
/// Half a cent goes up or down as Koha's binary fractions round it (2.25 less 50% is 1.12,
/// 0.05 less 50% is 0.03), with no rule in cents that says which. The amounts go through the
/// same fractions here, and come back whole cents.
#[expect(
    clippy::float_arithmetic,
    reason = "parity: Koha rounds the discounted fee in binary fractions, and the amount is \
              whole cents before and after"
)]
fn discounted_fee(fee: Money, percent: &str) -> Money {
    let digits = |text: &str| {
        let end = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'));
        text.get(..end.unwrap_or(text.len()))
            .and_then(|number| number.parse::<f64>().ok())
    };
    let percent = digits(percent.trim()).unwrap_or(0.0);
    let Some(amount) = digits(&format!("{}.{:02}", fee.0 / 100, fee.0 % 100)) else {
        return fee;
    };
    rule_money(&format!("{:.2}", amount * (100.0 - percent) / 100.0)).unwrap_or(fee)
}

/// The fee of the days of the loan, or of its hours when the loan is by the hour. A loan
/// period with no unit or an explicit blank uses days (DEV-0055).
fn fee_by_time(
    rules: &[CirculationRule],
    at: &RuleScopeKey,
    period: RentalPeriod<'_>,
) -> Option<Money> {
    let by_days = effective_rule(rules, RuleKind::Lengthunit, at)
        .is_none_or(|rule| matches!(rule.value.as_str(), "" | "days"));
    let (kind, units) = if by_days {
        (RuleKind::RentalFeeDaily, days(period))
    } else {
        (RuleKind::RentalFeeHourly, hours(period))
    };
    Some(Money(price(rules, kind, at)?.0.saturating_mul(units)))
}

/// The days between the two ends, in either order, less the closed ones from the first to
/// the last, both included.
///
/// Koha: `Koha::Calendar::days_between`.
fn days(period: RentalPeriod<'_>) -> i64 {
    let (from, to) = (period.from.date(), period.to.date());
    let (first, last) = (from.min(to), from.max(to));
    let all = last.duration_since(first).as_hours() / 24;
    all - period
        .open_days
        .map_or(0, |calendar| calendar.closed_days(first, last))
}

/// The whole hours between the two ends, in either order, less 24 for each closed day from
/// `from` to `to`: a renewal that brings the due date forward takes none away.
///
/// Koha: `Koha::Calendar::hours_between`.
fn hours(period: RentalPeriod<'_>) -> i64 {
    let minute = |moment: &Zoned| moment.timestamp().as_second().div_euclid(60);
    let minutes = (minute(period.to) - minute(period.from)).abs();
    let closed = period.open_days.map_or(0, |calendar| {
        calendar.closed_days(period.from.date(), period.to.date())
    });
    (minutes - closed * 24 * 60) / 60
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::catalog::PolicyId;
    use crate::patron::PatronCategoryId;

    const AT: RuleScopeKey = RuleScopeKey {
        branch: Some(BranchId(1)),
        category: Some(PatronCategoryId(1)),
        policy: Some(PolicyId(1)),
    };

    fn rule(kind: RuleKind, branch: Option<i64>, value: &str) -> CirculationRule {
        CirculationRule {
            kind,
            scope: RuleScopeKey {
                branch: branch.map(BranchId),
                category: None,
                policy: None,
            },
            value: value.to_owned(),
        }
    }

    fn fees(rules: &[CirculationRule], desk: Option<i64>, days: i64) -> RentalFees {
        let from: Zoned = "2026-12-07T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        let to = from.checked_add(jiff::Span::new().days(days)).unwrap();
        let period = RentalPeriod {
            from: &from,
            to: &to,
            open_days: None,
        };
        rental_fees(rules, &AT, desk.map(BranchId), period)
    }

    #[test]
    fn missing_and_blank_units_charge_days_even_when_hours_have_a_price() {
        let mut rules = vec![
            rule(RuleKind::RentalFeeDaily, None, "0.50"),
            rule(RuleKind::RentalFeeHourly, None, "0.10"),
        ];
        assert_eq!(fees(&rules, None, 7).by_time, Some(Money(350)));
        rules.push(rule(RuleKind::Lengthunit, None, "hours"));
        assert_eq!(fees(&rules, None, 7).by_time, Some(Money(1680)));
        rules.push(rule(RuleKind::Lengthunit, Some(1), ""));
        assert_eq!(fees(&rules, None, 7).by_time, Some(Money(350)));
    }

    #[test]
    fn a_library_with_no_fee_charges_nothing() {
        let rules = [
            rule(RuleKind::Lengthunit, None, "days"),
            rule(RuleKind::Rentaldiscount, None, "10"),
        ];
        assert_eq!(fees(&rules, Some(1), 7), RentalFees::default());
        assert_eq!(fees(&rules, Some(1), 7).total(), None);
    }

    #[test]
    fn the_discount_is_the_one_of_the_desk_and_touches_only_the_fixed_fee() {
        let rules = [
            rule(RuleKind::Lengthunit, None, "days"),
            rule(RuleKind::RentalFee, None, "2.00"),
            rule(RuleKind::RentalFeeDaily, None, "0.30"),
            rule(RuleKind::Rentaldiscount, Some(1), "50"),
            rule(RuleKind::Rentaldiscount, None, "10"),
        ];
        let expected = |fixed| RentalFees {
            fixed: Some(Money(fixed)),
            by_time: Some(Money(210)),
        };
        assert_eq!(fees(&rules, Some(1), 7), expected(100));
        assert_eq!(fees(&rules, Some(2), 7), expected(180));
        assert_eq!(fees(&rules, None, 7), expected(180));
        assert_eq!(fees(&rules, None, 7).total(), Some(Money(390)));
    }

    proptest! {
        /// A discount never makes a loan dearer, and never gives money back.
        #[test]
        fn a_discount_stays_between_nothing_and_the_fee(cents in 1_i64..1_000_000, percent in 0_u32..=100) {
            let fee = discounted_fee(Money(cents), &percent.to_string());
            prop_assert!((0..=cents).contains(&fee.0), "{fee:?}");
        }

        /// Closed days only take away.
        #[test]
        fn closed_days_never_add(count in 0_i64..400) {
            let from: Zoned = "2026-12-07T10:00:00-03:00[America/Sao_Paulo]".parse().unwrap();
            let to = from.checked_add(jiff::Span::new().days(count)).unwrap();
            let calendar = Calendar::always_open().closed_every(jiff::civil::Weekday::Sunday);
            let all = RentalPeriod { from: &from, to: &to, open_days: None };
            let open = RentalPeriod { open_days: Some(&calendar), ..all };
            prop_assert!(days(open) <= days(all));
            prop_assert!(hours(open) <= hours(all));
        }
    }
}
