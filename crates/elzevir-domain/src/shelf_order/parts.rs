// SPDX-License-Identifier: GPL-3.0-or-later
//! What follows the class: the book number, then the edition, year, volume and copy.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization as _;

use super::ShelfScheme;

/// A whole number of any length, without leading zeroes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Whole(String);

impl Whole {
    /// Reads ASCII digits.
    pub(super) fn new(digits: &str) -> Self {
        Self(digits.trim_start_matches('0').to_owned())
    }
}

impl Ord for Whole {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.0.len(), &self.0).cmp(&(other.0.len(), &other.0))
    }
}

impl PartialOrd for Whole {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One component after the class.
///
/// Components compare in the order they are written. Where two call numbers have
/// different kinds in the same place, one of them lacks what the other has there, and it
/// comes first: `A848d v. 1` has no edition, so it comes before `A848d 2. ed. v. 1`. The
/// variants are therefore in the reverse of the order they are usually written in.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Part {
    /// A number with no label.
    Number(Whole),
    /// `ex. 2`
    Copy(Numbered),
    /// `n. 3`
    Issue(Numbered),
    /// `pt. 1`
    Section(Numbered),
    /// `v. 10`
    Volume(Numbered),
    /// `t. 1`
    Tome(Numbered),
    /// `1999`, or `1999b` for the second edition of a year.
    Year(Whole, String),
    /// `2. ed.`
    Edition(Whole),
    /// `=690`, the language of a translation in the UDC.
    Language(String),
    /// A book number, or any other word.
    Mark(Vec<Chunk>),
}

/// The number of a volume, part, issue or copy.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Numbered {
    number: Whole,
    /// Letters written against it, as in `v. 10a`.
    suffix: String,
    /// The last one, for a range such as `v. 1-2`.
    until: Option<Whole>,
}

/// A piece of a book number: `A848d` is letters, decimal digits and letters.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Chunk {
    /// Compared digit by digit, as decimals: `49` comes before `5`.
    Decimal(String),
    Letters(String),
    /// A capital `Z` against an author number: criticism, after every book of the author,
    /// also one whose title starts with `z`.
    Criticism(String),
}

/// A run of letters or of digits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Run {
    /// Upper case, without accents.
    pub(super) text: String,
    pub(super) digits: bool,
    /// Written in lower case.
    lower: bool,
    /// What stands between it and the run before.
    gap: Gap,
    /// Only a point or a colon stands between it and the run before, with no space.
    tight: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gap {
    /// Nothing.
    None,
    /// A point, with or without a space.
    Point,
    /// A hyphen or a slash, with no space.
    Range,
    /// An equals sign.
    Equals,
    /// A space or any other sign.
    Space,
}

impl Gap {
    fn of(between: &str) -> Self {
        match between {
            "" => Self::None,
            "-" | "–" | "/" => Self::Range,
            _ if between.contains('=') => Self::Equals,
            _ if between.contains('.') => Self::Point,
            _ => Self::Space,
        }
    }
}

