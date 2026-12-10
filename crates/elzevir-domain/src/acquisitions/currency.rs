// SPDX-License-Identifier: GPL-3.0-or-later
//! A library's currencies: the ISO 4217 code, the symbol and how it is written, and the
//! rate into the library's own currency (docs/specs/acquisitions/budgets.md, items 1 to 4).

use std::fmt;

use elzevir_data::currency::{IsoCurrency, iso_currency};
use serde::{Deserialize, Serialize};

use super::amount::{Amount, NumberRefusal};

/// Hundred-thousandths in one unit of a rate: rates keep 5 decimal places, as Koha's
/// `currency.rate float(15,5)`.
pub const RATE_SCALE: i64 = 100_000;

/// The largest rate, 99,999.99999: ten digits in hundred-thousandths, Koha's 15 digits
/// less the ones no real rate uses.
pub const MAX_RATE: i64 = 9_999_999_999;

/// The longest symbol, in characters (Koha: `currency.symbol varchar(5)`).
pub const MAX_SYMBOL: usize = 5;

/// A code of the ISO 4217 list (item 1), stored and sent as its three letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CurrencyCode(&'static IsoCurrency);

impl TryFrom<String> for CurrencyCode {
    type Error = CurrencyRefusal;

    fn try_from(code: String) -> Result<Self, Self::Error> {
        Self::parse(&code)
    }
}

impl From<CurrencyCode> for String {
    fn from(code: CurrencyCode) -> Self {
        code.as_str().to_owned()
    }
}

impl CurrencyCode {
    /// The currency with `code`, written in capital letters as in the list; surrounding
    /// spaces are ignored.
    ///
    /// # Errors
    /// [`CurrencyRefusal::UnknownCode`] when the list has no such code.
    pub fn parse(code: &str) -> Result<Self, CurrencyRefusal> {
        iso_currency(code.trim())
            .map(Self)
            .ok_or_else(|| CurrencyRefusal::UnknownCode {
                code: code.trim().chars().take(8).collect(),
            })
    }

    /// The three letters, for example `BRL`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        self.0.code
    }

    /// The English name in the list, for example `Brazilian Real`.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.0.name
    }

    /// Digits after the decimal mark in the currency's amounts.
    #[must_use]
    pub fn minor_units(self) -> u8 {
        self.0.minor_units
    }
}

impl fmt::Display for CurrencyCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// How much one unit of a currency is worth in the library's currency, in
/// hundred-thousandths (item 2): a foreign price times the rate is the price in the
/// library's currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct ExchangeRate(i64);

impl TryFrom<i64> for ExchangeRate {
    type Error = CurrencyRefusal;

    fn try_from(scaled: i64) -> Result<Self, Self::Error> {
        Self::from_scaled(scaled)
    }
}

impl From<ExchangeRate> for i64 {
    fn from(rate: ExchangeRate) -> Self {
        rate.0
    }
}

impl ExchangeRate {
    /// The rate of the library's own currency.
    pub const ONE: Self = Self(RATE_SCALE);

    /// A rate of `scaled` hundred-thousandths.
    ///
    /// # Errors
    /// [`CurrencyRefusal::RateOutOfRange`] unless it is above zero and at most
    /// [`MAX_RATE`].
    pub fn from_scaled(scaled: i64) -> Result<Self, CurrencyRefusal> {
        if (1..=MAX_RATE).contains(&scaled) {
            Ok(Self(scaled))
        } else {
            Err(CurrencyRefusal::RateOutOfRange)
        }
    }

    /// A rate typed by staff or read from Koha: digits with an optional decimal mark
    /// (`.` or `,`) and at most 5 decimal places, such as `5.4321` or `0,19`.
    ///
    /// # Errors
    /// [`CurrencyRefusal::BadRate`] for anything else, [`CurrencyRefusal::RateOutOfRange`]
    /// for zero or a rate above [`MAX_RATE`].
    pub fn parse(text: &str) -> Result<Self, CurrencyRefusal> {
        let text = text.trim();
        let (whole, fraction) = text.split_once(['.', ',']).unwrap_or((text, ""));
        let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if (whole.is_empty() && fraction.is_empty())
            || !digits(whole)
            || !digits(fraction)
            || fraction.len() > 5
        {
            return Err(CurrencyRefusal::BadRate);
        }
        // More than 11 whole digits is out of range whatever they are, and keeps the
        // parse below from overflowing.
        let whole = whole.trim_start_matches('0');
        if whole.len() > 11 {
            return Err(CurrencyRefusal::RateOutOfRange);
        }
        let whole: i64 = if whole.is_empty() {
            0
        } else {
            whole.parse().map_err(|_| CurrencyRefusal::BadRate)?
        };
        let fraction: i64 = format!("{fraction:0<5}")
            .parse()
            .map_err(|_| CurrencyRefusal::BadRate)?;
        Self::from_scaled(whole * RATE_SCALE + fraction)
    }

