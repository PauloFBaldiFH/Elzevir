// SPDX-License-Identifier: GPL-3.0-or-later
//! Counting barcodes on: the barcode after another one, and the next automatic barcode
//! (docs/specs/serials/receiving.md, item 22.5; Koha: `C4::Barcodes`).

use serde::{Deserialize, Serialize};

/// Whether and how the library numbers an Item without a barcode itself (`[catalog]
/// auto_barcode`; Koha: `autoBarcode`; docs/specs/catalog/automatic-barcodes.md, item 1).
/// [`crate::barcode_format`] gives each format's barcodes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoBarcode {
    /// The Item keeps no barcode (Koha: `OFF`).
    #[default]
    Off,
    /// The Item takes the highest all-digit barcode plus one (Koha: `incremental`).
    Incremental,
    /// The year, a hyphen and a counter of at least four digits per year: `2026-0001`
    /// (Koha: `annual`).
    Annual,
    /// The home branch's barcode prefix, the year and month, and a counter of four digits
    /// per month shared by the branches: `CENTRO26120001` (Koha: `hbyymmincr`).
    BranchYearMonth,
    /// Thirteen digits, the last one the EAN-13 check digit (Koha: `EAN13`).
    Ean13,
}

impl AutoBarcode {
    /// Every format, in the order of the specification's table (item 1).
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Incremental,
        Self::Annual,
        Self::BranchYearMonth,
        Self::Ean13,
    ];

    /// Its name in `elzevir.toml`, the database and the forms.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Incremental => "incremental",
            Self::Annual => "annual",
            Self::BranchYearMonth => "branch_year_month",
            Self::Ean13 => "ean13",
        }
    }

    /// The format named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.as_str() == name)
    }
}

/// The barcode Koha starts from when it has none (Koha: `C4::Barcodes::initial`).
pub const INITIAL_BARCODE: &str = "0000001";

/// The barcode after `barcode`: its final run of ASCII digits counted up by one, keeping
/// its width and growing by a digit only past all nines (`ab0099` gives `ab0100`, `99`
/// gives `100`); what comes before the digits stays. After `0` comes
/// [`INITIAL_BARCODE`], as Koha reads `0` as no barcode (recorded on the oracle,
/// docs/specs/catalog/item-batches.md, item 35). `None` when `barcode` does not end in a
/// digit, as Koha cannot count on from it.
///
/// Koha: `C4::Barcodes::next_value`
#[must_use]
pub fn next_barcode(barcode: &str) -> Option<String> {
    // Koha checks the whole barcode for truth before counting (`unless ($max)`).
    if barcode == "0" {
        return Some(INITIAL_BARCODE.to_owned());
    }
    count_on(barcode)
}

/// `barcode`'s final run of ASCII digits counted up by one, as [`next_barcode`] counts
/// it, without Koha's check of the whole barcode: for a counter inside a longer barcode
/// (an annual barcode's `2026-0` counts on to `2026-1`). `None` when `barcode` does not
/// end in a digit.
///
/// Koha: `C4::Barcodes::next_value`, its `$incr++`
#[must_use]
pub fn count_on(barcode: &str) -> Option<String> {
    let head = barcode.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = barcode.get(head.len()..).filter(|run| !run.is_empty())?;
    let mut counted = digits.as_bytes().to_vec();
    // Perl's string increment: the last digit that is not a nine goes up, the nines after
    // it become zeros; all nines gain a leading one.
    let carried = match counted.iter().rposition(|&digit| digit != b'9') {
        Some(position) => {
            for digit in counted.iter_mut().skip(position + 1) {
                *digit = b'0';
            }
            if let Some(digit) = counted.get_mut(position) {
                *digit += 1;
            }
            false
        }
        None => true,
    };
    let mut next = String::with_capacity(barcode.len() + 1);
    next.push_str(head);
    if carried {
        next.push('1');
        next.extend(std::iter::repeat_n('0', counted.len()));
    } else {
        next.extend(counted.into_iter().map(char::from));
    }
    Some(next)
}

/// The most barcodes a run tries before it gives up (docs/specs/catalog/item-batches.md,
/// item 36). Koha keeps trying, and can loop for ever.
pub const MAX_BARCODE_TRIES: usize = 10_000;

