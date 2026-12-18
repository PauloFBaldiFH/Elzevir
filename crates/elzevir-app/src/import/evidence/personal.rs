// SPDX-License-Identifier: GPL-3.0-or-later
//! Personal data in `preserve` columns, part of detector definition
//! `identifiers-3` (ADR 0013, ADR 0017; spec `import-recipe.md`, Keeping
//! preserved cells and lineage, point 6).
//!
//! A cell reads as personal data when it is an e-mail address, a CPF with
//! valid check digits, or a phone number written as one. A column is
//! refused when more than half of its non-blank cells do. The rules are
//! conservative on purpose: they look at the whole trimmed cell and never
//! at a value inside a longer text, so a title or a note is not refused.
use elzevir_domain::capture::capture_isbn;

/// Longest cell the rules look at; longer cells never read as one value.
const MAX_CELL: usize = 254;

/// Non-blank and personal cells counted for one column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PersonalCount {
    /// Cells that are not blank after trimming.
    pub cells: u64,
    /// Of those, cells that read as personal data.
    pub personal: u64,
}

impl PersonalCount {
    /// Counts one cell.
    pub fn add(&mut self, cell: &str) {
        let trimmed = cell.trim();
        if trimmed.is_empty() {
            return;
        }
        self.cells += 1;
        if reads_as_personal(trimmed) {
            self.personal += 1;
        }
    }

    /// Whether more than half of the non-blank cells read as personal data.
    #[must_use]
    pub fn refused(&self) -> bool {
        self.personal.saturating_mul(2) > self.cells
    }
}

/// Whether the whole trimmed cell is an e-mail address, a valid CPF or a
/// phone number written as one.
#[must_use]
pub fn reads_as_personal(cell: &str) -> bool {
    let cell = cell.trim();
    cell.len() <= MAX_CELL && (email(cell) || cpf(cell) || phone(cell))
}

/// Whether the whole trimmed cell is an e-mail address, by the rule above.
/// A patron proposal reads it as evidence for the `email` target.
#[must_use]
pub fn reads_as_email(cell: &str) -> bool {
    let cell = cell.trim();
    cell.len() <= MAX_CELL && email(cell)
}

/// Whether the whole trimmed cell is a CPF with valid check digits, by the
/// rule above. A patron proposal reads it as evidence for the `cpf` target.
#[must_use]
pub fn reads_as_cpf(cell: &str) -> bool {
    let cell = cell.trim();
    cell.len() <= MAX_CELL && cpf(cell)
}

/// A local part, one `@`, and a domain with a dot between non-empty labels.
fn email(cell: &str) -> bool {
    let Some((local, domain)) = cell.split_once('@') else {
        return false;
    };
    let plain = |text: &str| !text.is_empty() && !text.contains(char::is_whitespace);
    plain(local)
        && plain(domain)
        && !domain.contains('@')
        && domain.contains('.')
        && domain.split('.').all(|label| !label.is_empty())
}

/// Eleven digits, bare or as `000.000.000-00`, with valid check digits and
/// not all the same digit.
fn cpf(cell: &str) -> bool {
    let bytes = cell.as_bytes();
    let digits: Vec<u32> = match bytes.len() {
        11 => cell.chars().map(|c| c.to_digit(10)).collect::<Option<_>>(),
        14 if bytes.get(3) == Some(&b'.')
            && bytes.get(7) == Some(&b'.')
            && bytes.get(11) == Some(&b'-') =>
        {
            cell.chars()
                .enumerate()
                .filter(|(index, _)| !matches!(index, 3 | 7 | 11))
                .map(|(_, c)| c.to_digit(10))
                .collect::<Option<_>>()
        }
        _ => None,
    }
    .unwrap_or_default();
    let [first, rest @ ..] = digits.as_slice() else {
        return false;
    };
    if digits.len() != 11 || rest.iter().all(|digit| digit == first) {
        return false;
    }
    check_digit(digits.get(..9)) == digits.get(9).copied()
        && check_digit(digits.get(..10)) == digits.get(10).copied()
}

/// The CPF check digit over `digits`, weighted from `len + 1` down to 2.
fn check_digit(digits: Option<&[u32]>) -> Option<u32> {
    let digits = digits?;
    let mut weight = u32::try_from(digits.len()).ok()? + 1;
    let mut sum = 0;
    for digit in digits {
        sum += digit * weight;
        weight -= 1;
    }
    let rest = sum % 11;
    Some(if rest < 2 { 0 } else { 11 - rest })
}

/// A leading `+` or a bracketed area code, then groups separated by
/// spaces, hyphens or dots: 8 to 13 digits in all, the area code counted,
/// that are not a valid ISBN or ISSN.
fn phone(cell: &str) -> bool {
    let mut digits = String::new();
    let rest = if let Some(rest) = cell.strip_prefix('+') {
        rest
    } else if let Some((area, rest)) = cell
        .strip_prefix('(')
        .and_then(|inner| inner.split_once(')'))
    {
        if area.is_empty() || area.len() > 4 || !area.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        digits.push_str(area);
        rest
    } else {
        return false;
    };
    for c in rest.chars() {
        match c {
            '0'..='9' => digits.push(c),
            ' ' | '-' | '.' | '(' | ')' => {}
            _ => return false,
        }
    }
    (8..=13).contains(&digits.len()) && !identifier(&digits)
}

/// Whether bare digits are a valid ISBN or ISSN.
fn identifier(digits: &str) -> bool {
    match digits.len() {
        8 => crate::editing::is_issn(digits),
        10 | 13 => capture_isbn(digits).is_some(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_reads_as_personal() {
        for cell in [
            "ana@example.org",
            " leitor.silva@biblioteca.example.com.br ",
            "529.982.247-25",
            "52998224725",
            "+55 11 98765-4321",
            "+1 (555) 123-4567",
            "(11) 98765-4321",
            "(21) 3456.7890",
        ] {
            assert!(reads_as_personal(cell), "{cell}");
        }
    }

    #[test]
    fn catalog_values_do_not() {
        for cell in [
            "Dom Casmurro",
            "@machado",
            "a@b",
            "a@.org",
            "two@at@example.org",
            "529.982.247-24",
            "111.111.111-11",
            "11111111111",
            "529982247-25",
            "98765-4321",
            "(11)",
            "+55 11 abc",
            "+1234567",
            "1. ed. (2001)",
        ] {
            assert!(!reads_as_personal(cell), "{cell}");
        }
    }

    #[test]
    fn a_valid_isbn_or_issn_is_never_a_phone() {
        // 9780306406157 and 0306406152 are valid ISBNs, 03785955 a valid ISSN.
        for cell in ["+9780306406157", "+0306406152", "(0378) 5955", "+0378-5955"] {
            assert!(!reads_as_personal(cell), "{cell}");
        }
        // The same shapes with invalid check digits are phones.
        assert!(reads_as_personal("+9780306406158"));
        assert!(reads_as_personal("(0378) 5956"));
    }

    #[test]
    fn a_column_is_refused_only_past_half() {
        let count = |cells: &[&str]| {
            let mut count = PersonalCount::default();
            for cell in cells {
                count.add(cell);
            }
            count
        };
        let half = count(&["ana@example.org", "Dom Casmurro", "", "  "]);
        assert_eq!(
            half,
            PersonalCount {
                cells: 2,
                personal: 1
            }
        );
        assert!(!half.refused(), "exactly half is not more than half");
        assert!(count(&["ana@example.org", "529.982.247-25", "Iracema"]).refused());
        assert!(
            !count(&["", " "]).refused(),
            "a blank column is never refused"
        );
    }
}
