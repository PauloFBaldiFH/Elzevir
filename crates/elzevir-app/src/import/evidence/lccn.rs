// SPDX-License-Identifier: GPL-3.0-or-later
//! LCCN spellings for the LCCN hypothesis (roadmap step 4o, definition
//! `identifiers-6`). An LCCN has no check digit, so the detector only reads
//! its shape; the destination stores any value.

/// Longer cells are never LCCN spellings; the bound keeps the copy small.
const MAX_SPELLING_BYTES: usize = 64;

/// A cell that reads as an LCCN after the namespace normalization.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Reading {
    /// The normalized number, its prefix in lower case.
    pub key: String,
    /// Written with a two-digit year, a hyphen and three to six digits.
    pub hyphenated: bool,
}

/// Read a cell by the normalization of the LCCN namespace: remove blanks,
/// drop a `/` and what follows, and replace a hyphen by padding the digits
/// after it to six. The result must be zero to three letters and eight
/// digits, or ten digits whose year is 2001 to 2099.
pub(super) fn read(text: &str) -> Option<Reading> {
    if text.len() > MAX_SPELLING_BYTES || !text.is_ascii() {
        return None;
    }
    let compact: String = text.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    let before_slash = compact.split('/').next().unwrap_or_default();
    let (key, hyphenated) = match before_slash.split_once('-') {
        Some((head, serial)) => {
            if serial.is_empty() || serial.len() > 6 || !serial.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let year_digits = head.bytes().filter(u8::is_ascii_digit).count();
            let hyphenated = year_digits == 2 && serial.len() >= 3;
            (format!("{head}{serial:0>6}"), hyphenated)
        }
        None => (before_slash.to_owned(), false),
    };
    let digits_from = key.find(|c: char| c.is_ascii_digit())?;
    let (prefix, digits) = key.split_at_checked(digits_from)?;
    let shaped = prefix.len() <= 3
        && prefix.bytes().all(|b| b.is_ascii_alphabetic())
        && digits.bytes().all(|b| b.is_ascii_digit())
        && match digits.len() {
            8 => true,
            10 => digits
                .get(..4)
                .is_some_and(|year| ("2001"..="2099").contains(&year)),
            _ => false,
        };
    shaped.then(|| Reading {
        key: format!("{}{digits}", prefix.to_ascii_lowercase()),
        hyphenated,
    })
}

/// A label names LCCN when, trimmed, in ASCII lower case and without
/// spaces, hyphens, underscores and dots, it is `lccn`. It is read here and
/// not through the thesaurus, so the thesaurus version stays the same.
pub(super) fn names(label: &str) -> bool {
    label
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .map(|c| c.to_ascii_lowercase())
        .eq("lccn".chars())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(key: &str, hyphenated: bool) -> Reading {
        Reading {
            key: key.to_owned(),
            hyphenated,
        }
    }

    #[test]
    fn the_namespace_examples_normalize() {
        // The examples of the LCCN namespace page.
        assert_eq!(read("n78-890351"), Some(reading("n78890351", true)));
        assert_eq!(read("n78-89035"), Some(reading("n78089035", true)));
        assert_eq!(read("n 78890351 "), Some(reading("n78890351", false)));
        assert_eq!(read(" 85000002 "), Some(reading("85000002", false)));
        assert_eq!(read("85-2 "), Some(reading("85000002", false)));
        assert_eq!(read("2001-000002"), Some(reading("2001000002", false)));
        // A year range of this century has the same shape, without weight.
        assert_eq!(read("2003-2005"), Some(reading("2003002005", false)));
        assert_eq!(read("75-425165//r75"), Some(reading("75425165", true)));
        assert_eq!(read(" 79139101 /AC/r932"), Some(reading("79139101", false)));
    }

    #[test]
    fn other_shapes_are_not_lccns() {
        for other in [
            "",
            "1998-2005",
            "2000-12345",
            "2000012345",
            "1234567",
            "123456789",
            "abcd12345678",
            "n78-1234567",
            "79-12a45",
            "79-",
            "9780306406157",
            "79 12345 é",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
        assert_eq!(read(&"7".repeat(65)), None);
    }

    #[test]
    fn only_the_scheme_name_is_a_heading() {
        for label in ["LCCN", " lccn ", "L.C.C.N.", "lccn_", "L-C-C-N"] {
            assert!(names(label), "{label}");
        }
        for label in ["LCCN 2", "lc number", "lccns", "isbn", ""] {
            assert!(!names(label), "{label}");
        }
    }
}
