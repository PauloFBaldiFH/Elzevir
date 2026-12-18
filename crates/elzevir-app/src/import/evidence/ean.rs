// SPDX-License-Identifier: GPL-3.0-or-later
//! EAN-13 spellings for the EAN hypothesis (roadmap step 4o, definition
//! `identifiers-7`). The detector checks values to weigh the column; the
//! destination stores any value.
use elzevir_domain::catalog::isbn_check_digit;

/// Longer cells are never EAN spellings; the bound keeps the copy small.
const MAX_SPELLING_BYTES: usize = 64;

/// What a whole trimmed cell says about EAN-13.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reading {
    /// A valid number as its 13 digits.
    Valid(String),
    /// Thirteen digits whose check digit fails.
    Invalid(String),
}

/// Read a cell as 13 digits with optional hyphens or spaces. A `978` or
/// `979` number is an ISBN or an ISMN, never an EAN here, so it reads as
/// nothing whatever its check digit.
pub(super) fn read(text: &str) -> Option<Reading> {
    if text.len() > MAX_SPELLING_BYTES {
        return None;
    }
    let digits: String = text.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    if digits.len() != 13
        || !digits.bytes().all(|b| b.is_ascii_digit())
        || digits.starts_with("978")
        || digits.starts_with("979")
    {
        return None;
    }
    // The EAN-13 check digit is the ISBN-13 one.
    let (stem, check) = digits.split_at_checked(12)?;
    if isbn_check_digit(stem).is_some_and(|expected| check.starts_with(expected)) {
        Some(Reading::Valid(digits))
    } else {
        Some(Reading::Invalid(digits))
    }
}

/// A label names EAN when, trimmed, in ASCII lower case and without
/// spaces, hyphens, underscores and dots, it is `ean` or `ean13`. It is
/// read here and not through the thesaurus, so the thesaurus version stays
/// the same.
pub(super) fn names(label: &str) -> bool {
    let compact: String = label
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    matches!(compact.as_str(), "ean" | "ean13")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn article_numbers_read_with_or_without_separators() {
        let valid = Reading::Valid("4006381333931".to_owned());
        assert_eq!(read("4006381333931"), Some(valid));
        assert_eq!(
            read("4 006381 333931"),
            Some(Reading::Valid("4006381333931".to_owned()))
        );
        assert_eq!(
            read("7891234567895"),
            Some(Reading::Valid("7891234567895".to_owned()))
        );
        assert_eq!(
            read("4006381333932"),
            Some(Reading::Invalid("4006381333932".to_owned()))
        );
    }

    #[test]
    fn book_and_music_numbers_and_other_shapes_are_not_eans() {
        for other in [
            "9780306406157",
            "9780306406158",
            "9790060115615",
            "40063813",
            "036000291452",
            "40063813339310",
            "400638133393X",
            "",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
        assert_eq!(read(&"4".repeat(65)), None);
    }

    #[test]
    fn only_the_scheme_names_are_headings() {
        for label in ["EAN", " ean ", "EAN-13", "ean_13", "E.A.N."] {
            assert!(names(label), "{label}");
        }
        for label in ["EAN 8", "eans", "barcode", "gtin", ""] {
            assert!(!names(label), "{label}");
        }
    }
}
