// SPDX-License-Identifier: GPL-3.0-or-later
//! The automatic barcode formats (docs/specs/catalog/automatic-barcodes.md): the barcode a
//! format gives an Item saved without one (items 3 to 7), and the barcode after a typed one
//! in a run of copies (item 12). The store reads the candidate barcodes; the rules are here.

use std::cmp::Ordering;

use jiff::civil::Date;

use crate::barcode::{AutoBarcode, count_on, is_all_digits, next_automatic, next_barcode};
use crate::symbology::ean13_check_digit;

/// A branch's barcode prefix, the start of its barcodes in the branch format: 1 to
/// [`BarcodePrefix::MAX_CHARS`] ASCII letters or digits (item 6).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BarcodePrefix(String);

/// Why a text is not a barcode prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarcodePrefixProblem {
    /// Nothing but spaces.
    Empty,
    /// More than [`BarcodePrefix::MAX_CHARS`] characters.
    TooLong,
    /// A character that is not an ASCII letter or digit.
    Character {
        /// The first such character.
        character: char,
    },
}

impl BarcodePrefix {
    /// The most characters of a prefix (item 6).
    pub const MAX_CHARS: usize = 10;

    /// `text` as a prefix, its spaces at the ends trimmed.
    ///
    /// # Errors
    ///
    /// The [`BarcodePrefixProblem`] that keeps it from being one.
    pub fn parse(text: &str) -> Result<Self, BarcodePrefixProblem> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(BarcodePrefixProblem::Empty);
        }
        if let Some(character) = trimmed.chars().find(|c| !c.is_ascii_alphanumeric()) {
            return Err(BarcodePrefixProblem::Character { character });
        }
        if trimmed.len() > Self::MAX_CHARS {
            return Err(BarcodePrefixProblem::TooLong);
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// The prefix as typed.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why a format gives no automatic barcode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutomaticRefusal {
    /// The branch format, for a home branch without a barcode prefix (item 6).
    NoPrefix,
    /// EAN-13 past `999999999999`, which has no next barcode (item 7).
    Exhausted,
    /// Every barcode tried after the format's next one was taken, up to
    /// [`crate::barcode::MAX_BARCODE_TRIES`] (item 9).
    AllTaken,
}

/// The barcode `format` gives an Item saved without one on `today` (the library's date),
/// for a home branch with `prefix`, reading `candidates`: barcodes Items have. Each format
/// reads only the candidates its rule counts, so the store may pass more. `None` when the
/// format is [`AutoBarcode::Off`].
///
/// # Errors
///
/// [`AutomaticRefusal::NoPrefix`] for the branch format without a prefix,
/// [`AutomaticRefusal::Exhausted`] for EAN-13 past its last barcode.
pub fn next_automatic_barcode<'a>(
    format: AutoBarcode,
    today: Date,
    prefix: Option<&BarcodePrefix>,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Result<Option<String>, AutomaticRefusal> {
    match format {
        AutoBarcode::Off => Ok(None),
        AutoBarcode::Incremental => Ok(Some(next_incremental(candidates))),
        AutoBarcode::Annual => Ok(Some(next_annual(today, candidates))),
        AutoBarcode::BranchYearMonth => {
            let prefix = prefix.ok_or(AutomaticRefusal::NoPrefix)?;
            Ok(Some(next_branch_year_month(prefix, today, candidates)))
        }
        AutoBarcode::Ean13 => next_ean13(candidates)
            .map(Some)
            .ok_or(AutomaticRefusal::Exhausted),
    }
}

/// The incremental barcode (item 3): the highest barcode made of digits only, plus one.
///
/// Koha: `C4::Barcodes::ValueBuilder::incremental::get_barcode`
#[must_use]
pub fn next_incremental<'a>(candidates: impl IntoIterator<Item = &'a str>) -> String {
    let highest = candidates
        .into_iter()
        .filter(|barcode| is_all_digits(barcode))
        .max_by(|left, right| compare_numbers(left, right));
    next_automatic(highest)
}

