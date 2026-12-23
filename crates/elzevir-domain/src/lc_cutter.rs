// SPDX-License-Identifier: GPL-3.0-or-later
//! The Cutter of a book number by the table of the Library of Congress
//! (docs/specs/catalog/call-number.md, section 33).
//!
//! The table is in instruction sheet G 63 of the *Classification and Shelflisting Manual*,
//! a work of the United States government, so unlike the Cutter-Sanborn and PHA tables it
//! needs no copy of the library's own. It gives a starting point only: the Library of
//! Congress adjusts each Cutter to the books already on the shelf.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The figure of a letter: every letter from `first` to `last` has it.
struct Row {
    first: char,
    last: char,
    figure: char,
}

const fn row(first: char, last: char, figure: char) -> Row {
    Row {
        first,
        last,
        figure,
    }
}

/// The second letter after an initial vowel.
const AFTER_VOWEL: [Row; 8] = [
    row('b', 'b', '2'),
    row('d', 'd', '3'),
    row('l', 'm', '4'),
    row('n', 'n', '5'),
    row('p', 'p', '6'),
    row('r', 'r', '7'),
    row('s', 't', '8'),
    row('u', 'y', '9'),
];

/// The second letter after an initial S. `ch` has a figure of its own, 3.
const AFTER_S: [Row; 7] = [
    row('a', 'a', '2'),
    row('e', 'e', '4'),
    row('h', 'i', '5'),
    row('m', 'p', '6'),
    row('t', 't', '7'),
    row('u', 'u', '8'),
    row('w', 'z', '9'),
];

/// The third letter after an initial Qu.
const AFTER_QU: [Row; 7] = [
    row('a', 'a', '3'),
    row('e', 'e', '4'),
    row('i', 'i', '5'),
    row('o', 'o', '6'),
    row('r', 'r', '7'),
    row('t', 't', '8'),
    row('y', 'y', '9'),
];

/// The second letter after any other initial consonant.
const AFTER_CONSONANT: [Row; 7] = [
    row('a', 'a', '3'),
    row('e', 'e', '4'),
    row('i', 'i', '5'),
    row('o', 'o', '6'),
    row('r', 'r', '7'),
    row('u', 'u', '8'),
    row('y', 'y', '9'),
];

/// The letter after the ones above. Every letter has a figure.
const EXPANSION: [Row; 7] = [
    row('a', 'd', '3'),
    row('e', 'h', '4'),
    row('i', 'l', '5'),
    row('m', 'o', '6'),
    row('p', 's', '7'),
    row('t', 'v', '8'),
    row('w', 'z', '9'),
];

/// How sure the table is of a Cutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LcSource {
    /// The table has a figure for every letter used.
    Table,
    /// The table leaves out a letter used, so the Cutter goes between its neighbors in the
    /// table.
    Between,
    /// The text starts with a numeral: the middle of the span `A12` to `A19`.
    Numeral,
}

/// A Cutter from the table, such as `C66`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LcCutter {
    /// The initial, a capital letter.
    pub letter: char,
    /// The figures, read as a decimal. They never end in 0 or 1.
    pub figures: String,
    /// How sure the table is.
    pub source: LcSource,
}

/// The letters and digits of a text in lower case, without accents or spaces, or `None`
/// from the first letter of another alphabet on.
fn letters(text: &str) -> impl Iterator<Item = char> + '_ {
    text.nfd()
        .filter(|c| c.is_alphanumeric() && !is_combining_mark(*c))
        .map_while(|c| c.is_ascii_alphanumeric().then(|| c.to_ascii_lowercase()))
}

/// The figure of `letter` in `table` and whether the table has it. A letter it leaves out
/// takes the figure of the one before it, or none when it comes before them all.
fn figure(table: &[Row], letter: char) -> (Option<char>, bool) {
    let row = table.iter().rev().find(|row| row.first <= letter);
    (
        row.map(|row| row.figure),
        row.is_some_and(|row| letter <= row.last),
    )
}

/// The Cutter the table gives to `text`, a heading or a title as it files, with up to two
/// figures. `None` when it does not start with a letter from A to Z or a digit.
///
/// Words run on, so `I, Claudius` takes the figure of its `C`. A name is taken as written:
/// `McDonald` is not filed as `MacDonald`, as the filing rules of the Library of Congress
/// ask (G 100).
#[must_use]
pub fn lc_cutter(text: &str) -> Option<LcCutter> {
    let mut rest = letters(text).peekable();
    let initial = rest.next()?;
    if initial.is_ascii_digit() {
        return Some(LcCutter {
            letter: 'A',
            figures: "15".to_owned(),
            source: LcSource::Numeral,
        });
    }
    let mut second = rest.next();
    let after_qu = initial == 'q' && second == Some('u');
    let table: &[Row] = match initial {
        'a' | 'e' | 'i' | 'o' | 'u' => &AFTER_VOWEL,
        's' => &AFTER_S,
        'q' if after_qu => {
            second = rest.next();
            &AFTER_QU
        }
        // Qa to Qt share the span 2 to 29, before every Qu.
        'q' => &[],
        _ => &AFTER_CONSONANT,
    };
    let (first, known) = match (initial, second) {
        // `Sch` has the figure 3; the rest of `Sc` goes on either side of it.
        ('s', Some('c')) => match rest.peek() {
            Some('h') => {
                rest.next();
                (Some('3'), true)
            }
            Some(c) if *c > 'h' => (Some('3'), false),
            _ => (Some('2'), false),
        },
        // Past every Qu.
        ('q', Some('v'..='z')) if !after_qu => (Some('9'), false),
        (_, Some(letter)) => figure(table, letter),
        (_, None) => (None, false),
    };
    let mut figures = String::new();
    match (first, known) {
        (Some(first), true) => {
            figures.push(first);
            figures.extend(rest.next().and_then(|c| figure(&EXPANSION, c).0));
        }
        // After the figure before it, near the end of its span.
        (Some(first), false) => figures.extend([first, '8']),
        (None, _) => {
            figures.push('2');
            // Only Q before U has letters to spread over the span.
            if let ('q', false, Some(letter)) = (initial, after_qu, second) {
                figures.extend(figure(&EXPANSION, letter).0);
            }
        }
    }
    Some(LcCutter {
        letter: initial.to_ascii_uppercase(),
        figures,
        source: if known {
            LcSource::Table
        } else {
            LcSource::Between
        },
    })
}

