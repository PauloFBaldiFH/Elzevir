// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts of a name typed as text (docs/specs/catalog/editing.md, item 56): a
//! person's or a family's dates after the last comma, and a person's fuller form in
//! parentheses before them, so that a typed `Portinari, Candido, 1903-1962` goes to MARC21 as
//! `$a Portinari, Candido, $d 1903-1962`, as an imported one does.

use elzevir_domain::catalog::{AgentKind, NamePartKind};

use crate::catalog::NamePart;

/// The words that may come before a date of a person (AACR2 22.17 and RDA 9.19.1.3:
/// born, died, flourished, approximate); compared without case.
const QUALIFIERS: [&str; 8] = [
    "b.",
    "d.",
    "ca.",
    "fl.",
    "born",
    "died",
    "active",
    "approximately",
];

/// The parts of `heading`, typed as text, for an agent of `kind`: its dates and a
/// person's fuller form, where they can be told apart. Empty for an organization or a meeting,
/// whose parts a typed text does not show, and for a heading of one part.
#[must_use]
pub fn typed_name_parts(kind: AgentKind, heading: &str) -> Vec<NamePart> {
    if !matches!(kind, AgentKind::Person | AgentKind::Family) {
        return Vec::new();
    }
    let (name, date) = match heading.rsplit_once(", ") {
        Some((before, after)) if is_date(after) => (before, Some(before.chars().count() + 2)),
        _ => (heading, None),
    };
    let mut parts = Vec::new();
    // A family's parentheses qualify the name (`Lemos (Family)`); they are not a fuller
    // form.
    if let Some(start) = fuller_form(name).filter(|_| kind == AgentKind::Person) {
        parts.push(NamePart {
            kind: NamePartKind::FullerForm,
            start,
        });
    }
    if let Some(start) = date {
        parts.push(NamePart {
            kind: NamePartKind::Date,
            start,
        });
    }
    parts
}

/// Where a fuller form in parentheses starts, in characters, at the end of `name` and
/// after something: `Smith, J. R. (John Robert)` has one; `(Smith)` does not.
fn fuller_form(name: &str) -> Option<usize> {
    let trimmed = name.trim_end_matches(',').trim_end();
    if !trimmed.ends_with(')') {
        return None;
    }
    let (before, _) = trimmed.rsplit_once(" (")?;
    before
        .contains(char::is_alphanumeric)
        .then(|| before.chars().count() + 1)
}

/// Whether `text` is a date of a person: a year, an open or closed range of years, or
/// one of them after a qualifier, as `1903-1962`, `1939-`, `-1900`, `ca. 1500-1560`,
/// `b. 1920?`. A final full stop is allowed.
fn is_date(text: &str) -> bool {
    let text = text.trim().trim_end_matches('.');
    let lower = text.to_lowercase();
    let years = QUALIFIERS
        .iter()
        .find_map(|qualifier| {
            lower
                .strip_prefix(qualifier)
                .filter(|rest| rest.starts_with(' '))
                .map(str::trim_start)
        })
        .unwrap_or(&lower);
    let mut ends = years.splitn(2, '-');
    let first = ends.next().unwrap_or_default();
    match ends.next() {
        None => is_year(first),
        Some(second) => {
            (is_year(first) || first.is_empty())
                && (is_year(second) || second.is_empty())
                && !(first.is_empty() && second.is_empty())
        }
    }
}

/// A year of one to four digits, maybe doubtful (`1920?`).
fn is_year(text: &str) -> bool {
    let digits = text.strip_suffix('?').unwrap_or(text);
    (1..=4).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(kind: AgentKind, heading: &str) -> Vec<(NamePartKind, usize)> {
        typed_name_parts(kind, heading)
            .into_iter()
            .map(|part| (part.kind, part.start))
            .collect()
    }

    #[test]
    fn a_persons_dates_after_the_last_comma_are_a_part() {
        let person = |heading| parts(AgentKind::Person, heading);
        assert_eq!(
            person("Portinari, Candido, 1903-1962"),
            [(NamePartKind::Date, 20)]
        );
        assert_eq!(person("Fuks, Mario, 1959-"), [(NamePartKind::Date, 13)]);
        assert_eq!(person("Assis, Ana, -1900."), [(NamePartKind::Date, 12)]);
        assert_eq!(
            person("Lemos, Teodora, ca. 1500-1560"),
            [(NamePartKind::Date, 16)]
        );
        assert_eq!(
            person("Lemos, Teodora, b. 1920?"),
            [(NamePartKind::Date, 16)]
        );
        // Characters, not bytes, count.
        assert_eq!(person("Assunção, Maria, 1950-"), [(NamePartKind::Date, 17)]);
        // Not dates: a word, a range of nothing, more than four digits, no comma.
        assert!(person("Silva, Ana, Jr.").is_empty());
        assert!(person("Silva, Ana, -").is_empty());
        assert!(person("Silva, Ana, 19501").is_empty());
        assert!(person("Silva 1950-").is_empty());
        assert!(person("Silva, Ana").is_empty());
    }

    #[test]
    fn a_fuller_form_in_parentheses_before_the_dates_is_a_part() {
        assert_eq!(
            parts(AgentKind::Person, "Smith, J. R. (John Robert), 1900-1980"),
            [(NamePartKind::FullerForm, 13), (NamePartKind::Date, 28)]
        );
        assert_eq!(
            parts(AgentKind::Person, "Smith, J. R. (John Robert)"),
            [(NamePartKind::FullerForm, 13)]
        );
        assert!(parts(AgentKind::Person, "(Smith)").is_empty());
        assert_eq!(
            parts(AgentKind::Family, "Lemos (Família), 1850-"),
            [(NamePartKind::Date, 17)]
        );
    }

    #[test]
    fn an_organizations_or_a_meetings_typed_name_has_no_parts() {
        assert!(parts(AgentKind::Organization, "Projeto Portinari, 1979-").is_empty());
        assert!(parts(AgentKind::Meeting, "Congresso (1. : 2000), 2000").is_empty());
    }
}
