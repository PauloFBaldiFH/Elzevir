// SPDX-License-Identifier: GPL-3.0-or-later
//! The volume and the chronology of each Item in its call number (call-number.md, sections
//! 31 and 32): what is saved with the Item, what the text says by itself, and one volume for
//! each row of a set.

/// The parts of a call number that belong to one Item. An empty one leaves nothing behind.
#[derive(Clone, Copy, Debug, Default)]
pub struct ItemParts<'a> {
    /// Copy number.
    pub copy: &'a str,
    /// Inventory number.
    pub inventory: &'a str,
    /// Volume, or the number of an issue.
    pub volume: &'a str,
    /// Date of an issue, as recorded.
    pub chronology: &'a str,
}

/// The volume and the chronology saved with an Item, either of them maybe empty.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SavedVolume {
    /// The enumeration, or else the designation as written.
    pub volume: String,
    /// The date of the issue, unless the volume says it already.
    pub chronology: String,
}

impl SavedVolume {
    /// Reads what an Item has: its enumeration, its chronology and its designation as
    /// written, such as `n. 5 (jan. 2020)`, which often holds both.
    #[must_use]
    pub fn new(
        enumeration: Option<&str>,
        chronology: Option<&str>,
        designation: Option<&str>,
    ) -> Self {
        let text = |value: Option<&str>| value.map(str::trim).unwrap_or_default().to_owned();
        let mut volume = text(enumeration);
        if volume.is_empty() {
            volume = text(designation);
        }
        let mut chronology = text(chronology);
        if volume.contains(&chronology) {
            chronology.clear();
        }
        Self { volume, chronology }
    }
}

/// Whether `text` already says what it numbers: a word before a number, or one that ends in
/// a full stop, as `v. 2`, `vol 2`, `n. 5 (jan. 2020)` or `t. II`. `2`, `1-3`, `II` and `A`
/// do not, so the layout's own `v. ` goes before them.
pub(super) fn says_what_it_numbers(text: &str) -> bool {
    let text = text.trim();
    let rest = text.trim_start_matches(char::is_alphabetic);
    if rest.len() == text.len() {
        return false;
    }
    rest.starts_with('.')
        || rest
            .trim_start()
            .starts_with(|next: char| next.is_ascii_digit())
}

const ROMAN: [(u16, &str); 13] = [
    (1000, "M"),
    (900, "CM"),
    (500, "D"),
    (400, "CD"),
    (100, "C"),
    (90, "XC"),
    (50, "L"),
    (40, "XL"),
    (10, "X"),
    (9, "IX"),
    (5, "V"),
    (4, "IV"),
    (1, "I"),
];

fn roman(mut number: u16) -> String {
    let mut written = String::new();
    for (value, letters) in ROMAN {
        while number >= value {
            written.push_str(letters);
            number -= value;
        }
    }
    written
}

/// The number a Roman numeral says, in capitals and in its usual form. `C`, `D`, `L` and `M`
/// alone are more often lettered parts than the volumes 100, 500, 50 and 1000.
fn from_roman(text: &str) -> Option<u16> {
    if text.is_empty() || matches!(text, "C" | "D" | "L" | "M") {
        return None;
    }
    let mut number: u16 = 0;
    let mut rest = text;
    for (value, letters) in ROMAN {
        while let Some(after) = rest.strip_prefix(letters) {
            number = number.checked_add(value)?;
            rest = after;
        }
    }
    (rest.is_empty() && number < 4000 && roman(number) == text).then_some(number)
}

/// The volumes of `rows` rows, one each, from `first` on: `1`, `01` or `I`. Nothing when
/// `first` is not a number to count from, such as `1-3`, `A` or `v. 1`.
#[must_use]
pub fn count_volumes(first: &str, rows: usize) -> Option<Vec<String>> {
    let first = first.trim();
    let step = |row| u16::try_from(row).ok();
    if let Some(start) = from_roman(first) {
        return (0..rows)
            .map(|row| start.checked_add(step(row)?).filter(|n| *n < 4000))
            .map(|number| number.map(roman))
            .collect();
    }
    let digits = first.len();
    if !(1..=4).contains(&digits) || !first.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let start: u16 = first.parse().ok()?;
    (0..rows)
        .map(|row| Some(format!("{:0digits$}", start.checked_add(step(row)?)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_before_the_number_says_what_it_numbers() {
        for text in [
            "v. 2",
            "V.2",
            "vol 2",
            "v2",
            " n. 5 (jan. 2020)",
            "t. II",
            "Suplemento 1",
            "índice 3",
        ] {
            assert!(says_what_it_numbers(text), "{text}");
        }
        for text in ["", "2", "1-3", "II", "A", "2 A", "2. ed.", "índice", "(2)"] {
            assert!(!says_what_it_numbers(text), "{text}");
        }
    }

    #[test]
    fn a_saved_date_is_not_said_twice() {
        let read = |parts: [&str; 3]| {
            let [enumeration, chronology, designation] =
                parts.map(|part| (!part.is_empty()).then_some(part));
            let SavedVolume { volume, chronology } =
                SavedVolume::new(enumeration, chronology, designation);
            [volume, chronology]
        };
        assert_eq!(read(["12", " 1998 ", "v. 12"]), ["12", "1998"]);
        assert_eq!(read(["", "jan. 2020", "n. 5"]), ["n. 5", "jan. 2020"]);
        assert_eq!(
            read(["", "jan. 2020", "n. 5 (jan. 2020)"]),
            ["n. 5 (jan. 2020)", ""]
        );
        assert_eq!(read([" ", "1998", ""]), ["", "1998"]);
        assert_eq!(read(["", "", ""]), ["", ""]);
    }

    #[test]
    fn a_set_counts_one_volume_for_each_row() {
        let counted = |first, rows| count_volumes(first, rows).unwrap();
        assert_eq!(counted("1", 3), ["1", "2", "3"]);
        assert_eq!(counted(" 9 ", 3), ["9", "10", "11"]);
        assert_eq!(counted("08", 3), ["08", "09", "10"]);
        assert_eq!(counted("III", 3), ["III", "IV", "V"]);
        assert_eq!(counted("XXXVIII", 3), ["XXXVIII", "XXXIX", "XL"]);
        assert_eq!(counted("0", 1), ["0"]);
        assert_eq!(counted("1", 0), [""; 0]);
        // Nothing is guessed from a range, a letter, a word or a numeral out of form.
        for first in [
            "", "1-3", "A", "C", "v. 1", "1a", "IIII", "IM", "ii", "10000", "-1", "½",
        ] {
            assert_eq!(count_volumes(first, 2), None, "{first}");
        }
        assert_eq!(count_volumes("MMMCMXCIX", 2), None);
    }

    #[test]
    fn every_roman_numeral_reads_back() {
        for number in (1..4000).filter(|n| ![50, 100, 500, 1000].contains(n)) {
            assert_eq!(from_roman(&roman(number)), Some(number));
        }
    }
}