    /// The rate in hundred-thousandths, as stored.
    #[must_use]
    pub const fn scaled(self) -> i64 {
        self.0
    }

    /// `copies` of something priced `price` in this currency, in the library's own
    /// currency: the price times the copies times the rate, rounded to the millionth half
    /// away from zero (item 21).
    ///
    /// Koha: `acq.js`, `calcNewsuggTotal`, which rounds the total to the cent instead.
    ///
    /// # Errors
    /// [`NumberRefusal::TooLarge`] when the total passes the largest amount kept.
    pub fn total(self, price: Amount, copies: u16) -> Result<Amount, NumberRefusal> {
        // At most 10^18 * 999 * 10^10, far inside `i128`.
        let scaled = i128::from(price.millionths()) * i128::from(copies) * i128::from(self.0);
        let scale = i128::from(RATE_SCALE);
        let rounded = (scaled + scale / 2) / scale;
        i64::try_from(rounded)
            .map_err(|_| NumberRefusal::TooLarge)
            .and_then(Amount::from_millionths)
    }
}

impl fmt::Display for ExchangeRate {
    /// The rate with a point and at least two decimal places, without trailing zeros
    /// beyond them: `1.00`, `5.4321`.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fraction = format!("{:05}", self.0 % RATE_SCALE);
        let trimmed = fraction.trim_end_matches('0');
        let shown = if trimmed.len() < 2 {
            fraction.get(..2).unwrap_or("00")
        } else {
            trimmed
        };
        write!(formatter, "{}.{shown}", self.0 / RATE_SCALE)
    }
}

/// Where a currency stands in the library (items 3 and 4). Koha keeps two flags,
/// `active` and `archived`; the active currency is never archived, so three states cover
/// every case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurrencyState {
    /// The library's own currency, in which every amount is kept; its rate is 1.
    Active,
    /// A foreign currency offered for new vendors and lines.
    Offered,
    /// A foreign currency kept on what used it and no longer offered.
    Archived,
}

impl CurrencyState {
    /// Every state, in the page's order.
    pub const ALL: [Self; 3] = [Self::Active, Self::Offered, Self::Archived];

    /// The name stored in the database and used in forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Offered => "offered",
            Self::Archived => "archived",
        }
    }

    /// The state of a stored or posted name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == name)
    }

    /// The state of Koha's two flags. A row Koha marks both active and archived is the
    /// library's currency: Koha keeps using it as such.
    #[must_use]
    pub const fn from_koha(active: bool, archived: bool) -> Self {
        match (active, archived) {
            (true, _) => Self::Active,
            (false, false) => Self::Offered,
            (false, true) => Self::Archived,
        }
    }
}

/// A currency as the library keeps it (items 1 to 4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Currency {
    /// Its ISO 4217 code, which is also its name.
    pub code: CurrencyCode,
    /// The symbol written with amounts, 1 to 5 characters, such as `R$`.
    pub symbol: String,
    /// Whether the symbol comes before the amount (Koha: `p_cs_precedes`).
    pub symbol_first: bool,
    /// Whether a space separates the symbol from the amount (Koha: `p_sep_by_space`).
    pub symbol_space: bool,
    /// The rate into the library's currency; always [`ExchangeRate::ONE`] when active.
    pub rate: ExchangeRate,
    /// Whether it is the library's own, offered or archived.
    pub state: CurrencyState,
}

