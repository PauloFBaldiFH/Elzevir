// SPDX-License-Identifier: GPL-3.0-or-later
//! The ISO 4217 currency codes a library may price in (docs/specs/acquisitions/budgets.md,
//! item 1).
//!
//! The list is generated from the extract of ISO 4217 "List one" in `data/iso/`; funds and
//! codes without a minor unit are left out there.

use crate::generated::iso4217::{CURRENCIES, PUBLISHED, SOURCE};

/// One ISO 4217 currency; ordered by code, its first field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IsoCurrency {
    /// The alphabetic code, three capital letters, for example `BRL`.
    pub code: &'static str,
    /// The English name in the list, for example `Brazilian Real`.
    pub name: &'static str,
    /// The numeric code, three digits, for example `986`.
    pub number: &'static str,
    /// Digits after the decimal mark in the currency's amounts, 0 to 4.
    pub minor_units: u8,
}

/// Every ISO 4217 currency, sorted by code.
#[must_use]
pub fn iso_currencies() -> &'static [IsoCurrency] {
    CURRENCIES
}

/// The ISO 4217 currency with alphabetic `code`, exactly as written (capital letters).
#[must_use]
pub fn iso_currency(code: &str) -> Option<&'static IsoCurrency> {
    CURRENCIES
        .binary_search_by(|currency| currency.code.cmp(code))
        .ok()
        .and_then(|index| CURRENCIES.get(index))
}

/// Where the list was downloaded from, and its publication date.
#[must_use]
pub fn iso_currency_source() -> (&'static str, &'static str) {
    (SOURCE, PUBLISHED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_holds_the_currencies_a_library_prices_in() {
        let real = iso_currency("BRL").unwrap();
        assert_eq!(
            (real.name, real.number, real.minor_units),
            ("Brazilian Real", "986", 2)
        );
        assert_eq!(iso_currency("JPY").unwrap().minor_units, 0);
        assert_eq!(iso_currency("KWD").unwrap().minor_units, 3);
        assert!(iso_currency("EUR").is_some() && iso_currency("USD").is_some());
    }

    #[test]
    fn funds_metals_and_odd_spellings_are_not_currencies() {
        for code in ["XAU", "XXX", "XTS", "BOV", "CLF", "brl", "BR", "BRLX", ""] {
            assert!(iso_currency(code).is_none(), "{code}");
        }
    }

    #[test]
    fn codes_are_sorted_and_unique() {
        assert!(
            iso_currencies()
                .windows(2)
                .all(|pair| pair[0].code < pair[1].code)
        );
        assert!(iso_currency_source().0.starts_with("https://"));
    }
}
