// SPDX-License-Identifier: GPL-3.0-or-later
//! How the call number saved with an Item stands beside the one a profile gives it
//! (call-number.md, section 41; CN-16). Nothing is changed: a difference may be a choice of
//! the library, and nobody recorded who chose it, so a person reviews it.
use super::{Adjustment, Issue, ItemParts, Profile, Tables};
use crate::catalog::NewRecord;
use crate::classification_rows::rows_of;

/// How a saved number stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Standing {
    /// The Item has no number.
    Missing,
    /// The saved number has no digit, so it holds no classification or inventory number.
    Unreadable,
    /// The number is of another class than the record.
    OtherClass,
    /// The class is the record's, and the rest is not what the profile gives.
    OtherEnding,
    /// The number of the profile with more after it, as one told apart by hand has.
    Longer,
    /// The same number with other spaces, punctuation or letter case.
    Written,
    /// The number the profile gives.
    Same,
    /// The profile gives no number to compare with.
    Unchecked,
    /// The library chose to keep the number (section 44), whatever the profile gives.
    Kept,
}

impl Standing {
    /// Every standing, the ones to review first.
    pub const ALL: [Self; 9] = [
        Self::Missing,
        Self::Unreadable,
        Self::OtherClass,
        Self::OtherEnding,
        Self::Longer,
        Self::Written,
        Self::Unchecked,
        Self::Kept,
        Self::Same,
    ];

    /// Its code in addresses and message keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Unreadable => "unreadable",
            Self::OtherClass => "other-class",
            Self::OtherEnding => "other-ending",
            Self::Longer => "longer",
            Self::Written => "written",
            Self::Same => "same",
            Self::Unchecked => "unchecked",
            Self::Kept => "kept",
        }
    }
}

/// One Item beside its profile.
#[derive(Debug, PartialEq, Eq)]
pub struct Checked {
    /// How its saved number stands.
    pub standing: Standing,
    /// The number the profile gives, or why it gives none.
    pub proposed: Result<String, Issue>,
}

/// Compares the `saved` number of the Item with `parts` against `profile`.
///
/// A record with several classification numbers is compared by the one the saved number has,
/// and asks for a choice when it has none of them.
#[must_use]
pub fn check(
    profile: &Profile,
    record: &NewRecord,
    tables: &Tables,
    saved: Option<&str>,
    parts: &ItemParts<'_>,
) -> Checked {
    let saved = saved.map(str::trim).unwrap_or_default();
    let adjustment = Adjustment::default();
    let prepared = match profile.resolved(record, tables, "", &adjustment) {
        Err(Issue::Choose(numbers)) => {
            match numbers.iter().find(|class| holds_class(saved, class)) {
                Some(class) => profile.resolved(record, tables, class, &adjustment),
                None => Err(Issue::Choose(numbers)),
            }
        }
        prepared => prepared,
    };
    let composed = prepared.and_then(|base| {
        let number = base.compose_item(parts)?;
        Ok((base.class, number))
    });
    let standing = match &composed {
        _ if saved.is_empty() => Standing::Missing,
        _ if !saved.contains(|c: char| c.is_ascii_digit()) => Standing::Unreadable,
        Ok((class, number)) => standing(saved, number, class),
        Err(_) => Standing::Unchecked,
    };
    Checked {
        standing,
        proposed: composed.map(|(_, number)| number),
    }
}

/// Which records are compared, by the scheme of their classification numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classed {
    /// With a number of the scheme of this code.
    By(&'static str),
    /// With a number of a scheme that has no code here, or that says no scheme.
    Otherwise,
    /// Without any number.
    Not,
}

impl Classed {
    /// Every choice, as the page offers them.
    pub const ALL: [Self; 5] = [
        Self::By("ddc"),
        Self::By("udc"),
        Self::By("lcc"),
        Self::Otherwise,
        Self::Not,
    ];

    /// Its code in addresses and message keys.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::By(scheme) => scheme,
            Self::Otherwise => "other",
            Self::Not => "none",
        }
    }

    /// The choice of `code`.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.code() == code)
    }

    /// Whether `record` is one of them.
    #[must_use]
    pub fn holds(self, record: &NewRecord) -> bool {
        let rows = rows_of(record);
        let mut schemes = rows
            .iter()
            .filter(|row| row.number.is_some())
            .map(|row| row.scheme.as_deref().unwrap_or_default());
        match self {
            Self::By(scheme) => schemes.any(|found| found == scheme),
            Self::Otherwise => schemes.any(|found| !["ddc", "udc", "lcc"].contains(&found)),
            Self::Not => schemes.next().is_none(),
        }
    }
}

/// How `saved` stands beside `proposed`, whose classification number is `class`.
fn standing(saved: &str, proposed: &str, class: &str) -> Standing {
    if saved == proposed {
        return Standing::Same;
    }
    let (ours, theirs) = (written(saved), written(proposed));
    if ours == theirs {
        Standing::Written
    } else if !class.is_empty() && !holds_class(saved, class) {
        Standing::OtherClass
    } else if !theirs.is_empty() && ours.starts_with(&theirs) {
        Standing::Longer
    } else {
        Standing::OtherEnding
    }
}