/// `text` in upper case and without accents, for comparison.
pub(super) fn fold(text: &str) -> String {
    text.nfkd()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Splits `text` into runs of letters and of digits.
pub(super) fn runs(text: &str) -> Vec<Run> {
    let mut found = Vec::new();
    let mut rest = text;
    loop {
        let start = rest
            .find(|c: char| c.is_ascii_digit() || c.is_alphabetic())
            .unwrap_or(rest.len());
        let (between, from) = rest.split_at(start);
        let Some(first) = from.chars().next() else {
            return found;
        };
        let digits = first.is_ascii_digit();
        let end = from
            .find(|c: char| {
                c.is_ascii_digit() != digits || !(digits || c.is_alphabetic() || is_mark(c))
            })
            .unwrap_or(from.len());
        let (run, after) = from.split_at(end);
        found.push(Run {
            text: fold(run),
            digits,
            lower: !run.chars().any(char::is_uppercase),
            gap: Gap::of(between),
            tight: matches!(between, "." | ":"),
        });
        rest = after;
    }
}

/// Whether `c` is an accent written apart from its letter.
fn is_mark(c: char) -> bool {
    unicode_normalization::char::is_combining_mark(c)
}

/// What a label before a number says it numbers. Portuguese and English abbreviations.
fn label(folded: &str) -> Option<fn(Numbered) -> Part> {
    Some(match folded {
        "V" | "VOL" | "VOLS" | "VOLUME" => Part::Volume,
        "T" | "TOMO" | "TOME" => Part::Tome,
        "PT" | "PARTE" | "PART" => Part::Section,
        "N" | "NO" | "NUM" | "FASC" => Part::Issue,
        "E" | "EX" | "EXEMPLAR" | "C" | "COP" | "COPY" => Part::Copy,
        _ => return None,
    })
}

/// Whether `folded` is a label a number may follow.
pub(super) fn is_label(folded: &str) -> bool {
    label(folded).is_some()
}

fn is_edition(run: &Run) -> bool {
    matches!(run.text.as_str(), "ED" | "EDICAO" | "EDITION" | "EDN")
}

fn is_ordinal(run: &Run) -> bool {
    run.gap == Gap::None && matches!(run.text.as_str(), "A" | "O" | "ST" | "ND" | "RD" | "TH")
}

fn is_year(run: &Run) -> bool {
    run.digits && run.text.len() == 4 && run.text.starts_with(['1', '2'])
}

/// The number of `run`: digits, or a Roman numeral up to 89. A longer one uses letters
/// that also name volumes (`v. C`), so it is not guessed.
fn number(run: &Run) -> Option<Whole> {
    if run.digits {
        return Some(Whole::new(&run.text));
    }
    let numeral = run.text.as_str();
    (1..90_u32)
        .find(|value| roman(*value) == numeral)
        .map(|value| Whole::new(&value.to_string()))
}

/// `value`, below 90, as a Roman numeral.
fn roman(mut value: u32) -> String {
    const SIGNS: [(u32, &str); 7] = [
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut text = String::new();
    for (worth, sign) in SIGNS {
        while value >= worth {
            text.push_str(sign);
            value -= worth;
        }
    }
    text
}

/// The components of `runs`, in order.
pub(super) fn read(runs: &[Run], scheme: ShelfScheme) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut rest = runs;
    while let Some((part, used)) = next(rest, &parts, scheme) {
        parts.push(part);
        rest = rest.get(used..).unwrap_or_default();
    }
    parts
}

/// The next component and how many runs it takes.
fn next(runs: &[Run], before: &[Part], scheme: ShelfScheme) -> Option<(Part, usize)> {
    let first = runs.first()?;
    let whole = || Whole::new(&first.text);
    if first.digits {
        return Some(match runs {
            _ if first.gap == Gap::Equals => (Part::Language(first.text.clone()), 1),
            [_, edition, ..] if is_edition(edition) => (Part::Edition(whole()), 2),
            [_, ordinal, edition, ..] if is_ordinal(ordinal) && is_edition(edition) => {
                (Part::Edition(whole()), 3)
            }
            [_, letters, ..] if is_year(first) && !letters.digits && letters.gap == Gap::None => {
                (Part::Year(whole(), letters.text.clone()), 2)
            }
            _ if is_year(first) => (Part::Year(whole(), String::new()), 1),
            _ => (Part::Number(whole()), 1),
        });
    }
    if let [_, second, ..] = runs {
        // `c1980` is a copyright year, not copy 1980.
        if first.text == "C" && second.gap == Gap::None && is_year(second) {
            return Some((Part::Year(Whole::new(&second.text), String::new()), 2));
        }
        if is_edition(first) && second.digits && !is_year(second) {
            return Some((Part::Edition(Whole::new(&second.text)), 2));
        }
        // `V2` may be a book number or a volume. A point or a small letter says it is a
        // label. So does a book number already read, except in the Library of Congress
        // classification, where a second one is usual.
        let labels = second.gap == Gap::Point
            || first.lower
            || (scheme != ShelfScheme::LibraryOfCongress
                && before.iter().any(|part| matches!(part, Part::Mark(_))));
        if let Some(kind) = label(&first.text).filter(|_| labels && second.gap != Gap::Equals)
            && let Some((numbered, used)) = numbered(runs.get(1..)?)
        {
            return Some((kind(numbered), used + 1));
        }
    }
    let mut chunks: Vec<Chunk> = Vec::new();
    for (at, run) in runs.iter().enumerate() {
        if at > 0 && run.gap != Gap::None {
            break;
        }
        chunks.push(if run.digits {
            Chunk::Decimal(run.text.clone())
        } else if at > 0 && !run.lower && run.text.starts_with('Z') {
            Chunk::Criticism(run.text.clone())
        } else {
            Chunk::Letters(run.text.clone())
        });
    }
    // The language of a translation: `S544s.P` stands right after `S544s`.
    if chunks.len() > 1
        && let Some(language) = language_letters(runs.get(chunks.len()..).unwrap_or_default())
    {
        chunks.push(Chunk::Letters(language.to_owned()));
    }
    let used = chunks.len();
    Some((Part::Mark(chunks), used))
}

/// The letters `runs` starts with, when they are the language of a translation, written
/// against a book number with a capital. Letters with a number of their own, as in `.V2` or
/// `.E85`, are a volume or another book number.
fn language_letters(runs: &[Run]) -> Option<&str> {
    let (first, after) = runs.split_first()?;
    let numbered = after
        .first()
        .is_some_and(|run| run.digits && matches!(run.gap, Gap::None | Gap::Point));
    (first.tight && !first.digits && !first.lower && !numbered).then_some(first.text.as_str())
}

/// The number after a label, with its letters or the end of its range.
fn numbered(runs: &[Run]) -> Option<(Numbered, usize)> {
    let first = runs.first()?;
    let mut found = Numbered {
        number: number(first)?,
        suffix: String::new(),
        until: None,
    };
    let mut used = 1;
    if let Some(letters) = runs
        .get(used)
        .filter(|run| run.gap == Gap::None && !run.digits)
    {
        found.suffix.clone_from(&letters.text);
        used += 1;
    }
    if let Some(until) = runs
        .get(used)
        .filter(|run| run.gap == Gap::Range)
        .and_then(number)
    {
        found.until = Some(until);
        used += 1;
    }
    Some((found, used))
}