/// The barcodes of a run of new Items: the free ones, in order, and how many taken ones
/// were passed over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BarcodeRun {
    /// The free barcodes, the first of them `start` when it is free.
    pub barcodes: Vec<String>,
    /// The barcodes passed over because an Item has them.
    pub skipped: usize,
}

/// Why a run of barcodes cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BarcodeRunRefusal {
    /// The starting barcode does not end in a digit, so it cannot be counted on (Koha:
    /// `no_next_barcode`).
    NoNumber,
    /// [`MAX_BARCODE_TRIES`] barcodes were tried before `count` free ones were found.
    TooManyTaken,
}

/// `count` free barcodes from `start` on: `start` itself, then each [`next_barcode`]
/// after the last one tried, passing over those that `taken` says an Item has (item 36).
///
/// Koha: `cataloguing/additem.pl`, "Add multiple copies" (the typed barcode is the first
/// copy's; a taken one is passed over and the count goes on from it).
///
/// # Errors
///
/// [`BarcodeRunRefusal::NoNumber`] when `start` has no final digits, even if one copy is
/// asked for, as Koha checks the next value first; [`BarcodeRunRefusal::TooManyTaken`]
/// after [`MAX_BARCODE_TRIES`] tries.
pub fn barcode_run(
    start: &str,
    count: usize,
    taken: impl Fn(&str) -> bool,
) -> Result<BarcodeRun, BarcodeRunRefusal> {
    barcode_run_by(start, count, next_barcode, taken)
}

/// `count` free barcodes from `start` on, as [`barcode_run`] gives them, with `next` the
/// barcode after each one: a format's rule (docs/specs/catalog/automatic-barcodes.md,
/// item 12).
///
/// Koha: `cataloguing/additem.pl`, "Add multiple copies", with `C4::Barcodes::next_value`
/// of the library's format.
///
/// # Errors
///
/// [`BarcodeRunRefusal::NoNumber`] when `next` cannot continue `start` or a barcode after
/// it; [`BarcodeRunRefusal::TooManyTaken`] after [`MAX_BARCODE_TRIES`] tries.
pub fn barcode_run_by(
    start: &str,
    count: usize,
    next: impl Fn(&str) -> Option<String>,
    taken: impl Fn(&str) -> bool,
) -> Result<BarcodeRun, BarcodeRunRefusal> {
    next(start).ok_or(BarcodeRunRefusal::NoNumber)?;
    let mut barcodes = Vec::with_capacity(count);
    let mut skipped = 0;
    let mut candidate = start.to_owned();
    for _ in 0..MAX_BARCODE_TRIES {
        if barcodes.len() == count {
            break;
        }
        if taken(&candidate) {
            skipped += 1;
        } else {
            barcodes.push(candidate.clone());
        }
        candidate = next(&candidate).ok_or(BarcodeRunRefusal::NoNumber)?;
    }
    if barcodes.len() < count {
        return Err(BarcodeRunRefusal::TooManyTaken);
    }
    Ok(BarcodeRun { barcodes, skipped })
}

/// Whether `barcode` is made of ASCII digits only, as the automatic count reads it.
#[must_use]
pub fn is_all_digits(barcode: &str) -> bool {
    !barcode.is_empty() && barcode.bytes().all(|byte| byte.is_ascii_digit())
}