/// The letters and digits of a number, by which two ways of writing it are one.
fn written(number: &str) -> String {
    number
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Whether `class` is a whole classification number inside `number`: `869.3` is in
/// `R 869.3 A848d` and not in `869.35 A848d`.
fn holds_class(number: &str, class: &str) -> bool {
    let (number, class) = (number.to_uppercase(), class.trim().to_uppercase());
    if class.is_empty() {
        return false;
    }
    number.match_indices(&class).any(|(at, _)| {
        let before = number.get(..at).and_then(|text| text.chars().next_back());
        let mut after = number
            .get(at + class.len()..)
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_whitespace());
        let next = number
            .get(at + class.len()..)
            .and_then(|text| text.chars().next());
        let starts = before.is_none_or(|c| !c.is_alphanumeric() && c != '.');
        let ends = match next {
            Some('.') => after.nth(1).is_none_or(|c| !c.is_ascii_digit()),
            Some(c) => !c.is_ascii_digit(),
            None => true,
        };
        starts && ends
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call_number::Method;
    use crate::call_number::tests::{agent, record};
    use elzevir_domain::catalog::AgentKind;

    fn profile() -> Profile {
        Profile {
            scheme: "ddc".into(),
            method: Method::Letters,
            layout: "{class};{notation};v. {volume}".into(),
            ..Profile::default()
        }
    }

    fn book() -> NewRecord {
        record(
            vec![agent(AgentKind::Person, "Assis, Machado de", true)],
            None,
        )
    }

    fn against(record: &NewRecord, saved: &str) -> Checked {
        let parts = ItemParts {
            volume: "3",
            ..ItemParts::default()
        };
        check(&profile(), record, &Tables::default(), Some(saved), &parts)
    }

    #[test]
    fn a_class_is_whole_inside_a_number() {
        for number in ["869.3", "869.3 A848d", "R 869.3 A848d", "869.3/A848d"] {
            assert!(holds_class(number, "869.3"), "{number}");
        }
        for number in ["869.35 A848d", "869.3.1", "1869.3", "869", "A869.3", ""] {
            assert!(!holds_class(number, "869.3"), "{number}");
        }
        assert!(holds_class("QA76.73.C15 K47", "QA76.73"));
        assert!(!holds_class("QA76.73.C15 K47", "QA76.7"));
        assert!(!holds_class("340", " "));
    }

    #[test]
    fn a_record_is_chosen_by_the_schemes_of_its_numbers() {
        let of = |record: &NewRecord| -> Vec<&str> {
            Classed::ALL
                .into_iter()
                .filter(|choice| choice.holds(record))
                .map(Classed::code)
                .collect()
        };
        let mut record = book();
        assert_eq!(of(&record), ["ddc"]);
        record.classification_scheme = Some("bbk".into());
        assert_eq!(of(&record), ["other"]);
        record.classification_scheme = None;
        assert_eq!(of(&record), ["other"]);
        record.classification = None;
        assert_eq!(of(&record), ["none"]);
        assert_eq!(Classed::from_code("udc"), Some(Classed::By("udc")));
        assert_eq!(Classed::from_code("primary"), None);
    }

    #[test]
    fn a_saved_number_stands_by_what_differs() {
        let record = book();
        let given = against(&record, "1").proposed.unwrap();
        let class = given.split(' ').next().unwrap().to_owned();
        let lower = given.to_lowercase();
        for (saved, standing) in [
            (given.clone(), Standing::Same),
            (format!(" {given} "), Standing::Same),
            (given.replace(' ', "/"), Standing::Written),
            (lower, Standing::Written),
            (format!("{given} 1998"), Standing::Longer),
            (class.clone(), Standing::OtherEnding),
            (format!("{class} XYZ"), Standing::OtherEnding),
            (format!("{class}9 XYZ"), Standing::OtherClass),
            ("Reference".to_owned(), Standing::Unreadable),
            (" ".to_owned(), Standing::Missing),
        ] {
            let checked = against(&record, &saved);
            assert_eq!(checked.standing, standing, "{saved}");
            assert_eq!(checked.proposed.as_ref(), Ok(&given));
        }
        let none = check(
            &profile(),
            &record,
            &Tables::default(),
            None,
            &ItemParts::default(),
        );
        assert_eq!(none.standing, Standing::Missing);
    }

    #[test]
    fn without_a_number_of_the_profile_nothing_is_judged() {
        let mut record = book();
        record.classification = None;
        let checked = against(&record, "869.3 ASS");
        assert_eq!(checked.standing, Standing::Unchecked);
        assert_eq!(checked.proposed, Err(Issue::MissingClass));
        assert_eq!(against(&record, "").standing, Standing::Missing);
    }

    #[test]
    fn every_standing_has_its_own_code() {
        let codes: std::collections::BTreeSet<_> = Standing::ALL
            .iter()
            .map(|standing| standing.code())
            .collect();
        assert_eq!(codes.len(), Standing::ALL.len());
    }
}
