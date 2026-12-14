// SPDX-License-Identifier: GPL-3.0-or-later
//! Barcode ranges (docs/specs/catalog/labels.md, items 71 and 72): numbers that need no
//! Item, printed as barcode-only labels for books not catalogued yet.
//!
//! Koha: `labels/label-edit-range.pl`, and the `from`, `to` and `barcode_length` branch of
//! `labels/label-print.pl` and `labels/label-create-pdf.pl`.

use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_domain::label_design::{Arrangement, Design, LabelValues, Part};

use crate::item_copies::{CopiesFormat, CopiesRefusal, FreeBarcodesError, free_run};
use crate::items::ItemGridSource;
use crate::label_batches::MAX_ENTRIES;

/// The most numbers one range prints, the limit of one print (item 63).
pub const MAX_RANGE: usize = MAX_ENTRIES;

/// The most digits of a number typed in a range, so every number fits in 64 bits.
pub const MAX_RANGE_DIGITS: usize = 18;

/// Why a range is refused (item 71).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RangeRefusal {
    /// A number is empty or has something other than digits.
    #[error("a number of the range is not made of digits")]
    NotDigits,
    /// A number has more than [`MAX_RANGE_DIGITS`] digits.
    #[error("a number of the range has more than {MAX_RANGE_DIGITS} digits")]
    TooLong,
    /// *From* comes after *to*.
    #[error("the range starts after it ends")]
    FromAfterTo,
    /// A number starts with a zero and the two have different lengths, which Koha's form
    /// refuses.
    #[error("numbers with leading zeros must have the same length")]
    Lengths,
    /// More numbers than [`MAX_RANGE`].
    #[error("the range has {count} numbers, more than {MAX_RANGE}")]
    TooMany {
        /// How many numbers the range holds.
        count: u64,
    },
    /// The count of next free barcodes is not a number from 1 to [`MAX_RANGE`].
    #[error("between 1 and {MAX_RANGE} barcodes")]
    BadCount,
    /// The library's automatic format is `off`, so there is no next barcode.
    #[error("the library numbers no barcode automatically")]
    Off,
    /// The branch format and a branch without a barcode prefix.
    #[error("the branch has no barcode prefix")]
    NoPrefix,
    /// The format cannot count on, or too many barcodes in a row are taken.
    #[error("the next barcodes cannot be counted")]
    NoRun,
}

/// The numbers from `from` to `to` (item 71.1), each written with leading zeros up to the
/// length of `from` as typed, as Koha pads them.
///
/// Koha: `label-create-pdf.pl`, `'0' x ($barcode_length - length($i))`, with the length of
/// the typed `from` (`label-print.pl`), and the form's rule that numbers starting with a
/// zero have the same length (`label-edit-range.tt`).
///
/// # Errors
/// [`RangeRefusal`] for a number that is not made of digits or is too long, *from* after
/// *to*, different lengths with a leading zero, or more than [`MAX_RANGE`] numbers.
pub fn numbers_between(from: &str, to: &str) -> Result<Vec<String>, RangeRefusal> {
    let (from, to) = (from.trim(), to.trim());
    let first = number_of(from)?;
    let last = number_of(to)?;
    if (from.starts_with('0') || to.starts_with('0')) && from.len() != to.len() {
        return Err(RangeRefusal::Lengths);
    }
    if first > last {
        return Err(RangeRefusal::FromAfterTo);
    }
    let count = last - first + 1;
    if count > MAX_RANGE as u64 {
        return Err(RangeRefusal::TooMany { count });
    }
    let width = from.len();
    Ok((first..=last)
        .map(|number| format!("{number:0width$}"))
        .collect())
}

/// The value of a typed number.
fn number_of(text: &str) -> Result<u64, RangeRefusal> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(RangeRefusal::NotDigits);
    }
    if text.len() > MAX_RANGE_DIGITS {
        return Err(RangeRefusal::TooLong);
    }
    text.parse().map_err(|_| RangeRefusal::TooLong)
}

/// The count of next free barcodes as typed (item 71.2).
///
/// # Errors
/// [`RangeRefusal::BadCount`] for anything but a number from 1 to [`MAX_RANGE`].
pub fn range_count(text: &str) -> Result<usize, RangeRefusal> {
    match text.trim().parse::<usize>() {
        Ok(count) if (1..=MAX_RANGE).contains(&count) => Ok(count),
        _ => Err(RangeRefusal::BadCount),
    }
}

