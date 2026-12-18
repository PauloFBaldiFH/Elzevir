// SPDX-License-Identifier: GPL-3.0-or-later
//! OCLC number spellings for the OCLC hypothesis (roadmap step 4o,
//! definition `identifiers-8`). An OCLC number has no check digit, so the
//! detector reads its shape; the destination stores any value.

/// Longer cells are never OCLC spellings; the bound keeps the copy small.
const MAX_SPELLING_BYTES: usize = 64;

/// The prefix MARC `035` gives an OCLC number. No other scheme writes it.
const PREFIX: &str = "(ocolc)";

/// A cell that reads as an OCLC number.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Reading {
    /// The digits without leading zeros.
    pub key: String,
    /// Written after the `(OCoLC)` prefix.
    pub prefixed: bool,
}

/// Read a cell as one to twelve digits, optionally after `(OCoLC)` and then
/// one of the record-number prefixes `ocm`, `ocn` or `on`, in any case and
/// with blanks between the parts.
pub(super) fn read(text: &str) -> Option<Reading> {
    if text.len() > MAX_SPELLING_BYTES || !text.is_ascii() {
        return None;
    }
    let lower = text.trim().to_ascii_lowercase();
    let (rest, prefixed) = match lower.strip_prefix(PREFIX) {
        Some(rest) => (rest.trim_start(), true),
        None => (lower.as_str(), false),
    };
    let digits = ["ocm", "ocn", "on"]
        .into_iter()
        .find_map(|record| rest.strip_prefix(record))
        .unwrap_or(rest)
        .trim_start();
    if digits.is_empty() || digits.len() > 12 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let key = digits.trim_start_matches('0');
    Some(Reading {
        key: if key.is_empty() { "0" } else { key }.to_owned(),
        prefixed,
    })
}

/// A label names OCLC when, trimmed, in lower case and without spaces,
/// hyphens, underscores and dots, it is `oclc`, `oclcnumber`, `oclcno`,
/// `ocolc` or `numerooclc` (also with `ú`). It is read here and not through
/// the thesaurus, so the thesaurus version stays the same.
pub(super) fn names(label: &str) -> bool {
    let compact: String = label
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .flat_map(char::to_lowercase)
        .collect();
    matches!(
        compact.as_str(),
        "oclc" | "oclcnumber" | "oclcno" | "ocolc" | "numerooclc" | "númerooclc"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(key: &str, prefixed: bool) -> Reading {
        Reading {
            key: key.to_owned(),
            prefixed,
        }
    }

    #[test]
    fn numbers_read_with_or_without_their_prefixes() {
        assert_eq!(read("(OCoLC)12345678"), Some(reading("12345678", true)));
        assert_eq!(read(" (ocolc) ocm00012345 "), Some(reading("12345", true)));
        assert_eq!(
            read("(OCoLC)on1234567890"),
            Some(reading("1234567890", true))
        );
        assert_eq!(read("ocn123456789"), Some(reading("123456789", false)));
        assert_eq!(read("45678"), Some(reading("45678", false)));
        assert_eq!(read("000"), Some(reading("0", false)));
    }

    #[test]
    fn other_shapes_are_not_oclc_numbers() {
        for other in [
            "",
            "(OCoLC)",
            "(BR-PaBPM)123",
            "(OCoLC)12-34",
            "ocx123",
            "1234567890123",
            "12a",
            "978-0-306-40615-7",
            "(OCoLC)número",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
        assert_eq!(read(&"1".repeat(65)), None);
    }

    #[test]
    fn only_the_scheme_names_are_headings() {
        for label in [
            "OCLC",
            " oclc ",
            "OCLC number",
            "OCLC No.",
            "OCoLC",
            "Número OCLC",
            "numero_oclc",
        ] {
            assert!(names(label), "{label}");
        }
        for label in ["OCLC 2", "oclcs", "control number", "035", "worldcat", ""] {
            assert!(!names(label), "{label}");
        }
    }
}
