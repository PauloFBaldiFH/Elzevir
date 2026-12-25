// SPDX-License-Identifier: GPL-3.0-or-later
//! The age a Work's audience starts at, read from the audience as written, and what the
//! library does when the patron is younger (docs/specs/circulation/checkout.md, items 23d
//! to 23f).

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use jiff::civil::Date;

use crate::patron::age_on;

/// What the desk does when the patron is younger than the Work's audience.
///
/// Koha: `AgeRestrictionMarker`, empty for nothing, with `AgeRestrictionOverride`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YoungerThanAudience {
    /// Nothing (`noblock`).
    Allow,
    /// The staff must confirm (`confirmation`).
    Confirm,
    /// Nothing is lent (`block`).
    Block,
}

impl YoungerThanAudience {
    /// The name of the value in the registry and the institution row.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Allow => "noblock",
            Self::Confirm => "confirmation",
            Self::Block => "block",
        }
    }

    /// The value of that name, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"noblock" => Some(Self::Allow),
            b"confirmation" => Some(Self::Confirm),
            b"block" => Some(Self::Block),
            _ => None,
        }
    }

    /// Koha's default, as the registry declares it.
    #[must_use]
    pub const fn koha_default() -> Self {
        if let ChoiceType::Options { koha_default, .. } =
            ChoiceKey::YoungerThanAudience.info().value
            && let Some(value) = Self::from_name(koha_default)
        {
            return value;
        }
        Self::Allow
    }

    /// The value of Koha's two preferences: without a marker Koha reads no age.
    ///
    /// Koha: `C4::Circulation::GetAgeRestriction` and `CanBookBeIssued`.
    #[must_use]
    pub fn from_koha(marker: &str, may_override: bool) -> Self {
        // The last empty names of a list are dropped, as Perl's `split` does.
        if marker.split('|').all(str::is_empty) {
            Self::Allow
        } else if may_override {
            Self::Confirm
        } else {
            Self::Block
        }
    }
}

/// The highest age a text is read as: past it a number is an older audience ("65+"), a year
/// or a quantity, never a limit that protects a younger person.
const OLDEST: u8 = 21;

/// What comes right before the age: the systems of classification and the words for age.
const MARKS: &[&str] = &[
    "fsk", "usk", "pegi", "bbfc", "djctq", "classind", "age", "ages", "aged", "idade", "idades",
    "edad", "edades", "âge",
];

/// What comes right after the age.
const YEARS: &[&str] = &["anos", "años", "ans", "year", "years", "yrs"];

/// What joins the two ages of a range.
const UP_TO_RANGE: &[&str] = &["a", "à", "to", "até", "al"];

/// What makes the age a ceiling, as in "up to 10 years".
const CEILINGS: &[&str] = &[
    "até", "ate", "under", "below", "hasta", "menores", "menor", "younger", "jusqu",
];

/// What turns that ceiling into a floor, as in "not recommended under 16".
const REFUSALS: &[&str] = &[
    "não",
    "nao",
    "not",
    "inadequado",
    "inadequada",
    "impróprio",
    "imprópria",
    "improprio",
    "impropria",
    "desaconselhado",
    "desaconselhada",
    "desaconselhável",
    "proibido",
    "proibida",
    "vedado",
    "vedada",
    "unsuitable",
    "forbidden",
    "prohibited",
    "prohibido",
    "prohibida",
];

/// What follows the Spanish and English "no" that refuses; in Portuguese "no" is "in the".
const AFTER_NO: &[&str] = &[
    "recomendado",
    "recomendada",
    "recomendable",
    "apto",
    "apta",
    "one",
];

/// Words that may stand between the ceiling and the age.
const FILLERS: &[&str] = &[
    "de", "dos", "das", "os", "as", "of", "the", "than", "los", "age", "ages", "idade", "edad", "à",
];

