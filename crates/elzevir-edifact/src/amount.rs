// SPDX-License-Identifier: GPL-3.0-or-later
//! Money as the vendor writes it, in whole millionths as the order lines keep it (ADR 0045,
//! decision 7).

/// Decimal places kept.
const PLACES: usize = 6;

/// An amount of money in millionths of the currency of the message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Amount(pub i64);

impl Amount {
    /// Reads `15.99`, `15,99`, `-3` or `.5`. The standard lets both marks be used whatever the
    /// interchange says, and no mark between thousands. A seventh place rounds to the nearest,
    /// halves away from zero. `None` for anything else or too large.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        let (negative, digits) = text
            .strip_prefix('-')
            .map_or((false, text), |rest| (true, rest));
        let (whole, fraction) = digits.split_once(['.', ',']).unwrap_or((digits, ""));
        let numeric = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if whole.len() + fraction.len() == 0 || !numeric(whole) || !numeric(fraction) {
            return None;
        }
        let kept: String = (fraction.chars().chain(std::iter::repeat('0')))
            .take(PLACES)
            .collect();
        let up = fraction
            .as_bytes()
            .get(PLACES)
            .is_some_and(|digit| *digit >= b'5');
        let units: i64 = if whole.is_empty() {
            0
        } else {
            whole.parse().ok()?
        };
        let millionths = units
            .checked_mul(1_000_000)?
            .checked_add(kept.parse().ok()?)?
            .checked_add(i64::from(up))?;
        Some(Self(if negative { -millionths } else { millionths }))
    }
}

#[cfg(test)]
mod tests {
    use super::Amount;

    #[test]
    fn both_marks_are_read_and_nothing_goes_through_a_float() {
        for (text, millionths) in [
            ("15.99", 15_990_000),
            ("15,99", 15_990_000),
            ("7.4", 7_400_000),
            ("25", 25_000_000),
            (".5", 500_000),
            ("3.", 3_000_000),
            ("-3.01", -3_010_000),
            ("0.1234565", 123_457),
            ("-0.1234565", -123_457),
            ("0.12345649", 123_456),
            (" 0 ", 0),
        ] {
            assert_eq!(Amount::read(text), Some(Amount(millionths)), "{text}");
        }
    }

    #[test]
    fn what_is_no_amount_is_not_guessed() {
        for text in [
            "",
            ".",
            "-",
            "1.234,56",
            "1 000",
            "GBP 3",
            "1e3",
            "--1",
            "+1",
            "9223372036855",
        ] {
            assert_eq!(Amount::read(text), None, "{text}");
        }
    }
}
