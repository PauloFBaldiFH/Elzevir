// SPDX-License-Identifier: GPL-3.0-or-later
//! Amounts of acquisitions money: budget totals, fund allocations and later order-line
//! prices, kept in millionths of the library's currency as Koha's `decimal(28,6)`
//! columns (docs/specs/acquisitions/budgets.md, items 8, 9 and 22).

use std::fmt;

use serde::{Deserialize, Serialize};

/// Millionths in one unit of the currency.
pub const AMOUNT_SCALE: i64 = 1_000_000;

/// The largest amount, 999,999,999,999.999999: twelve whole digits, far above any
/// library budget, so that sums of a few thousand amounts stay inside `i64`.
pub const MAX_AMOUNT: i64 = 999_999_999_999_999_999;

/// The mark between the whole part and the fraction in what staff type: a point in
/// English, a comma in Portuguese. The other mark may group thousands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalMark {
    /// `1,234.56`.
    Point,
    /// `1.234,56`.
    Comma,
}

impl DecimalMark {
    /// The mark itself.
    #[must_use]
    pub const fn character(self) -> char {
        match self {
            Self::Point => '.',
            Self::Comma => ',',
        }
    }

    /// What may group thousands beside this mark, in the ways an amount is written
    /// (docs/specs/opac/written-forms.md, item 5).
    const fn groupings(self) -> [char; 3] {
        match self {
            Self::Point => [',', '\'', '\u{2019}'],
            Self::Comma => ['.', ' ', '\u{a0}'],
        }
    }
}

/// Why a typed number was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NumberRefusal {
    /// Not digits with at most one decimal mark and well-placed thousands marks, or more
    /// decimal places than kept.
    #[error("the number is not written as digits with at most {places} decimal places")]
    Malformed {
        /// Decimal places kept.
        places: u32,
    },
    /// Above the largest value kept.
    #[error("the number is too large")]
    TooLarge,
}

/// Reads a non-negative number with at most `places` decimal places, scaled by
/// `10^places`: `1.234,56` with [`DecimalMark::Comma`] and 2 places is 123,456. Thousands
/// marks must stand between groups of three digits; spaces around are ignored.
///
/// # Errors
/// [`NumberRefusal::Malformed`] or [`NumberRefusal::TooLarge`] (above `max`).
pub fn parse_scaled(
    text: &str,
    places: u32,
    mark: DecimalMark,
    max: i64,
) -> Result<i64, NumberRefusal> {
    let malformed = NumberRefusal::Malformed { places };
    let text = text.trim();
    let (whole, fraction) = text.split_once(mark.character()).unwrap_or((text, ""));
    let [usual, others @ ..] = mark.groupings();
    let grouping = others
        .into_iter()
        .find(|grouping| whole.contains(*grouping))
        .unwrap_or(usual);
    let groups: Vec<&str> = whole.split(grouping).collect();
    let grouped = groups.len() > 1;
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let well_grouped = groups.iter().enumerate().all(|(index, group)| {
        digits(group)
            && (!grouped
                || if index == 0 {
                    (1..=3).contains(&group.len())
                } else {
                    group.len() == 3
                })
    });
    let places_given = u32::try_from(fraction.len()).unwrap_or(u32::MAX);
    if (whole.is_empty() && fraction.is_empty())
        || !well_grouped
        || !digits(fraction)
        || places_given > places
    {
        return Err(malformed);
    }
    let whole = groups.concat();
    let whole = whole.trim_start_matches('0');
    // Twenty digits are beyond `i64` whatever they are; refusing them first keeps the
    // arithmetic below from overflowing.
    if whole.len() > 19 {
        return Err(NumberRefusal::TooLarge);
    }
    let whole: i128 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| malformed)?
    };
    let fraction: i128 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().map_err(|_| malformed)?
    };
    let scale = 10_i128.pow(places);
    let value = whole * scale + fraction * 10_i128.pow(places - places_given);
    i64::try_from(value)
        .ok()
        .filter(|value| *value <= max)
        .ok_or(NumberRefusal::TooLarge)
}

/// An amount of money in millionths of the library's currency, zero or more.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(try_from = "i64", into = "i64")]
pub struct Amount(i64);

impl TryFrom<i64> for Amount {
    type Error = NumberRefusal;

    fn try_from(millionths: i64) -> Result<Self, Self::Error> {
        Self::from_millionths(millionths)
    }
}

impl From<Amount> for i64 {
    fn from(amount: Amount) -> Self {
        amount.0
    }
}

impl Amount {
    /// Nothing.
    pub const ZERO: Self = Self(0);

    /// An amount of `millionths`.
    ///
    /// # Errors
    /// [`NumberRefusal::TooLarge`] below zero or above [`MAX_AMOUNT`].
    pub const fn from_millionths(millionths: i64) -> Result<Self, NumberRefusal> {
        if millionths >= 0 && millionths <= MAX_AMOUNT {
            Ok(Self(millionths))
        } else {
            Err(NumberRefusal::TooLarge)
        }
    }

    /// An amount typed by staff, with at most 6 decimal places.
    ///
    /// # Errors
    /// As [`parse_scaled`].
    pub fn parse(text: &str, mark: DecimalMark) -> Result<Self, NumberRefusal> {
        parse_scaled(text, 6, mark, MAX_AMOUNT).map(Self)
    }