impl Currency {
    /// The currency as staff filled it in, checked: the symbol is trimmed and its length
    /// checked, and the active currency's rate becomes 1 (item 3; Koha's form forces 1.0
    /// for the active one).
    ///
    /// # Errors
    /// [`CurrencyRefusal::SymbolLength`].
    pub fn checked(mut self) -> Result<Self, CurrencyRefusal> {
        let symbol = self.symbol.trim();
        let length = symbol.chars().count();
        if !(1..=MAX_SYMBOL).contains(&length) || symbol.chars().any(char::is_control) {
            return Err(CurrencyRefusal::SymbolLength { length });
        }
        self.symbol = symbol.to_owned();
        if self.state == CurrencyState::Active {
            self.rate = ExchangeRate::ONE;
        }
        Ok(self)
    }
}

/// Why a currency was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CurrencyRefusal {
    /// The code is not in the ISO 4217 list (at most 8 characters of it kept).
    #[error("{code} is not an ISO 4217 currency code")]
    UnknownCode {
        /// What was given.
        code: String,
    },
    /// The rate is not a number with at most 5 decimal places.
    #[error("the rate is not a number with at most 5 decimal places")]
    BadRate,
    /// The rate is zero or above 99,999.99999.
    #[error("the rate must be above zero and at most 99,999.99999")]
    RateOutOfRange,
    /// The symbol is empty, longer than 5 characters or holds control characters.
    #[error("the symbol has {length} characters; it takes 1 to 5")]
    SymbolLength {
        /// Characters given, after trimming.
        length: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_total_is_the_price_times_the_copies_times_the_rate() {
        let rate = ExchangeRate::parse("5.4321").unwrap();
        let price = Amount::from_millionths(10_500_000).unwrap();
        // 10.5 * 3 * 5.4321 = 171.11115.
        assert_eq!(rate.total(price, 3).unwrap().millionths(), 171_111_150);
        assert_eq!(ExchangeRate::ONE.total(price, 1).unwrap(), price);
        assert_eq!(ExchangeRate::ONE.total(price, 0).unwrap(), Amount::ZERO);
    }

    #[test]
    fn a_total_rounds_half_a_millionth_away_from_zero_and_stops_at_the_largest_amount() {
        let half = ExchangeRate::from_scaled(50_000).unwrap();
        // 0.000003 * 0.5 = 0.0000015, which rounds to 0.000002.
        let price = Amount::from_millionths(3).unwrap();
        assert_eq!(half.total(price, 1).unwrap().millionths(), 2);
        let largest = Amount::from_millionths(crate::acquisitions::amount::MAX_AMOUNT).unwrap();
        assert_eq!(ExchangeRate::ONE.total(largest, 1).unwrap(), largest);
        assert_eq!(
            ExchangeRate::ONE.total(largest, 2),
            Err(NumberRefusal::TooLarge)
        );
        let rate = ExchangeRate::from_scaled(MAX_RATE).unwrap();
        assert_eq!(rate.total(largest, 999), Err(NumberRefusal::TooLarge));
    }

    fn rate(text: &str) -> Result<i64, CurrencyRefusal> {
        ExchangeRate::parse(text).map(ExchangeRate::scaled)
    }

    fn currency(code: &str, rate: &str) -> Currency {
        Currency {
            code: CurrencyCode::parse(code).unwrap(),
            symbol: " US$ ".to_owned(),
            symbol_first: true,
            symbol_space: false,
            rate: ExchangeRate::parse(rate).unwrap(),
            state: CurrencyState::Offered,
        }
    }

    #[test]
    fn codes_come_from_the_iso_list() {
        let code = CurrencyCode::parse(" BRL ").unwrap();
        assert_eq!(
            (code.as_str(), code.name(), code.minor_units()),
            ("BRL", "Brazilian Real", 2)
        );
        assert_eq!(code.to_string(), "BRL");
        assert_eq!(
            CurrencyCode::parse("REAL"),
            Err(CurrencyRefusal::UnknownCode {
                code: "REAL".to_owned()
            })
        );
        assert!(CurrencyCode::parse("brl").is_err());
        assert!(CurrencyCode::parse("XAU").is_err());
    }

    #[test]
    fn rates_keep_five_decimal_places() {
        assert_eq!(rate("1"), Ok(100_000));
        assert_eq!(rate("5.4321"), Ok(543_210));
        assert_eq!(rate("0,19"), Ok(19_000));
        assert_eq!(rate(".5"), Ok(50_000));
        assert_eq!(rate("7."), Ok(700_000));
        assert_eq!(rate("0.00001"), Ok(1));
        assert_eq!(rate("99999.99999"), Ok(MAX_RATE));
        assert_eq!(rate("1.000000"), Err(CurrencyRefusal::BadRate));
        assert_eq!(rate("1.2.3"), Err(CurrencyRefusal::BadRate));
        assert_eq!(rate("-1"), Err(CurrencyRefusal::BadRate));
        assert_eq!(rate("1e3"), Err(CurrencyRefusal::BadRate));
        assert_eq!(rate(""), Err(CurrencyRefusal::BadRate));
        assert_eq!(rate("."), Err(CurrencyRefusal::BadRate));
        assert_eq!(rate("0"), Err(CurrencyRefusal::RateOutOfRange));
        assert_eq!(rate("0.000"), Err(CurrencyRefusal::RateOutOfRange));
        assert_eq!(rate("100000"), Err(CurrencyRefusal::RateOutOfRange));
        assert_eq!(
            rate("999999999999999999999"),
            Err(CurrencyRefusal::RateOutOfRange)
        );
        assert_eq!(rate("000000000000000001.5"), Ok(150_000));
    }

    #[test]
    fn codes_and_rates_travel_as_text_and_integers() {
        let currency = currency("EUR", "6.1");
        let json = serde_json::to_string(&currency).unwrap();
        assert!(
            json.contains(r#""code":"EUR""#) && json.contains(r#""rate":610000"#),
            "{json}"
        );
        assert!(json.contains(r#""state":"offered""#), "{json}");
        assert_eq!(serde_json::from_str::<Currency>(&json).unwrap(), currency);
        let forged = json.replace("EUR", "XAU");
        assert!(serde_json::from_str::<Currency>(&forged).is_err());
        let zero = json.replace("610000", "0");
        assert!(serde_json::from_str::<Currency>(&zero).is_err());
    }

    #[test]
    fn rates_show_at_least_two_decimal_places() {
        let shown = |text: &str| ExchangeRate::parse(text).unwrap().to_string();
        assert_eq!(shown("1"), "1.00");
        assert_eq!(shown("5.4321"), "5.4321");
        assert_eq!(shown("0.5"), "0.50");
        assert_eq!(shown("0.00001"), "0.00001");
        assert_eq!(shown("12.30000"), "12.30");
    }

    #[test]
    fn the_active_currency_has_rate_one() {
        let checked = currency("USD", "5.43").checked().unwrap();
        assert_eq!(
            (checked.symbol.as_str(), checked.rate.scaled()),
            ("US$", 543_000)
        );
        let active = Currency {
            state: CurrencyState::Active,
            ..currency("USD", "5.43")
        };
        assert_eq!(active.checked().unwrap().rate, ExchangeRate::ONE);
    }

    #[test]
    fn states_come_from_names_and_from_koha_s_flags() {
        for state in CurrencyState::ALL {
            assert_eq!(CurrencyState::from_name(state.as_str()), Some(state));
        }
        assert_eq!(CurrencyState::from_name("Active"), None);
        assert_eq!(CurrencyState::from_koha(true, false), CurrencyState::Active);
        assert_eq!(CurrencyState::from_koha(true, true), CurrencyState::Active);
        assert_eq!(
            CurrencyState::from_koha(false, false),
            CurrencyState::Offered
        );
        assert_eq!(
            CurrencyState::from_koha(false, true),
            CurrencyState::Archived
        );
    }

    #[test]
    fn symbols_take_one_to_five_characters() {
        for (symbol, length) in [("", 0), ("   ", 0), ("ABCDEF", 6)] {
            let refused = Currency {
                symbol: symbol.to_owned(),
                ..currency("EUR", "6")
            };
            assert_eq!(
                refused.checked(),
                Err(CurrencyRefusal::SymbolLength { length })
            );
        }
        let control = Currency {
            symbol: "€\n".to_owned(),
            ..currency("EUR", "6")
        };
        assert!(control.checked().is_ok(), "trailing newline is trimmed");
        let inner = Currency {
            symbol: "€\u{7}".to_owned(),
            ..currency("EUR", "6")
        };
        assert_eq!(
            inner.checked(),
            Err(CurrencyRefusal::SymbolLength { length: 2 })
        );
        let five = Currency {
            symbol: "€€€€€".to_owned(),
            ..currency("EUR", "6")
        };
        assert_eq!(five.checked().unwrap().symbol, "€€€€€");
    }
}
