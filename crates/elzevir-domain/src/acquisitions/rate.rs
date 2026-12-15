// SPDX-License-Identifier: GPL-3.0-or-later
//! A vendor's tax rate and discount, fixed integers as Koha's columns keep them
//! (docs/specs/acquisitions/vendors.md, item 16; ADR 0012, decision 3). Order lines take
//! them as their defaults in task 11.4.

use serde::{Deserialize, Serialize};

use super::amount::{DecimalMark, NumberRefusal, parse_scaled};

/// The largest tax rate, 99.99%, in ten-thousandths of one.
pub const MAX_TAX_RATE: i64 = 9_999;

/// The largest discount, 99.9999%, in ten-thousandths of a percentage point.
pub const MAX_DISCOUNT: i64 = 999_999;

/// A tax rate as a fraction of the price, in ten-thousandths of one: 12% is 1,200, as
/// Koha's `tax_rate` `decimal(6,4)` holds 0.1200.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct TaxRate(i64);

impl TryFrom<i64> for TaxRate {
    type Error = NumberRefusal;

    fn try_from(ten_thousandths: i64) -> Result<Self, Self::Error> {
        Self::from_ten_thousandths(ten_thousandths)
    }
}

impl From<TaxRate> for i64 {
    fn from(rate: TaxRate) -> Self {
        rate.0
    }
}

impl TaxRate {
    /// No tax, an order line's rate when neither staff nor the vendor give one.
    pub const ZERO: Self = Self(0);

    /// A rate of `ten_thousandths` of one, from 0 to 99.99%.
    ///
    /// # Errors
    /// [`NumberRefusal::TooLarge`] outside that range.
    pub const fn from_ten_thousandths(ten_thousandths: i64) -> Result<Self, NumberRefusal> {
        if ten_thousandths >= 0 && ten_thousandths <= MAX_TAX_RATE {
            Ok(Self(ten_thousandths))
        } else {
            Err(NumberRefusal::TooLarge)
        }
    }

    /// A percentage typed by staff with at most 2 decimal places (`12,5` is 12.5%); empty
    /// means none.
    ///
    /// # Errors
    /// As [`parse_scaled`].
    pub fn parse(text: &str, mark: DecimalMark) -> Result<Option<Self>, NumberRefusal> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        // A percentage in hundredths is a fraction in ten-thousandths.
        parse_scaled(text, 2, mark, MAX_TAX_RATE).map(|value| Some(Self(value)))
    }

    /// The rate in ten-thousandths of one, as stored.
    #[must_use]
    pub const fn ten_thousandths(self) -> i64 {
        self.0
    }
}

/// A discount as a percentage, in ten-thousandths of a percentage point: 12.5% is
/// 125,000, as Koha's `discount` `float(6,4)` holds 12.5000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct Discount(i64);

impl TryFrom<i64> for Discount {
    type Error = NumberRefusal;

    fn try_from(ten_thousandths: i64) -> Result<Self, Self::Error> {
        Self::from_ten_thousandths(ten_thousandths)
    }
}

impl From<Discount> for i64 {
    fn from(discount: Discount) -> Self {
        discount.0
    }
}

impl Discount {
    /// No discount, an order line's when neither staff nor the vendor give one.
    pub const ZERO: Self = Self(0);

    /// A discount of `ten_thousandths` of a percentage point, from 0 to 99.9999%. Koha's
    /// form also takes a negative discount; a surcharge is not a discount, so it is
    /// refused.
    ///
    /// # Errors
    /// [`NumberRefusal::TooLarge`] outside that range.
    pub const fn from_ten_thousandths(ten_thousandths: i64) -> Result<Self, NumberRefusal> {
        if ten_thousandths >= 0 && ten_thousandths <= MAX_DISCOUNT {
            Ok(Self(ten_thousandths))
        } else {
            Err(NumberRefusal::TooLarge)
        }
    }

    /// A percentage typed by staff with at most 4 decimal places; empty means none. A
    /// minus sign is refused as malformed, since [`parse_scaled`] reads digits only.
    ///
    /// # Errors
    /// As [`parse_scaled`].
    pub fn parse(text: &str, mark: DecimalMark) -> Result<Option<Self>, NumberRefusal> {
        if text.trim().is_empty() {
            return Ok(None);
        }
        parse_scaled(text, 4, mark, MAX_DISCOUNT).map(|value| Some(Self(value)))
    }

    /// The discount in ten-thousandths of a percentage point, as stored.
    #[must_use]
    pub const fn ten_thousandths(self) -> i64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tax_rate_is_a_percentage_with_two_places() {
        let rate = TaxRate::parse("12,5", DecimalMark::Comma).unwrap().unwrap();
        assert_eq!(rate.ten_thousandths(), 1_250);
        assert_eq!(
            TaxRate::parse("99.99", DecimalMark::Point).unwrap(),
            Some(TaxRate(9_999))
        );
        assert_eq!(TaxRate::parse(" ", DecimalMark::Point), Ok(None));
        assert_eq!(
            TaxRate::parse("0", DecimalMark::Point),
            Ok(Some(TaxRate(0)))
        );
    }

    #[test]
    fn a_tax_rate_of_a_hundred_percent_or_three_places_is_refused() {
        assert_eq!(
            TaxRate::parse("100", DecimalMark::Point),
            Err(NumberRefusal::TooLarge)
        );
        assert_eq!(
            TaxRate::parse("1.234", DecimalMark::Point),
            Err(NumberRefusal::Malformed { places: 2 })
        );
        assert!(TaxRate::try_from(-1).is_err());
        assert!(TaxRate::try_from(10_000).is_err());
    }

    #[test]
    fn a_discount_keeps_four_places_and_refuses_a_surcharge() {
        assert_eq!(
            Discount::parse("12,3456", DecimalMark::Comma)
                .unwrap()
                .unwrap()
                .ten_thousandths(),
            123_456
        );
        assert_eq!(
            Discount::parse("100", DecimalMark::Point),
            Err(NumberRefusal::TooLarge)
        );
        assert_eq!(
            Discount::parse("-5", DecimalMark::Point),
            Err(NumberRefusal::Malformed { places: 4 })
        );
        assert!(Discount::try_from(-1).is_err());
        assert_eq!(Discount::try_from(999_999).map(i64::from), Ok(999_999));
    }
}
