// SPDX-License-Identifier: GPL-3.0-or-later
//! The Cutter of a book number by the table of the Library of Congress
//! (docs/specs/catalog/call-number.md, section 33).
//!
//! The table is in instruction sheet G 63 of the *Classification and Shelflisting Manual*,
//! a work of the United States government, so unlike the Cutter-Sanborn and PHA tables it
//! needs no copy of the library's own. It gives a starting point only: the Library of
//! Congress adjusts each Cutter to the books already on the shelf.

use crate::call_number::plain_letters;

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
    plain_letters(text)
        .filter(|c| c.is_alphanumeric())
        .take_while(char::is_ascii_alphanumeric)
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
        // After `Sch`, and before `Se`.
        ('s', Some('d')) => (Some('3'), false),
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
        .filter(|word| is_cutter(word))
        .count()
}

/// One capital letter and a digit right after it.
fn is_cutter(word: &str) -> bool {
    let digits = word.trim_start_matches(|c: char| c.is_ascii_uppercase());
    word.len() == digits.len() + 1 && digits.starts_with(|c: char| c.is_ascii_digit())
}

/// The figures of the Cutter that starts with `letter` in a call number, after `class`: `66`
/// in `QA76.73 .C66d 2020`. `None` when the call number is of another class, such as
/// `QA76.73.J38 C66` for `QA76.73`, or has another initial.
#[must_use]
pub fn figures_after<'a>(call_number: &'a str, class: &str, letter: char) -> Option<&'a str> {
    let (before, rest) = call_number.split_once(class)?;
    if class.is_empty() || before.ends_with(|c: char| c.is_ascii_alphanumeric()) {
        return None;
    }
    let mut words = rest.split(|c: char| !c.is_ascii_alphanumeric());
    // A class that goes on, as `QA7` in `QA76`, is another class.
    if words.next() != Some("") {
        return None;
    }
    let mut words = words.filter(|word| !word.is_empty());
    let tail = words.next()?.strip_prefix(letter)?;
    if words.next().is_some_and(is_cutter) {
        return None;
    }
    let digits = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    tail.strip_suffix(digits).filter(|found| !found.is_empty())
}

/// A book number someone recorded apart from its class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookNumber<'a> {
    /// The initial of its Cutter.
    pub letter: char,
    /// The figures of its Cutter, as recorded.
    pub figures: &'a str,
    /// The small letters after the figures: `x` in `.C66x 2020`.
    pub mark: &'a str,
}

/// The Cutter of a recorded book number, such as `.C66 2020`. The date after it belongs to
/// one edition, so it is left out. `None` when the text does not start with a Cutter, or has
/// two of them, so that only a person can tell which one is the book's.
#[must_use]
pub fn book_number(text: &str) -> Option<BookNumber<'_>> {
    let mut words = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty());
    let word = words.next().filter(|word| is_cutter(word))?;
    let letter = word.chars().next()?;
    let tail = word.strip_prefix(letter)?;
    let mark = tail.trim_start_matches(|c: char| c.is_ascii_digit());
    if words.any(is_cutter) || !mark.bytes().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    Some(BookNumber {
        letter,
        figures: tail.strip_suffix(mark)?,
        mark,
    })
}

/// The longest figures compared. No printed table comes near it.
const MAX_FIGURES: usize = 8;