/// The annual barcode for `today`'s year (item 4): the highest number after the last hyphen
/// of the barcodes that start with the year and a hyphen, plus one, at least four digits.
///
/// Koha: `C4::Barcodes::ValueBuilder::annual::get_barcode`
#[must_use]
pub fn next_annual<'a>(today: Date, candidates: impl IntoIterator<Item = &'a str>) -> String {
    let head = format!("{:04}-", today.year());
    let highest = candidates
        .into_iter()
        .filter_map(|barcode| barcode.strip_prefix(head.as_str()))
        .filter_map(|rest| rest.rsplit('-').next())
        .filter(|number| is_all_digits(number))
        .max_by(|left, right| compare_numbers(left, right));
    format!("{head}{:0>4}", next_automatic(highest))
}

/// The year and month of the branch format: `2612` for December 2026.
#[must_use]
pub fn year_month(date: Date) -> String {
    format!("{:02}{:02}", date.year().rem_euclid(100), date.month())
}

/// The branch format's barcode (items 5 and 6): `prefix`, the year and month, and the
/// highest counter of the month plus one, starting again after `9999`.
///
/// Koha: `C4::Barcodes::ValueBuilder::hbyymmincr::get_barcode`, with the home branch code
/// put before it as `cataloguing/value_builder/barcode.pl` does.
#[must_use]
pub fn next_branch_year_month<'a>(
    prefix: &BarcodePrefix,
    today: Date,
    candidates: impl IntoIterator<Item = &'a str>,
) -> String {
    let month = year_month(today);
    let highest = candidates
        .into_iter()
        .filter(|barcode| has_year_month(barcode, &month))
        .map(last_four)
        .max()
        .unwrap_or(0);
    // Koha: "this sequence only allows for cataloging 9999 items per month".
    let counter = if highest == 9999 { 1 } else { highest + 1 };
    format!("{}{month}{counter:04}", prefix.as_str())
}

/// Whether `barcode` has `month` after at least one leading ASCII letter, digit or hyphen
/// (Koha: `REGEXP '^[-a-zA-Z0-9]{1,}2612'`).
fn has_year_month(barcode: &str, month: &str) -> bool {
    let lead = barcode
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        .count();
    (1..=lead).any(|start| {
        barcode
            .get(start..)
            .is_some_and(|rest| rest.starts_with(month))
    })
}

/// The number of `barcode`'s last four characters, or 0 when they are not all digits
/// (Koha casts them, so `12AB` counts as 12 there: item 5).
fn last_four(barcode: &str) -> u16 {
    let start = barcode
        .char_indices()
        .rev()
        .nth(3)
        .map_or(0, |(index, _)| index);
    barcode
        .get(start..)
        .filter(|tail| is_all_digits(tail))
        .and_then(|tail| tail.parse().ok())
        .unwrap_or(0)
}

/// The EAN-13 barcode (item 7): the highest valid EAN-13 barcode's first 12 digits plus
/// one, with its check digit; `0000000000017` when there is none. `None` past
/// `999999999999`.
///
/// Koha: `incrementEAN13` in `cataloguing/value_builder/barcode.pl`, over
/// `C4::Barcodes::ValueBuilder::EAN13::get_barcode`
#[must_use]
pub fn next_ean13<'a>(candidates: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let highest = candidates
        .into_iter()
        .filter(|barcode| is_ean13(barcode))
        .max()
        .and_then(|barcode| barcode.get(..12))
        .map_or(Some(0), |body| body.parse::<u64>().ok())?;
    let body = highest + 1;
    (body <= 999_999_999_999).then(|| with_check_digit(&format!("{body:012}")))
}

/// Whether `barcode` is 13 digits whose last one is the EAN-13 check digit of the others.
#[must_use]
pub fn is_ean13(barcode: &str) -> bool {
    barcode.len() == 13
        && is_all_digits(barcode)
        && barcode
            .get(..12)
            .is_some_and(|body| with_check_digit(body) == barcode)
}

