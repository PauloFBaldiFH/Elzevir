// SPDX-License-Identifier: GPL-3.0-or-later
//! What a drawer should have at the end of a session, and what the count said
//! (docs/specs/circulation/cash-register.md, items 8 to 18 and 28).

use crate::catalog::Money;

/// Something that changes what a session's drawer should have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashEntry {
    /// An account line, with its amount as the account keeps it: a payment is below zero, a
    /// payout or a void above.
    Line {
        /// The amount of the line.
        amount: Money,
        /// Whether its money went into, or came out of, the drawer.
        in_drawer: bool,
    },
    /// Money put in (above zero) or taken out (below zero) with no patron.
    Movement(Money),
}

/// What the drawer should have: the float and everything that came in and went out of it. A
/// sum of whole cents, so the order does not matter.
///
/// Koha: `Koha::Cash::Register::outstanding_accountlines` with `total`, whose sign is the
/// account's.
#[must_use]
pub fn expected(float: Money, entries: impl IntoIterator<Item = CashEntry>) -> Money {
    let cents = entries
        .into_iter()
        .fold(float.0, |total, entry| match entry {
            CashEntry::Line {
                amount,
                in_drawer: true,
            } => total.saturating_sub(amount.0),
            CashEntry::Line { .. } => total,
            CashEntry::Movement(amount) => total.saturating_add(amount.0),
        });
    Money(cents)
}

/// How a count compares with what was expected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountOutcome {
    /// They agree: the count closes the session.
    Even,
    /// They do not, and somebody has to say why. Below zero, money is missing.
    Off(Money),
}

/// Compares what was counted with what was `expected` (item 10).
#[must_use]
pub fn compare(counted: Money, expected: Money) -> CountOutcome {
    match counted.0.saturating_sub(expected.0) {
        0 => CountOutcome::Even,
        difference => CountOutcome::Off(Money(difference)),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const fn line(cents: i64, in_drawer: bool) -> CashEntry {
        CashEntry::Line {
            amount: Money(cents),
            in_drawer,
        }
    }

    #[test]
    fn a_day_with_cash_card_refund_and_bank() {
        let day = [
            line(-1_000, true),
            line(-2_010, false),
            line(250, true),
            CashEntry::Movement(Money(-5_000)),
            CashEntry::Movement(Money(2_000)),
        ];
        assert_eq!(expected(Money(5_000), day), Money(2_750));
        assert_eq!(expected(Money(5_000), []), Money(5_000));
    }

    #[test]
    fn a_count_agrees_or_says_by_how_much_it_does_not() {
        assert_eq!(compare(Money(100), Money(100)), CountOutcome::Even);
        assert_eq!(
            compare(Money(90), Money(100)),
            CountOutcome::Off(Money(-10))
        );
        assert_eq!(
            compare(Money(110), Money(100)),
            CountOutcome::Off(Money(10))
        );
    }

    fn entry() -> impl Strategy<Value = CashEntry> {
        let cents = -1_000_000_i64..1_000_000;
        prop_oneof![
            (cents.clone(), any::<bool>()).prop_map(|(cents, drawer)| line(cents, drawer)),
            cents.prop_map(|cents| CashEntry::Movement(Money(cents))),
        ]
    }

    proptest! {
        /// ADR 0043: float, plus lines, plus movements, for any order of events.
        #[test]
        fn the_order_of_the_day_does_not_matter(
            float in 0_i64..1_000_000,
            (day, shuffled) in prop::collection::vec(entry(), 0..40)
                .prop_flat_map(|day| (Just(day.clone()), Just(day).prop_shuffle())),
        ) {
            prop_assert_eq!(
                expected(Money(float), day.iter().copied()),
                expected(Money(float), shuffled)
            );
        }

        /// A line and its void leave the drawer as it was.
        #[test]
        fn a_void_takes_back_what_the_payment_put(cents in 1_i64..1_000_000, drawer in any::<bool>()) {
            let both = [line(-cents, drawer), line(cents, drawer)];
            prop_assert_eq!(expected(Money(0), both), Money(0));
        }
    }
}