/// The shortest figures strictly between two others, read as decimals, and among those the
/// ones nearest the middle, so that there is room on both sides. They never end in 0 or 1.
/// `None` for the end of the span: before `low` there is nothing, or nothing after `high`.
///
/// Returns `None` when `low` does not come before `high`, or a figure is too long to read.
#[must_use]
pub fn figures_between(low: Option<&str>, high: Option<&str>) -> Option<String> {
    // Two places more than the figures read, so that there is always one between them.
    const PLACES: usize = MAX_FIGURES + 2;
    const WHOLE: u64 = 10_000_000_000;
    let read = |figures: &str| -> Option<u64> {
        if figures.is_empty() || figures.len() > MAX_FIGURES {
            return None;
        }
        format!("{figures:0<PLACES$}").parse().ok()
    };
    // Below 1 there is no room: 0 and 1 are left for what comes before every other book.
    let low = low.map_or(Some(WHOLE / 10), read)?;
    let high = high.map_or(Some(WHOLE), read)?;
    let middle = u64::midpoint(low, high);
    let mut step = WHOLE;
    (1..=PLACES).find_map(|length| {
        step /= 10;
        // Two steps on each side of the middle always hold one that does not end in 0 or 1.
        let near = (middle / step).saturating_sub(2)..=middle / step + 3;
        near.filter(|n| n % 10 > 1)
            .map(|n| (n, n * step))
            .filter(|(_, value)| low < *value && *value < high)
            .min_by_key(|(_, value)| value.abs_diff(middle))
            .map(|(n, _)| format!("{n:0length$}"))
    })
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
            ("Science", "S38"),
            ("Sczepanski", "S38"),
            ("Sdobnikov", "S38"),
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
        assert_eq!(cutter("Øverland"), "O94");
        for text in ["", " ... ", "Война"] {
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

    #[test]
    fn the_book_number_is_read_after_its_class_only() {
        for (call_number, class, expected) in [
            ("QA76.73 .C66 2020", "QA76.73", Some("66")),
            ("QA76.73.C66d 2020", "QA76.73", Some("66")),
            ("REF QA76.73 .C66", "QA76.73", Some("66")),
            ("TX749.5.B43 C58 2020", "TX749.5.B43", Some("58")),
            // Another class, another initial, or no Cutter at all.
            ("QA76.73.C15 C66", "QA76.73", None),
            ("QA76.73 .C66", "QA76", None),
            ("QA76 .C66", "QA7", None),
            ("BQA76 .C66", "QA76", None),
            ("QA76 .D66", "QA76", None),
            ("QA76 .C 2020", "QA76", None),
            ("QA76", "QA76", None),
            ("QA76 .C66", "", None),
        ] {
            assert_eq!(
                figures_after(call_number, class, 'C'),
                expected,
                "{call_number}"
            );
        }
    }

    #[test]
    fn a_recorded_book_number_is_read_without_its_date() {
        for (text, expected) in [
            (".C66 2020", Some(('C', "66", ""))),
            ("C6 1999 vol. 2", Some(('C', "6", ""))),
            (".C66x 2020eb", Some(('C', "66", "x"))),
            // A date, two Cutters, or something else.
            ("1999", None),
            (".B43 C66 2020", None),
            ("c66 2020", None),
            ("C66D 2020", None),
            ("Suppl.", None),
            ("С66", None),
            ("", None),
        ] {
            let read = book_number(text).map(|book| (book.letter, book.figures, book.mark));
            assert_eq!(read, expected, "{text}");
        }
    }

    #[test]
    fn a_cutter_fits_between_two_others() {
        for (low, high, expected) in [
            (Some("58"), Some("63"), Some("6")),
            (Some("58"), Some("6"), Some("59")),
            (Some("58"), Some("59"), Some("585")),
            (Some("5"), Some("52"), Some("509")),
            (Some("58"), None, Some("8")),
            (None, Some("3"), Some("2")),
            (None, Some("2"), Some("15")),
            (None, None, Some("5")),
            // The shelf is not in order, or there is no room.
            (Some("63"), Some("58"), None),
            (Some("58"), Some("58"), None),
            (Some("123456789"), None, None),
            (Some(""), None, None),
        ] {
            assert_eq!(
                figures_between(low, high).as_deref(),
                expected,
                "{low:?} {high:?}"
            );
        }
    }

    /// Every start of up to three letters, in the order they file: chance does not reach a
    /// pair such as `sch` and `sd` in most runs.
    #[test]
    fn the_first_figure_never_goes_back_in_the_whole_alphabet() {
        let ends = || std::iter::once(None).chain(('a'..='z').map(Some));
        for initial in 'a'..='z' {
            let mut before = (String::new(), None);
            for second in 'a'..='z' {
                for third in ends() {
                    let text: String = [Some(initial), Some(second), third]
                        .into_iter()
                        .flatten()
                        .collect();
                    let first = lc_cutter(&text).unwrap().figures.chars().next();
                    assert!(before.1 <= first, "{} {text}", before.0);
                    before = (text, first);
                }
            }
        }
    }

    proptest! {
        #[test]
        fn what_fits_is_strictly_between_and_leaves_room(
            one in "[1-9][0-9]{0,6}[1-9]", other in "[1-9][0-9]{0,6}[1-9]",
        ) {
            let (low, high) = if one < other { (&one, &other) } else { (&other, &one) };
            let found = figures_between(Some(low), Some(high));
            prop_assert_eq!(found.is_some(), one != other);
            if let Some(found) = found {
                prop_assert!(low < &found && &found < high, "{} {} {}", low, found, high);
                prop_assert!(!found.ends_with(['0', '1']), "{}", found);
            }
        }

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