/// `body`, 12 digits, followed by its EAN-13 check digit.
fn with_check_digit(body: &str) -> String {
    let digits: Vec<u8> = body.bytes().map(|byte| byte - b'0').collect();
    format!("{body}{}", ean13_check_digit(&digits))
}

/// The barcode after `barcode` in a run of copies made on `today`, by `format`'s rule
/// (item 12), with `prefix` the new copies' home branch prefix for the branch format.
/// After `0` comes the format's first barcode, as Koha reads `0` as no barcode. `None`
/// when the format cannot continue `barcode`.
///
/// Koha: `C4::Barcodes::next_value` with a barcode, as `C4::Barcodes::annual`,
/// `C4::Barcodes::hbyymmincr` and `C4::Barcodes::EAN13` parse it, and their `initial`
/// for `0`; the home branch code is put before the branch format's copies by
/// `cataloguing/additem.pl`.
#[must_use]
pub fn next_in_format(
    format: AutoBarcode,
    barcode: &str,
    today: Date,
    prefix: Option<&BarcodePrefix>,
) -> Option<String> {
    let prefix = prefix.map_or("", BarcodePrefix::as_str);
    // Koha checks the whole barcode for truth before parsing it (`unless ($max)`); the
    // initial values were recorded on the oracle (item-batches.md, item 35).
    let first = barcode == "0";
    match format {
        AutoBarcode::Off | AutoBarcode::Incremental => next_barcode(barcode),
        AutoBarcode::Annual if first => Some(format!("{:04}-0001", today.year())),
        AutoBarcode::Annual => next_annual_copy(barcode),
        AutoBarcode::BranchYearMonth if first => Some(format!("{prefix}{}0001", year_month(today))),
        AutoBarcode::BranchYearMonth => next_branch_copy(barcode, prefix),
        AutoBarcode::Ean13 => next_ean13_copy(barcode),
    }
}

/// The copy after an annual barcode: four digits and a hyphen, then the counter that goes
/// on; what stood before the four digits is dropped (Koha: `(\d{4}-)(\d+)$`).
fn next_annual_copy(barcode: &str) -> Option<String> {
    let (before, counter) = barcode.rsplit_once('-')?;
    let year = before.get(before.len().checked_sub(4)?..)?;
    if !is_all_digits(year) || !is_all_digits(counter) {
        return None;
    }
    Some(format!("{year}-{}", count_on(counter)?))
}

/// The copy after a branch format barcode: its final run of at least five digits keeps its
/// first four, the rest counts on, and `prefix` replaces what stood before (Koha:
/// `(\d{4})(\d+)$` with an empty branch, then the home branch code put before it).
fn next_branch_copy(barcode: &str, prefix: &str) -> Option<String> {
    let run = final_digits(barcode);
    if run.len() < 5 {
        return None;
    }
    let (month, counter) = run.split_at(4);
    Some(format!("{prefix}{month}{}", count_on(counter)?))
}

/// The copy after an EAN-13 barcode: its first 12 digits plus one, with their check digit.
/// A barcode that is not a valid EAN-13, or the last one, has none here; how Koha counts on
/// from those is settled by the proof (item 12).
fn next_ean13_copy(barcode: &str) -> Option<String> {
    if !is_ean13(barcode) {
        return None;
    }
    let body = count_on(barcode.get(..12)?)?;
    (body.len() == 12).then(|| with_check_digit(&body))
}

/// The final run of ASCII digits of `barcode`, empty when it ends otherwise.
fn final_digits(barcode: &str) -> &str {
    let head = barcode.trim_end_matches(|c: char| c.is_ascii_digit());
    barcode.get(head.len()..).unwrap_or_default()
}

/// Two runs of digits compared as numbers, of any length.
fn compare_numbers(left: &str, right: &str) -> Ordering {
    let left = left.trim_start_matches('0');
    let right = right.trim_start_matches('0');
    left.len().cmp(&right.len()).then_with(|| left.cmp(right))
}

#[cfg(test)]
mod tests;
