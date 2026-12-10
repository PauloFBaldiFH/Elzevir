// SPDX-License-Identifier: GPL-3.0-or-later
//! Counting barcodes on: the barcode after another one, and the next automatic barcode
//! (docs/specs/serials/receiving.md, item 22.5; Koha: `C4::Barcodes`).

use serde::{Deserialize, Serialize};

/// Whether the library numbers an Item without a barcode itself (`[catalog]
/// auto_barcode`; Koha: `autoBarcode`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoBarcode {
    /// The Item keeps no barcode (Koha: `OFF`).
    #[default]
    Off,
    /// The Item takes the highest all-digit barcode plus one (Koha: `incremental`).
    Incremental,
}

/// The barcode after `barcode`: its final run of ASCII digits counted up by one, keeping
/// its width and growing by a digit only past all nines (`ab0099` gives `ab0100`, `99`
/// gives `100`); what comes before the digits stays. `None` when `barcode` does not end
/// in a digit, as Koha cannot count on from it.
///
/// Koha: `C4::Barcodes::next_value`
#[must_use]
pub fn next_barcode(barcode: &str) -> Option<String> {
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
        assert_eq!(next_barcode("0").as_deref(), Some("1"));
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
                let next = next_barcode(&barcode).unwrap();
                let digits = next.get(head.len()..).unwrap();
                prop_assert!(next.starts_with(&head));
                prop_assert_eq!(digits.parse::<u64>().unwrap(), number + 1);
                prop_assert_eq!(digits.len(), (barcode.len() - head.len()).max((number + 1).to_string().len()));
            }
        }
    }
}