/// A piece of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece<'a> {
    Word(&'a str),
    Number(u8),
    /// A number past the ages read here.
    Other,
    Plus,
}

/// The pieces of `text`, each with whether nothing separates it from the one before.
fn pieces(text: &str) -> Vec<(Piece<'_>, bool)> {
    let mut found = Vec::new();
    let mut rest = text;
    let mut joined = false;
    while let Some(first) = rest.chars().next() {
        let same = |c: char| {
            if first.is_ascii_digit() {
                c.is_ascii_digit()
            } else {
                first.is_alphabetic() && c.is_alphabetic()
            }
        };
        let end = rest
            .char_indices()
            .skip(1)
            .find(|(_, c)| !same(*c))
            .map_or(rest.len(), |(at, _)| at);
        let (piece, after) = rest.split_at(end);
        rest = after;
        let piece = if first.is_ascii_digit() {
            match piece.parse() {
                Ok(age) if (1..=OLDEST).contains(&age) => Piece::Number(age),
                _ => Piece::Other,
            }
        } else if first.is_alphabetic() {
            Piece::Word(piece)
        } else if first == '+' {
            Piece::Plus
        } else {
            joined = false;
            continue;
        };
        found.push((piece, joined));
        joined = true;
    }
    found
}

/// The age the audience `text` starts at, from 1 to 21, or `None` when it states none: the
/// first age with a classification or a word for age before it ("PEGI 12", "Ages 8-12"),
/// "years" after it, on itself or on the end of its range ("14 anos", "6 a 10 anos"), or a
/// plus sign beside it ("16+"). An age that is only a ceiling ("até 10 anos") states none,
/// unless the text refuses who is under it ("não recomendado para menores de 16 anos").
///
/// Koha: `C4::Circulation::GetAgeRestriction`, which reads the number after a marker.
#[must_use]
pub fn starting_age(text: &str) -> Option<u8> {
    let text = text.to_lowercase();
    let pieces = pieces(&text);
    let piece = |at: usize| pieces.get(at).map(|(piece, _)| *piece);
    let word = |at: usize| match piece(at) {
        Some(Piece::Word(word)) => Some(word),
        _ => None,
    };
    let is = |at: usize, list: &[&str]| word(at).is_some_and(|word| list.contains(&word));
    let years = |at: usize| is(at, YEARS);
    let number = |at: usize| matches!(piece(at), Some(Piece::Number(_)));
    let refuses =
        (0..pieces.len()).any(|at| is(at, REFUSALS) || (is(at, &["no"]) && is(at + 1, AFTER_NO)));
    pieces.iter().enumerate().find_map(|(at, (found, joined))| {
        let Piece::Number(age) = *found else {
            return None;
        };
        let before = at.checked_sub(1);
        let after = pieces.get(at + 1);
        let marked = before.is_some_and(|before| {
            // Finland writes "K16"; apart from the number, a "K" is any letter.
            is(before, MARKS) || (*joined && is(before, &["k"]))
        });
        // "Under the age of 12": the word for age a few words before.
        let aged = (0..at)
            .rev()
            .take_while(|before| is(*before, FILLERS))
            .any(|before| is(before, MARKS));
        let plus = after == Some(&(Piece::Plus, true))
            || (*joined && before.and_then(piece) == Some(Piece::Plus));
        let range = (number(at + 1) && years(at + 2))
            || (is(at + 1, UP_TO_RANGE) && number(at + 2) && years(at + 3));
        if !(marked || aged || plus || range || years(at + 1)) {
            return None;
        }
        let ceiling = (0..at).rev().find(|before| !is(*before, FILLERS));
        let only_ceiling = ceiling.is_some_and(|ceiling| is(ceiling, CEILINGS)) && !refuses;
        (!only_ceiling).then_some(age)
    })
}