/// The automatic barcode after `highest`, the catalog's highest all-digit barcode: its
/// number plus one, without leading zeros; `1` when there is none.
///
/// Koha: `serials-edit.pl`, `max(abs(barcode))` plus one. Koha also reads a barcode
/// with letters as its leading number; Elzevir counts only barcodes made of digits, and
/// counts past the size of a float exactly.
#[must_use]
pub fn next_automatic(highest: Option<&str>) -> String {
    let number = highest
        .filter(|barcode| is_all_digits(barcode))
        .map_or("0", |barcode| {
            let trimmed = barcode.trim_start_matches('0');
            if trimmed.is_empty() { "0" } else { trimmed }
        });
    if number == "0" {
        return "1".to_owned();
    }
    // `number` is all digits, so it ends in one.
    next_barcode(number).unwrap_or_else(|| "1".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_final_digits_count_up_keeping_their_width() {
        assert_eq!(next_barcode("ab0099").as_deref(), Some("ab0100"));
        assert_eq!(next_barcode("ab0001").as_deref(), Some("ab0002"));
        assert_eq!(next_barcode("123").as_deref(), Some("124"));
        assert_eq!(next_barcode("00").as_deref(), Some("01"));
        // Koha reads "0" as no barcode and starts from its first one.
        assert_eq!(next_barcode("0").as_deref(), Some(INITIAL_BARCODE));
        assert_eq!(count_on("0").as_deref(), Some("1"));
        assert_eq!(next_barcode("x9y19").as_deref(), Some("x9y20"));
    }

    #[test]
    fn all_nines_grow_by_a_digit() {
        assert_eq!(next_barcode("99").as_deref(), Some("100"));
        assert_eq!(next_barcode("ab999").as_deref(), Some("ab1000"));
        assert_eq!(next_barcode("9").as_deref(), Some("10"));
    }

    #[test]
    fn a_barcode_without_final_digits_has_no_next() {
        assert_eq!(next_barcode(""), None);
        assert_eq!(next_barcode("abc"), None);
        assert_eq!(next_barcode("12a"), None);
        // Only ASCII digits count, as Perl's string increment.
        assert_eq!(next_barcode("12\u{0663}"), None);
    }

    #[test]
    fn a_run_starts_at_its_barcode_and_passes_over_taken_ones() {
        // Spec edge case 13.
        let run = barcode_run("ABC0099", 3, |barcode| barcode == "ABC0100").unwrap();
        assert_eq!(run.barcodes, ["ABC0099", "ABC0101", "ABC0102"]);
        assert_eq!(run.skipped, 1);
        let run = barcode_run("ABC0099", 2, |barcode| barcode == "ABC0099").unwrap();
        assert_eq!(run.barcodes, ["ABC0100", "ABC0101"]);
        assert_eq!(run.skipped, 1);
        let run = barcode_run("X-9", 2, |_| false).unwrap();
        assert_eq!(run.barcodes, ["X-9", "X-10"]);
        assert_eq!(run.skipped, 0);
    }

    #[test]
    fn a_run_needs_a_final_number_and_free_barcodes() {
        // Spec edge case 14: refused even for one copy, as Koha checks the next value.
        assert_eq!(
            barcode_run("ABC", 1, |_| false),
            Err(BarcodeRunRefusal::NoNumber)
        );
        assert_eq!(
            barcode_run("A1", 1, |_| true),
            Err(BarcodeRunRefusal::TooManyTaken)
        );
        let free_last = barcode_run("A1", 1, |barcode| barcode != "A10000").unwrap();
        assert_eq!(free_last.barcodes, ["A10000"]);
        assert_eq!(free_last.skipped, MAX_BARCODE_TRIES - 1);
        assert_eq!(
            barcode_run("A1", 0, |_| true).unwrap().barcodes,
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_automatic_barcode_follows_the_highest_number() {
        assert_eq!(next_automatic(None), "1");
        assert_eq!(next_automatic(Some("000")), "1");
        assert_eq!(next_automatic(Some("0099")), "100");
        assert_eq!(next_automatic(Some("41")), "42");
        assert_eq!(
            next_automatic(Some("99999999999999999999")),
            "100000000000000000000"
        );
        assert_eq!(next_automatic(Some("a1")), "1");
    }

    #[test]
    fn formats_round_trip_by_name_as_serde_writes_them() {
        for format in AutoBarcode::ALL {
            assert_eq!(AutoBarcode::from_name(format.as_str()), Some(format));
            assert_eq!(
                serde_json::to_string(&format).unwrap(),
                format!("\"{}\"", format.as_str())
            );
        }
        assert_eq!(AutoBarcode::from_name("EAN13"), None);
    }

    #[test]
    fn only_digits_count_as_a_number() {
        assert!(is_all_digits("0012"));
        assert!(!is_all_digits(""));
        assert!(!is_all_digits("12a"));
    }

    proptest! {
        #[test]
        fn the_next_barcode_is_the_number_plus_one(head in "[a-z]{0,3}", number in 0u64..10_000_000) {
            for width in [1_usize, 4, 9] {
                let barcode = format!("{head}{number:0width$}");
                // Koha reads "0" as no barcode (tested above).
                if barcode == "0" {
                    continue;
                }
                let next = next_barcode(&barcode).unwrap();
                let digits = next.get(head.len()..).unwrap();
                prop_assert!(next.starts_with(&head));
                prop_assert_eq!(digits.parse::<u64>().unwrap(), number + 1);
                prop_assert_eq!(digits.len(), (barcode.len() - head.len()).max((number + 1).to_string().len()));
            }
        }
    }
}