/// How many Cutters a Library of Congress class number has: one in `TX749.5.B43`, whose
/// Cutter is part of the class, and two in a whole call number.
#[must_use]
pub fn class_cutters(class: &str) -> usize {
    class
        .trim()
        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| {
            let digits = word.trim_start_matches(|c: char| c.is_ascii_uppercase());
            word.len() == digits.len() + 1 && digits.starts_with(|c: char| c.is_ascii_digit())
        })
        .count()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn cutter(text: &str) -> String {
        let cutter = lc_cutter(text).unwrap();
        format!("{}{}", cutter.letter, cutter.figures)
    }

    #[test]
    fn the_examples_of_the_manual_that_follow_the_table() {
        for (text, expected) in [
            ("IBM", "I26"),
            ("Idaho", "I33"),
            ("Inman", "I56"),
            ("Ipswich", "I67"),
            ("Sadron", "S23"),
            ("Schreiber", "S37"),
            ("Stinson", "S75"),
            ("Suryani", "S87"),
            ("Queiroz", "Q45"),
            ("Quinn", "Q56"),
            ("Quorum", "Q67"),
            ("Qutub", "Q88"),
            ("Campbell", "C36"),
            ("Ceccaldi", "C43"),
            ("Cobblestone", "C63"),
            ("Cryer", "C79"),
            ("Cuellar", "C84"),
            ("Cymbal", "C96"),
        ] {
            assert_eq!(cutter(text), expected, "{text}");
            assert_eq!(lc_cutter(text).unwrap().source, LcSource::Table, "{text}");
        }
    }

    #[test]
    fn a_letter_with_a_shared_figure_starts_like_the_manual() {
        // The manual adjusts the second figure of these to the shelf.
        for (text, first) in [
            ("Ilardo", "I4"),
            ("Import", "I4"),
            ("Shillingburg", "S5"),
            ("Singer", "S5"),
            ("Ito", "I8"),
            ("Ivy", "I9"),
            ("Symposium", "S9"),
        ] {
            assert!(cutter(text).starts_with(first), "{text}");
        }
    }

    #[test]
    fn a_letter_out_of_the_table_goes_between_its_neighbors() {
        for (text, expected) in [
            ("Chertok", "C48"),
            ("Clark", "C58"),
            ("Scanlon", "S28"),
            ("Scott", "S38"),
            ("Qadduri", "Q23"),
            ("Qvortrup", "Q98"),
            ("Aaron", "A2"),
            ("McDonald", "M38"),
            ("Li", "L5"),
            ("O", "O2"),
        ] {
            assert_eq!(cutter(text), expected, "{text}");
            let sure = text == "Li";
            assert_eq!(
                lc_cutter(text).unwrap().source == LcSource::Table,
                sure,
                "{text}"
            );
        }
    }

    #[test]
    fn numerals_words_accents_and_other_alphabets() {
        let numeral = lc_cutter("100 best hamburger recipes").unwrap();
        assert_eq!((numeral.letter, numeral.figures.as_str()), ('A', "15"));
        assert_eq!(numeral.source, LcSource::Numeral);
        assert_eq!(cutter("O'Brien, Ana"), "O27");
        assert_eq!(cutter("Ávila, José"), cutter("Avila, Jose"));
        assert_eq!(cutter("Škvorecký"), cutter("Skvorecky"));
        assert_eq!(cutter("I, Claudius"), "I28");
        assert_eq!(cutter("“Dom Casmurro”"), "D66");
        for text in ["", " ... ", "Война", "Øverland"] {
            assert_eq!(lc_cutter(text), None, "{text}");
        }
    }

    #[test]
    fn the_cutter_of_a_class_is_not_a_book_number() {
        for (class, expected) in [
            ("QA76.73", 0),
            ("QC457", 0),
            ("DC148 1789", 0),
            ("TX749.5.B43", 1),
            ("QA76.73 .J38", 1),
            ("QA76.73.J38 C66 2020", 2),
            ("", 0),
        ] {
            assert_eq!(class_cutters(class), expected, "{class}");
        }
    }

    proptest! {
        #[test]
        fn figures_leave_room_and_follow_the_order_of_the_letters(
            initial in "[a-z]", one in "[a-z]{0,6}", other in "[a-z]{0,6}",
        ) {
            let (one, other) = (format!("{initial}{one}"), format!("{initial}{other}"));
            let of = |text: &str| lc_cutter(text).unwrap().figures;
            for figures in [of(&one), of(&other)] {
                prop_assert!((1..=2).contains(&figures.len()));
                prop_assert!(figures.bytes().all(|c| (b'2'..=b'9').contains(&c)));
            }
            // The first figure follows the alphabet. The second may not, where two letters
            // share the first one, and that is what a person adjusts to the shelf.
            let first = |text: &str| of(text).chars().next();
            if one <= other {
                prop_assert!(first(&one) <= first(&other), "{one} {other}");
            }
        }
    }
}
