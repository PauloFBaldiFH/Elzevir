// SPDX-License-Identifier: GPL-3.0-or-later
//! Lengths on printed sheets, kept as whole micrometres (docs/specs/catalog/labels.md, items
//! 8 and 9).

/// A length in whole micrometres, never a floating-point number (item 8). It may be negative:
/// a printer adjustment moves labels either way.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct Length(i64);

/// The most decimals a length is read with and written with: six read back to the same
/// micrometre in every [`LengthUnit`] (item 9).
pub const DECIMALS: u32 = 6;

/// The longest text read as a length, sign, separator and decimals included.
pub const MAX_TEXT: usize = 24;

/// `10^DECIMALS`, the scale of the decimal text.
const SCALE: i128 = 1_000_000;

impl Length {
    /// Zero.
    pub const ZERO: Self = Self(0);

    /// A length of `micrometres`.
    #[must_use]
    pub const fn from_micrometres(micrometres: i64) -> Self {
        Self(micrometres)
    }

    /// A length of `millimetres`.
    #[must_use]
    pub const fn from_millimetres(millimetres: i64) -> Self {
        Self(millimetres.saturating_mul(1_000))
    }

    /// The length in micrometres.
    #[must_use]
    pub const fn micrometres(self) -> i64 {
        self.0
    }

    /// The sum, `None` when it overflows.
    #[must_use]
    pub const fn checked_add(self, other: Self) -> Option<Self> {
        match self.0.checked_add(other.0) {
            Some(sum) => Some(Self(sum)),
            None => None,
        }
    }

    /// The length `times` over, `None` when it overflows.
    #[must_use]
    pub const fn checked_mul(self, times: i64) -> Option<Self> {
        match self.0.checked_mul(times) {
            Some(product) => Some(Self(product)),
            None => None,
        }
    }

    /// Reads `text` in `unit`: an optional sign, digits, and at most [`DECIMALS`] decimals after a
    /// point or a comma, rounded half away from zero to the micrometre (item 9).
    ///
    /// # Errors
    ///
    /// [`LengthError`] when the text is empty, too long, not such a number, or too large.
    pub fn parse(text: &str, unit: LengthUnit) -> Result<Self, LengthError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(LengthError::Empty);
        }
        if text.len() > MAX_TEXT {
            return Err(LengthError::TooLong);
        }
        let (negative, digits) = match text.as_bytes().first() {
            Some(b'-') => (true, text.get(1..).unwrap_or_default()),
            Some(b'+') => (false, text.get(1..).unwrap_or_default()),
            _ => (false, text),
        };
        let (whole, fraction) = match digits.find(['.', ',']) {
            Some(at) => (
                digits.get(..at).unwrap_or_default(),
                digits.get(at + 1..).unwrap_or_default(),
            ),
            None => (digits, ""),
        };
        let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
        if (whole.is_empty() && fraction.is_empty()) || !all_digits(whole) || !all_digits(fraction)
        {
            return Err(LengthError::NotANumber);
        }
        let decimals = u32::try_from(fraction.len()).map_err(|_| LengthError::TooManyDecimals)?;
        if decimals > DECIMALS {
            return Err(LengthError::TooManyDecimals);
        }
        // Both parts hold only ASCII digits and the text is at most MAX_TEXT bytes, so they
        // parse and the scaled value fits an i128.
        let whole: i128 = if whole.is_empty() {
            0
        } else {
            whole.parse().map_err(|_| LengthError::TooLarge)?
        };
        let fraction: i128 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().map_err(|_| LengthError::TooLarge)?
        };
        let scaled = whole
            .checked_mul(SCALE)
            .and_then(|w| w.checked_add(fraction * 10_i128.pow(DECIMALS - decimals)))
            .ok_or(LengthError::TooLarge)?;
        let (numerator, denominator) = unit.micrometres_per_unit();
        let micrometres = divide_rounding(
            scaled.checked_mul(numerator).ok_or(LengthError::TooLarge)?,
            denominator * SCALE,
        );
        let micrometres = i64::try_from(micrometres).map_err(|_| LengthError::TooLarge)?;
        Ok(Self(if negative { -micrometres } else { micrometres }))
    }

    /// The length written in `unit` with at most [`DECIMALS`] decimals, trailing zeros dropped,
    /// and `separator` before the decimals (item 9). [`Length::parse`] reads it back to the same
    /// micrometre.
    #[must_use]
    pub fn format(self, unit: LengthUnit, separator: char) -> String {
        let (numerator, denominator) = unit.micrometres_per_unit();
        let scaled = divide_rounding(i128::from(self.0) * denominator * SCALE, numerator);
        let sign = if scaled < 0 { "-" } else { "" };
        let magnitude = scaled.unsigned_abs();
        let whole = magnitude / SCALE.unsigned_abs();
        let fraction = magnitude % SCALE.unsigned_abs();
        if fraction == 0 {
            return format!("{sign}{whole}");
        }
        let width = usize::try_from(DECIMALS).unwrap_or(6);
        let decimals = format!("{fraction:0width$}");
        format!("{sign}{whole}{separator}{}", decimals.trim_end_matches('0'))
    }
}