/// `count` free barcodes by `rule` from `first`, the barcode the library's format gives
/// next (item 71.2), passing over every barcode an Item holds.
///
/// # Errors
/// [`FreeBarcodesError::Refused`] when the run cannot be made, or
/// [`FreeBarcodesError::Read`] when storage fails.
pub fn next_free_barcodes(
    source: &dyn ItemGridSource,
    first: &str,
    count: usize,
    rule: &CopiesFormat,
) -> Result<Vec<String>, FreeBarcodesError> {
    if count == 0 || count > MAX_RANGE {
        return Err(CopiesRefusal::BadCount.into());
    }
    free_run(source, first, count, rule).map(|run| run.barcodes)
}

/// The range refusal of a refused run of next free barcodes.
#[must_use]
pub const fn run_refusal(refusal: CopiesRefusal) -> RangeRefusal {
    match refusal {
        CopiesRefusal::BadCount => RangeRefusal::BadCount,
        CopiesRefusal::NoPrefix => RangeRefusal::NoPrefix,
        CopiesRefusal::BadStart | CopiesRefusal::Run(_) => RangeRefusal::NoRun,
    }
}

/// The range refusal of a format that gives no next barcode.
#[must_use]
pub const fn automatic_refusal(refusal: AutomaticRefusal) -> RangeRefusal {
    match refusal {
        AutomaticRefusal::NoPrefix => RangeRefusal::NoPrefix,
        AutomaticRefusal::Exhausted | AutomaticRefusal::AllTaken => RangeRefusal::NoRun,
    }
}

/// What each number of a range prints: its barcode and nothing else (item 72).
#[must_use]
pub fn range_values(numbers: &[String]) -> Vec<LabelValues> {
    numbers
        .iter()
        .map(|number| LabelValues(vec![(Part::Barcode, number.clone())]))
        .collect()
}

/// `design` as a range prints it: barcode only, with its symbology and barcode size
/// (item 72).
#[must_use]
pub fn range_design(design: &Design) -> Design {
    Design {
        arrangement: Arrangement::BarcodeOnly,
        ..design.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_the_width_of_from_as_typed() {
        assert_eq!(
            numbers_between("0001", "0003").unwrap(),
            ["0001", "0002", "0003"]
        );
        assert_eq!(
            numbers_between("98", "102").unwrap(),
            ["98", "99", "100", "101", "102"]
        );
        assert_eq!(numbers_between(" 7 ", "7").unwrap(), ["7"]);
        assert_eq!(numbers_between("0", "0").unwrap(), ["0"]);
    }

    #[test]
    fn a_range_is_refused_with_its_reason() {
        assert_eq!(numbers_between("", "5"), Err(RangeRefusal::NotDigits));
        assert_eq!(numbers_between("1a", "5"), Err(RangeRefusal::NotDigits));
        assert_eq!(numbers_between("-1", "5"), Err(RangeRefusal::NotDigits));
        assert_eq!(numbers_between("9", "5"), Err(RangeRefusal::FromAfterTo));
        assert_eq!(numbers_between("01", "100"), Err(RangeRefusal::Lengths));
        assert_eq!(numbers_between("10", "0100"), Err(RangeRefusal::Lengths));
        assert_eq!(
            numbers_between("1234567890123456789", "1234567890123456789"),
            Err(RangeRefusal::TooLong)
        );
        assert_eq!(
            numbers_between("1", "5001"),
            Err(RangeRefusal::TooMany { count: 5_001 })
        );
        assert_eq!(numbers_between("1", "5000").unwrap().len(), 5_000);
        assert_eq!(
            numbers_between("999999999999999998", "999999999999999999").unwrap(),
            ["999999999999999998", "999999999999999999"]
        );
    }

    #[test]
    fn the_count_is_a_number_up_to_one_print() {
        assert_eq!(range_count(" 20 "), Ok(20));
        assert_eq!(range_count("0"), Err(RangeRefusal::BadCount));
        assert_eq!(range_count("5001"), Err(RangeRefusal::BadCount));
        assert_eq!(range_count("dez"), Err(RangeRefusal::BadCount));
    }

    #[test]
    fn a_range_prints_barcodes_only() {
        let values = range_values(&["0007".to_owned()]);
        assert_eq!(values[0].value(&Part::Barcode).as_deref(), Some("0007"));
        assert_eq!(values[0].value(&Part::Title), None);
    }
}
