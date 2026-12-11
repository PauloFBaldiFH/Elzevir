// SPDX-License-Identifier: GPL-3.0-or-later
//! Barcode symbologies of label designs (docs/specs/catalog/labels.md, items 40 to 44):
//! Code 39 (plain, with Koha's modulo 43 check character and with Koha's modulo 10 check
//! digit), Code 128 and EAN-13, each turning an Item's barcode into bar and space widths or
//! into a refusal with its reason.

mod code128;
mod ean13;

#[cfg(test)]
mod tests;

use crate::labels::{code39, code39_value};

/// Width of the quiet zone on each side of a symbol, in modules (labels.md, item 40).
pub const QUIET_ZONE: u32 = 10;

/// A symbology a label design prints its barcode in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Symbology {
    /// Code 39 (Koha `CODE39`).
    Code39,
    /// Code 39 with a modulo 43 check character (Koha `CODE39MOD`).
    Code39Mod43,
    /// Code 39 with Koha's modulo 10 check digit (Koha `CODE39MOD10`).
    Code39Mod10,
    /// Code 128, sets B and C (not in Koha).
    Code128,
    /// EAN-13 (Koha `EAN13`).
    Ean13,
}

impl Symbology {
    /// Every symbology, in the order a form offers them.
    pub const ALL: [Self; 5] = [
        Self::Code39,
        Self::Code39Mod43,
        Self::Code39Mod10,
        Self::Code128,
        Self::Ean13,
    ];

    /// The stored code, which is Koha's `barcode_type` where Koha has the symbology.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Code39 => "CODE39",
            Self::Code39Mod43 => "CODE39MOD",
            Self::Code39Mod10 => "CODE39MOD10",
            Self::Code128 => "CODE128",
            Self::Ean13 => "EAN13",
        }
    }

    /// The symbology stored as `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|symbology| symbology.code() == code)
    }

    /// `data` in this symbology.
    ///
    /// # Errors
    ///
    /// A [`SymbolRefusal`] when `data` is empty or the symbology cannot carry it.
    pub fn encode(self, data: &str) -> Result<Symbol, SymbolRefusal> {
        if data.is_empty() {
            return Err(SymbolRefusal::Empty);
        }
        match self {
            Self::Code39 => code39_symbol(data.to_owned()),
            Self::Code39Mod43 => {
                code39_symbol(data.to_owned())?;
                code39_symbol(format!("{data}{}", mod43_check(data)))
            }
            Self::Code39Mod10 => {
                if let Some(character) = data.chars().find(|c| !c.is_ascii_digit() && *c != ' ') {
                    return Err(SymbolRefusal::Mod10Character { character });
                }
                code39_symbol(format!("{data}{}", koha_mod10_check(data)))
            }
            Self::Code128 => code128::encode(data),
            Self::Ean13 => ean13::encode(data),
        }
    }
}

/// A barcode ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Symbol {
    /// Bar and space widths in modules, bar first and alternating, start and stop
    /// characters included and quiet zones left out.
    pub widths: Vec<u8>,
    /// The human-readable text printed under the bars (Code 39 without its `*`).
    pub text: String,
}

impl Symbol {
    /// Width of the symbol in modules, quiet zones included.
    #[must_use]
    pub fn modules(&self) -> u32 {
        self.widths
            .iter()
            .map(|width| u32::from(*width))
            .sum::<u32>()
            + 2 * QUIET_ZONE
    }
}

/// Why a barcode cannot be printed in a symbology (labels.md, items 40 to 43).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SymbolRefusal {
    /// The Item has no barcode to print.
    #[error("the barcode is empty")]
    Empty,
    /// Code 39 carries digits, capital letters, space and `-.$/+%` only.
    #[error("Code 39 cannot carry {character:?}")]
    Code39Character {
        /// The first character it cannot carry.
        character: char,
    },
    /// Code 39 modulo 10 carries digits and spaces only.
    #[error("Code 39 modulo 10 carries digits only, not {character:?}")]
    Mod10Character {
        /// The first character that is not a digit or a space.
        character: char,
    },
    /// Code 128 carries printable ASCII only.
    #[error("Code 128 cannot carry {character:?}")]
    Code128Character {
        /// The first character it cannot carry.
        character: char,
    },
    /// EAN-13 takes 12 or 13 digits.
    #[error("EAN-13 takes 12 or 13 digits, not {length} characters")]
    Ean13Length {
        /// How many characters the barcode has.
        length: usize,
    },
    /// EAN-13 takes digits only.
    #[error("EAN-13 takes digits only, not {character:?}")]
    Ean13Character {
        /// The first character that is not a digit.
        character: char,
    },
    /// A 13-digit EAN whose last digit is not its check digit.
    #[error("the EAN-13 check digit should be {expected}, not {found}")]
    Ean13CheckDigit {
        /// The check digit of the first 12 digits.
        expected: u8,
        /// The last digit given.
        found: u8,
    },
}

/// `data` in Code 39, refused at the first character Code 39 does not carry.
fn code39_symbol(data: String) -> Result<Symbol, SymbolRefusal> {
    if let Some(character) = data
        .chars()
        .find(|c| *c == '*' || code39_value(*c).is_none())
    {
        return Err(SymbolRefusal::Code39Character { character });
    }
    let widths = code39(&data).ok_or(SymbolRefusal::Empty)?;
    Ok(Symbol { widths, text: data })
}

/// The Code 39 character whose value is the sum of the values of `data` modulo 43.
///
/// Koha: `Algorithm::CheckDigits::M43_001::_compute_checkdigit` (`CheckDigits('code_39')`).
fn mod43_check(data: &str) -> char {
    let sum = data
        .chars()
        .filter_map(code39_value)
        .fold(0u32, |sum, value| (sum + u32::from(value)) % 43);
    crate::labels::code39_character(u8::try_from(sum).unwrap_or(0)).unwrap_or('0')
}

/// The check digit Koha appends for Code 39 modulo 10: a Luhn sum over the digits of `data`
/// (spaces skipped) in which every doubled digit `d` adds `2d / 10 + 2d % 10` with Perl's
/// floating-point division, so a tenth of `2d` is added, and the sum is cut to a whole
/// number before taking it modulo 10. It differs from Luhn's digit for most numbers
/// (labels.md, item 41).
///
/// Koha: `Algorithm::CheckDigits::M10_002::_compute_checkdigit` (`CheckDigits('siret')`).
#[must_use]
#[expect(
    clippy::float_arithmetic,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Koha's digit comes from Perl's double-precision sum, rounding included: summed               tenths such as 1.2 + 0.6 + 0.2 fall just under 2 and the cut gives 1, so only               the same arithmetic in the same order gives Koha's digit"
)]
pub fn koha_mod10_check(data: &str) -> char {
    let digits: Vec<u32> = data.chars().filter_map(|c| c.to_digit(10)).collect();
    let mut sum = 0.0_f64;
    for (index, digit) in digits.iter().rev().enumerate() {
        if index % 2 == 0 {
            let doubled = 2 * digit;
            sum += f64::from(doubled) / 10.0 + f64::from(doubled % 10);
        } else {
            sum += f64::from(*digit);
        }
    }
    // Perl's `%` cuts a positive number to its whole part; the sum is never negative and
    // stays far below `u32::MAX` for any barcode a form accepts.
    let whole = sum.trunc() as u64;
    let check = (10 - whole % 10) % 10;
    char::from_digit(u32::try_from(check).unwrap_or(0), 10).unwrap_or('0')
}