/// The age `audience` starts at, when who was born on `born` is younger than it on `day`;
/// nobody is without a date of birth, as in Koha.
#[must_use]
pub fn younger_than(audience: &str, born: Option<Date>, day: Date) -> Option<u8> {
    let from = starting_age(audience)?;
    (age_on(born?, day) < u32::from(from)).then_some(from)
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn an_age_is_read_as_it_is_usually_written() {
        for (text, age) in [
            ("PEGI 12", 12),
            ("pegi: 7", 7),
            ("FSK 16", 16),
            ("fsk16", 16),
            ("K16", 16),
            ("Ages 8-12.", 8),
            ("Aged 9 and up", 9),
            ("Idade: 14", 14),
            ("14 anos", 14),
            ("Crianças de 6 a 10 anos", 6),
            ("6-10 anos", 6),
            ("A partir de 12 anos.", 12),
            ("Para maiores de 18 anos", 18),
            ("12 years and older", 12),
            ("16-year-olds", 16),
            ("À partir de 10 ans", 10),
            ("16+", 16),
            ("+16", 16),
            ("Não recomendado para menores de 16 anos", 16),
            ("Inadequado para menores de 14 anos.", 14),
            ("Not suitable for children under 15 years", 15),
            ("No recomendado para menores de 16 años", 16),
            ("Menores de 18 anos: proibido", 18),
            ("Unsuitable under the age of 12", 12),
        ] {
            assert_eq!(starting_age(text), Some(age), "{text}");
        }
    }

    #[test]
    fn a_text_without_a_starting_age_states_none() {
        for text in [
            "",
            "Livre",
            "Ensino médio.",
            "Adult",
            "Grades 4-6",
            "7º ano",
            "Ensino fundamental, 9",
            "Até 10 anos",
            "Leitura no período escolar, até 10 anos",
            "Children under 8 years",
            "Para menores de 12 anos",
            "FSK 0",
            "Vitamin K 12",
            "65+",
            "Ages 60 and over",
            "Leitores de 1980",
            "99999999999999999999 anos",
        ] {
            assert_eq!(starting_age(text), None, "{text}");
        }
    }

    #[test]
    fn who_has_the_age_or_no_date_of_birth_is_not_younger() {
        let born = Some(date(2010, 6, 15));
        assert_eq!(
            younger_than("16 anos", born, date(2026, 6, 14)),
            Some(16),
            "the day before the birthday"
        );
        assert_eq!(younger_than("16 anos", born, date(2026, 6, 15)), None);
        assert_eq!(younger_than("16 anos", None, date(2026, 6, 14)), None);
        assert_eq!(younger_than("Livre", born, date(2026, 6, 14)), None);
    }

    #[test]
    fn koha_reads_no_age_without_a_marker() {
        use YoungerThanAudience::{Allow, Block, Confirm};
        for (marker, may_override, expected) in [
            ("", false, Allow),
            ("", true, Allow),
            ("|", true, Allow),
            ("FSK|PEGI", false, Block),
            ("FSK|PEGI", true, Confirm),
        ] {
            assert_eq!(
                YoungerThanAudience::from_koha(marker, may_override),
                expected
            );
        }
        for value in [Allow, Confirm, Block] {
            assert_eq!(YoungerThanAudience::from_name(value.name()), Some(value));
        }
        assert_eq!(YoungerThanAudience::from_name("other"), None);
    }

    proptest! {
        #[test]
        fn any_text_gives_an_age_that_protects_or_none(text in "\\PC{0,60}") {
            prop_assert!(starting_age(&text).is_none_or(|age| (1..=OLDEST).contains(&age)));
        }

        #[test]
        fn who_is_told_younger_is_younger(age in 1_u8..=OLDEST, years in 0_i16..40) {
            let day = date(2026, 6, 15);
            let born = date(2026 - years, 6, 15);
            let younger = younger_than(&format!("{age}+"), Some(born), day);
            prop_assert_eq!(younger.is_some(), years < i16::from(age));
        }
    }
}