/// `dividend / divisor` rounded half away from zero; `divisor` is positive.
fn divide_rounding(dividend: i128, divisor: i128) -> i128 {
    let half = divisor / 2;
    if dividend >= 0 {
        (dividend + half) / divisor
    } else {
        (dividend - half) / divisor
    }
}

/// The unit a form shows lengths in (item 9). It changes only how a length is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum LengthUnit {
    /// Millimetres.
    Millimetre,
    /// Centimetres.
    Centimetre,
    /// Inches.
    Inch,
    /// PostScript points, 1/72 inch.
    Point,
}

impl LengthUnit {
    /// Every unit, in the order forms offer them.
    pub const ALL: [Self; 4] = [Self::Millimetre, Self::Centimetre, Self::Inch, Self::Point];

    /// Micrometres in one unit, as a fraction: a point is 25,400/72 µm.
    const fn micrometres_per_unit(self) -> (i128, i128) {
        match self {
            Self::Millimetre => (1_000, 1),
            Self::Centimetre => (10_000, 1),
            Self::Inch => (25_400, 1),
            Self::Point => (25_400, 72),
        }
    }

    /// The code kept in the store.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Millimetre => "mm",
            Self::Centimetre => "cm",
            Self::Inch => "in",
            Self::Point => "pt",
        }
    }

    /// The unit a stored code names.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.code() == code)
    }
}

/// Why a text is not a length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LengthError {
    /// Nothing was typed.
    #[error("a length is required")]
    Empty,
    /// The text is longer than [`MAX_TEXT`].
    #[error("the length is too long")]
    TooLong,
    /// The text is not digits with an optional sign and decimal separator.
    #[error("not a number")]
    NotANumber,
    /// More than [`DECIMALS`] decimals.
    #[error("at most {DECIMALS} decimals")]
    TooManyDecimals,
    /// The length does not fit in micrometres.
    #[error("the length is too large")]
    TooLarge,
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn parse(text: &str, unit: LengthUnit) -> i64 {
        Length::parse(text, unit).unwrap().micrometres()
    }

    #[test]
    fn units_convert_exactly() {
        assert_eq!(parse("38.1", LengthUnit::Millimetre), 38_100);
        assert_eq!(parse("3,8", LengthUnit::Centimetre), 38_000);
        assert_eq!(parse("8.5", LengthUnit::Inch), 215_900);
        assert_eq!(parse("72", LengthUnit::Point), 25_400);
        // 1 point is 352.7777… µm, rounded half away from zero.
        assert_eq!(parse("1", LengthUnit::Point), 353);
        assert_eq!(parse("-0.0005", LengthUnit::Millimetre), -1);
        assert_eq!(parse("-0.0004", LengthUnit::Millimetre), 0);
        assert_eq!(parse(" +.5 ", LengthUnit::Millimetre), 500);
        assert_eq!(parse("2.", LengthUnit::Millimetre), 2_000);
    }

    #[test]
    fn what_is_not_a_length_is_refused() {
        let refused = |text| Length::parse(text, LengthUnit::Millimetre).unwrap_err();
        assert_eq!(refused(""), LengthError::Empty);
        assert_eq!(refused("  "), LengthError::Empty);
        assert_eq!(refused("1.2.3"), LengthError::NotANumber);
        assert_eq!(refused("1,2.3"), LengthError::NotANumber);
        assert_eq!(refused("12mm"), LengthError::NotANumber);
        assert_eq!(refused("."), LengthError::NotANumber);
        assert_eq!(refused("-"), LengthError::NotANumber);
        assert_eq!(refused("1e3"), LengthError::NotANumber);
        assert_eq!(refused("0.1234567"), LengthError::TooManyDecimals);
        assert_eq!(refused("1234567890123456789012345"), LengthError::TooLong);
        assert_eq!(refused("99999999999999999999"), LengthError::TooLarge);
    }

    #[test]
    fn lengths_are_written_without_trailing_zeros() {
        let mm = |um| Length::from_micrometres(um).format(LengthUnit::Millimetre, '.');
        assert_eq!(mm(38_100), "38.1");
        assert_eq!(mm(210_000), "210");
        assert_eq!(mm(-1), "-0.001");
        assert_eq!(mm(0), "0");
        let cm = Length::from_micrometres(38_000).format(LengthUnit::Centimetre, ',');
        assert_eq!(cm, "3,8");
        let pt = Length::from_micrometres(353).format(LengthUnit::Point, '.');
        assert_eq!(pt, "1.00063");
    }

    #[test]
    fn units_have_stored_codes() {
        for unit in LengthUnit::ALL {
            assert_eq!(LengthUnit::from_code(unit.code()), Some(unit));
        }
        assert_eq!(LengthUnit::from_code("agate"), None);
    }

    proptest! {
        /// Item 9: opening and saving a form never moves a length.
        #[test]
        fn a_written_length_reads_back_the_same(micrometres in -2_000_000_000_i64..2_000_000_000) {
            let length = Length::from_micrometres(micrometres);
            for unit in LengthUnit::ALL {
                for separator in ['.', ','] {
                    let text = length.format(unit, separator);
                    prop_assert_eq!(Length::parse(&text, unit), Ok(length), "{}", text);
                }
            }
        }
    }
}
