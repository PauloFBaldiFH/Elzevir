// SPDX-License-Identifier: GPL-3.0-or-later
//! ISMN spellings for the evidence-only hypothesis of definition
//! `identifiers-4` (roadmap step 4o). ISMN is reported, never offered as a
//! destination, until the domain has a rule for stored ISMNs.
use elzevir_domain::catalog::isbn_check_digit;

/// The destination named by the ISMN hypothesis.
pub(super) const TARGET: &str = "Instance.catalog.ismn";

/// Longer cells are never ISMN spellings; the bound keeps the copy small.
const MAX_SPELLING_BYTES: usize = 64;

/// What a whole trimmed cell says about ISMN.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reading {
    /// A valid number as its 13 digits, and whether the cell used that form.
    Valid { key: String, thirteen: bool },
    /// An ISMN shape whose check digit fails, compact and uppercase.
    Invalid(String),
}

/// Read a cell as ISMN-13 (`9790` and nine digits and a check digit) or as
/// the older `M` form. ISO 10957 chose the `9790` prefix so that `M` and
/// nine digits keep the same check digit as the 13-digit number.
pub(super) fn read(text: &str) -> Option<Reading> {
    if text.len() > MAX_SPELLING_BYTES {
        return None;
    }
    let compact: String = text
        .chars()
        .filter(|c| !matches!(c, '-' | ' '))
        .collect::<String>()
        .to_ascii_uppercase();
    let (digits, thirteen) = match compact.strip_prefix('M') {
        Some(rest) if rest.len() == 9 => (format!("9790{rest}"), false),
        Some(_) => return None,
        None => (compact.clone(), true),
    };
    if digits.len() != 13
        || !digits.starts_with("9790")
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let (stem, check) = digits.split_at_checked(12)?;
    if isbn_check_digit(stem).is_some_and(|expected| check.starts_with(expected)) {
        Some(Reading::Valid {
            key: digits,
            thirteen,
        })
    } else {
        Some(Reading::Invalid(compact))
    }
}

/// A label names ISMN when, trimmed, in ASCII lower case and without
/// spaces, hyphens, underscores and dots, it is `ismn`. It is read here and
/// not through the thesaurus, so it never proposes a destination.
pub(super) fn names(label: &str) -> bool {
    label
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '_' | '.'))
        .map(|c| c.to_ascii_lowercase())
        .eq("ismn".chars())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(key: &str, thirteen: bool) -> Reading {
        Reading::Valid {
            key: key.to_owned(),
            thirteen,
        }
    }

    #[test]
    fn both_forms_read_as_one_number() {
        assert_eq!(
            read("979-0-060-11561-5"),
            Some(valid("9790060115615", true))
        );
        assert_eq!(read("9790060115615"), Some(valid("9790060115615", true)));
        assert_eq!(read("M-060-11561-5"), Some(valid("9790060115615", false)));
        assert_eq!(read("m 060 11561 5"), Some(valid("9790060115615", false)));
    }

    #[test]
    fn failing_check_digits_and_other_shapes() {
        assert_eq!(
            read("979-0-060-11561-4"),
            Some(Reading::Invalid("9790060115614".to_owned()))
        );
        assert_eq!(
            read("M-060-11561-4"),
            Some(Reading::Invalid("M060115614".to_owned()))
        );
        for other in [
            "9780306406157",
            "979-1-234-56789-0",
            "M06011561",
            "M0601156155",
            "X-060-11561-5",
            "M-060-1156X-5",
            "",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
        assert_eq!(read(&"9".repeat(65)), None);
    }

    #[test]
    fn only_the_scheme_name_is_a_heading() {
        for label in ["ISMN", " ismn ", "I.S.M.N.", "ismn_", "I-S-M-N"] {
            assert!(names(label), "{label}");
        }
        for label in ["ISMN 13", "isbn", "ismns", "music number", ""] {
            assert!(!names(label), "{label}");
        }
    }
}