    /// The amount in millionths, as stored.
    #[must_use]
    pub const fn millionths(self) -> i64 {
        self.0
    }

    /// The amount in cents, rounded half away from zero, for display.
    #[must_use]
    pub const fn cents(self) -> i64 {
        (self.0 + 5_000) / 10_000
    }

    /// The sum of `amounts`, which may pass [`MAX_AMOUNT`].
    #[must_use]
    pub fn sum<'a>(amounts: impl IntoIterator<Item = &'a Self>) -> i128 {
        amounts.into_iter().map(|amount| i128::from(amount.0)).sum()
    }

    /// The amount that `total` (in millionths, maybe negative) stands for, zero when
    /// negative and [`MAX_AMOUNT`] when above it.
    #[must_use]
    pub fn clamped(total: i128) -> Self {
        Self(i64::try_from(total.clamp(0, i128::from(MAX_AMOUNT))).unwrap_or(MAX_AMOUNT))
    }
}

impl fmt::Display for Amount {
    /// The amount to the cent with a point and no grouping, `1234.56`; the web writes it
    /// in the reader's language.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cents = self.cents();
        write!(formatter, "{}.{:02}", cents / 100, cents % 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(text: &str, mark: DecimalMark) -> Result<i64, NumberRefusal> {
        Amount::parse(text, mark).map(Amount::millionths)
    }

    #[test]
    fn amounts_read_the_reader_s_decimal_mark() {
        use DecimalMark::{Comma, Point};
        assert_eq!(amount("1.234,56", Comma), Ok(1_234_560_000));
        assert_eq!(amount("1234,56", Comma), Ok(1_234_560_000));
        assert_eq!(amount("1.000", Comma), Ok(1_000_000_000));
        assert_eq!(amount("1,000.5", Point), Ok(1_000_500_000));
        assert_eq!(amount(" 0,000001 ", Comma), Ok(1));
        assert_eq!(amount(",5", Comma), Ok(500_000));
        assert_eq!(amount("12.", Point), Ok(12_000_000));
        assert_eq!(amount("0", Point), Ok(0));
        let malformed = Err(NumberRefusal::Malformed { places: 6 });
        for wrong in [
            "",
            ",",
            "1.5,",
            "12.34.567",
            "1.2345",
            "-1",
            "1e3",
            "1,0000001",
        ] {
            assert_eq!(amount(wrong, Comma), malformed, "{wrong:?}");
        }
        assert_eq!(amount("1,5", Point), malformed);
        assert_eq!(amount("1.0000001", Point), malformed);
    }

    #[test]
    fn thousands_are_read_in_every_form_they_are_written() {
        use DecimalMark::{Comma, Point};
        for (text, mark) in [
            ("1.234.567,89", Comma),
            ("1 234 567,89", Comma),
            ("1\u{a0}234\u{a0}567,89", Comma),
            ("1,234,567.89", Point),
            ("1'234'567.89", Point),
        ] {
            assert_eq!(amount(text, mark), Ok(1_234_567_890_000), "{text}");
        }
        for (text, mark) in [
            ("1 234.567,89", Comma),
            ("12 34,00", Comma),
            ("1'234,567.89", Point),
            ("1'234,56", Comma),
        ] {
            assert!(amount(text, mark).is_err(), "{text}");
        }
    }

    #[test]
    fn amounts_stop_at_twelve_whole_digits() {
        assert_eq!(
            amount("999999999999.999999", DecimalMark::Point),
            Ok(MAX_AMOUNT)
        );
        assert_eq!(
            amount("1000000000000", DecimalMark::Point),
            Err(NumberRefusal::TooLarge)
        );
        assert_eq!(
            amount(&"9".repeat(40), DecimalMark::Point),
            Err(NumberRefusal::TooLarge)
        );
        assert!(Amount::from_millionths(-1).is_err());
        assert!(serde_json::from_str::<Amount>("-1").is_err());
        assert_eq!(serde_json::to_string(&Amount(5)).unwrap(), "5");
    }

    #[test]
    fn amounts_show_to_the_cent() {
        let shown = |millionths| Amount(millionths).to_string();
        assert_eq!(shown(1_234_560_000), "1234.56");
        assert_eq!(shown(89_991_000), "89.99");
        assert_eq!(shown(89_995_000), "90.00");
        assert_eq!(shown(4_999), "0.00");
        assert_eq!(shown(5_000), "0.01");
    }

    #[test]
    fn sums_may_pass_the_largest_amount() {
        let big = [Amount(MAX_AMOUNT), Amount(MAX_AMOUNT)];
        assert_eq!(Amount::sum(&big), 2 * i128::from(MAX_AMOUNT));
        assert_eq!(Amount::clamped(Amount::sum(&big)), Amount(MAX_AMOUNT));
        assert_eq!(Amount::clamped(-3), Amount::ZERO);
    }

    proptest::proptest! {
        #[test]
        // The largest amounts round up past the largest amount when shown.
        fn a_shown_amount_reads_back_to_its_cents(millionths in 0..MAX_AMOUNT - 5_000) {
            let amount = Amount(millionths);
            let again = Amount::parse(&amount.to_string(), DecimalMark::Point).unwrap();
            proptest::prop_assert_eq!(again.cents(), amount.cents());
        }
    }
}
