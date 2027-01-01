// SPDX-License-Identifier: GPL-3.0-or-later
//! What a use of a package cost (docs/specs/acquisitions/electronic-resources.md, section
//! 10). Pure: it shares what was paid among the months it paid for, and divides. Koha has
//! nothing like it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::counter::Month;
use super::totals::Balance;

/// The most months a payment is for: ten years.
pub const MAX_PAID_MONTHS: u32 = 120;

/// The months a payment is for, from one to another, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaidMonths {
    /// The first month.
    pub from: Month,
    /// The last month.
    pub to: Month,
}

impl PaidMonths {
    /// How many months there are; `None` when the last comes before the first, or when they
    /// are more than [`MAX_PAID_MONTHS`].
    #[must_use]
    pub fn count(self) -> Option<u32> {
        let since = |month: Month| i32::from(month.year) * 12 + i32::from(month.month);
        u32::try_from(since(self.to) - since(self.from) + 1)
            .ok()
            .filter(|count| *count >= 1 && *count <= MAX_PAID_MONTHS)
    }

    /// Whether `month` is one of them.
    #[must_use]
    pub fn has(self, month: Month) -> bool {
        self.from <= month && month <= self.to
    }
}

/// An amount paid for some months.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paid {
    /// How much.
    pub amount: Balance,
    /// For which months.
    pub months: PaidMonths,
}

/// How much of `paid` was for the months `counted`: every month of a payment is worth the
/// same (item 56).
#[must_use]
pub fn paid_for(paid: &[Paid], counted: &BTreeSet<Month>) -> Balance {
    paid.iter()
        .filter_map(|one| {
            let all = one.months.count()?;
            let inside = counted
                .iter()
                .filter(|month| one.months.has(**month))
                .count();
            let inside = i128::try_from(inside).ok()?;
            Some(Balance::from_millionths(divided(
                one.amount.millionths() * inside,
                i128::from(all),
            )))
        })
        .fold(Balance::ZERO, |sum, one| sum + one)
}

/// What each of `uses` cost; `None` when there was none (item 57).
#[must_use]
pub fn cost_per_use(cost: Balance, uses: u64) -> Option<Balance> {
    (uses > 0).then(|| Balance::from_millionths(divided(cost.millionths(), i128::from(uses))))
}

/// `amount` divided by `parts`, one or more, rounded half away from zero.
const fn divided(amount: i128, parts: i128) -> i128 {
    let half = parts / 2;
    if amount < 0 {
        (amount - half) / parts
    } else {
        (amount + half) / parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn month(year: i16, month: i8) -> Month {
        Month::new(year, month).unwrap()
    }

    fn year(year: i16) -> PaidMonths {
        PaidMonths {
            from: month(year, 1),
            to: month(year, 12),
        }
    }

    fn reais(amount: i128) -> Balance {
        Balance::from_millionths(amount * 1_000_000)
    }

    fn months(year: i16, last: i8) -> BTreeSet<Month> {
        (1..=last).map(|one| month(year, one)).collect()
    }

    #[test]
    fn a_whole_year_costs_what_was_paid_and_half_of_it_half() {
        let paid = [Paid {
            amount: reais(1_200),
            months: year(2025),
        }];
        assert_eq!(paid_for(&paid, &months(2025, 12)), reais(1_200));
        assert_eq!(paid_for(&paid, &months(2025, 6)), reais(600));
        assert_eq!(paid_for(&paid, &months(2026, 12)), Balance::ZERO);
        assert_eq!(cost_per_use(reais(1_200), 400), Some(reais(3)));
        assert_eq!(cost_per_use(reais(1_200), 0), None);
    }

    #[test]
    fn payments_of_other_months_and_credits_add_up() {
        let across = PaidMonths {
            from: month(2025, 7),
            to: month(2026, 6),
        };
        let paid = [
            Paid {
                amount: reais(1_200),
                months: across,
            },
            Paid {
                amount: reais(-120),
                months: year(2025),
            },
        ];
        assert_eq!(paid_for(&paid, &months(2025, 12)), reais(480));
        assert_eq!(paid_for(&paid, &months(2026, 12)), reais(600));
    }

    #[test]
    fn what_does_not_divide_is_rounded_half_away_from_zero() {
        assert_eq!(
            cost_per_use(reais(2), 3),
            Some(Balance::from_millionths(666_667))
        );
        assert_eq!(
            cost_per_use(reais(-2), 3),
            Some(Balance::from_millionths(-666_667))
        );
    }

    #[test]
    fn months_out_of_order_or_too_many_are_no_period() {
        let back = PaidMonths {
            from: month(2025, 2),
            to: month(2025, 1),
        };
        assert_eq!(back.count(), None);
        assert_eq!(year(2025).count(), Some(12));
        let long = PaidMonths {
            from: month(2025, 1),
            to: month(2035, 1),
        };
        assert_eq!(long.count(), None);
    }
}
