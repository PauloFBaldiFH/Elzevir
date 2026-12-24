// SPDX-License-Identifier: GPL-3.0-or-later
//! The order of call numbers on the shelf, by classification scheme
//! (docs/specs/catalog/shelf-order.md).
//!
//! A call number is read into components that compare by the rule of the scheme, apart
//! from the text the label shows: a Dewey number digit by digit, a UDC number by the order
//! of its signs, a Library of Congress class as a whole number, a book number as a
//! decimal, a volume or a copy as a whole number. Every type here derives its order, so
//! the order is total: it never depends on the order the call numbers came in.

mod parts;
mod udc;

use std::cmp::Ordering;

use parts::{Part, Run, Whole};
use serde::{Deserialize, Serialize};
use udc::UdcStep;

/// The rule a call number is ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShelfScheme {
    /// Dewey Decimal Classification.
    Dewey,
    /// Universal Decimal Classification.
    Udc,
    /// Library of Congress Classification, and the NLM classification, which is written
    /// the same way.
    LibraryOfCongress,
    /// Any other scheme. Elzevir does not know its rule, so the call number is ordered as
    /// it is written, with numbers as whole numbers.
    Other,
}

impl ShelfScheme {
    /// The rule for the code of a classification source, such as `ddc`.
    #[must_use]
    pub fn from_code(code: &str) -> Self {
        match code.trim().to_ascii_lowercase().as_str() {
            "ddc" => Self::Dewey,
            "udc" => Self::Udc,
            "lcc" | "nlm" => Self::LibraryOfCongress,
            _ => Self::Other,
        }
    }

    /// The code [`Self::from_code`] reads back.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Dewey => "ddc",
            Self::Udc => "udc",
            Self::LibraryOfCongress => "lcc",
            Self::Other => "other",
        }
    }
}

/// How sure the place of a call number is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// The call number was read by the rule of its scheme.
    ByScheme,
    /// The scheme has no known rule, or the call number does not read by it. Its place is
    /// only the order of what is written, and no screen may present it as certain.
    AsWritten,
}

/// A call number read for the shelf. Comparing two of them gives their order.
///
/// What was not read by its scheme comes after everything that was. Two call numbers are
/// equal only when their text is the same but for spaces, so a tie is a shared call
/// number and its Items are ordered by the caller, by their identifier.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShelfMark {
    reading: Reading,
    /// The text with single spaces: the last thing compared, which keeps the punctuation,
    /// the zeroes and the capitals the components leave out.
    text: String,
}

/// What a call number was read as. The order of the variants is part of the rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Reading {
    /// Read by the rule of the scheme.
    ByScheme {
        /// The words before the class, such as `REF`.
        prefix: Vec<String>,
        /// The class; a collection of fiction may have none.
        class: Option<Class>,
        /// What follows the class.
        parts: Vec<Part>,
    },
    /// Letters and whole numbers in the order they are written.
    AsWritten(Vec<Written>),
}

/// A class number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// The digits, without the decimal point, which always follows the third.
    Dewey(String),
    /// The digits and signs.
    Udc(Vec<UdcStep>),
    /// The letters, the whole number and the decimals.
    LibraryOfCongress {
        letters: String,
        number: Whole,
        decimals: String,
    },
}

/// A piece of a call number with no known rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Written {
    Number(Whole),
    Letters(String),
}

impl ShelfMark {
    /// Reads `call_number` by the rule of `scheme`, or `None` when it is blank: an Item
    /// without a call number has no place on the shelf.
    #[must_use]
    pub fn read(call_number: &str, scheme: ShelfScheme) -> Option<Self> {
        let text = call_number.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return None;
        }
        let reading = by_scheme(&text, scheme).unwrap_or_else(|| {
            Reading::AsWritten(parts::runs(&text).iter().map(written).collect())
        });
        Some(Self { reading, text })
    }

    /// Whether the place comes from the rule of the scheme.
    #[must_use]
    pub fn placement(&self) -> Placement {
        match self.reading {
            Reading::ByScheme { .. } => Placement::ByScheme,
            Reading::AsWritten(_) => Placement::AsWritten,
        }
    }

    /// The call number, with single spaces.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// How two Items follow each other on a list to walk the shelves with: what the scheme
    /// places first, then what it does not, then what has no call number.
    #[must_use]
    pub fn walk(a: Option<&Self>, b: Option<&Self>) -> Ordering {
        let group = |mark: Option<&Self>| match mark.map(Self::placement) {
            Some(Placement::ByScheme) => 0,
            Some(Placement::AsWritten) => 1,
            None => 2,
        };
        group(a).cmp(&group(b)).then_with(|| a.cmp(&b))
    }
}

fn written(run: &Run) -> Written {
    if run.digits {
        Written::Number(Whole::new(&run.text))
    } else {
        Written::Letters(run.text.clone())
    }
}

/// The words a call number starts with.
struct Opening<'a> {
    /// Each word, folded.
    words: Vec<String>,
    /// Where the text goes on after the first word.
    after_first: &'a str,
    /// Where the text goes on after the last word.
    rest: &'a str,
    /// Whether the last word can only be the label of a number, as in `F ASS v. 2`.
    ends_in_label: bool,
}

/// Takes the leading words made of letters alone, such as `REF` or `YR DVD`.
fn opening(text: &str) -> Opening<'_> {
    let mut found = Opening {
        words: Vec::new(),
        after_first: text,
        rest: text,
        ends_in_label: false,
    };
    while let Some(token) = found.rest.split_whitespace().next() {
        let word = token.trim_end_matches(['.', ',', ';']);
        if word.is_empty() || !word.chars().all(char::is_alphabetic) {
            break;
        }
        let rest = found
            .rest
            .trim_start()
            .strip_prefix(token)
            .unwrap_or_default()
            .trim_start();
        let folded = parts::fold(word);
        found.ends_in_label = !found.words.is_empty()
            && parts::is_label(&folded)
            && (token.ends_with('.') || word.chars().all(char::is_lowercase));
        if found.words.is_empty() {
            found.after_first = rest;
        }
        found.words.push(folded);
        found.rest = rest;
    }
    found
}

/// Reads `text` by the rule of `scheme`, or `None` when it does not read by it.
fn by_scheme(text: &str, scheme: ShelfScheme) -> Option<Reading> {
    if scheme == ShelfScheme::Other {
        return None;
    }
    let Opening {
        mut words,
        after_first,
        rest,
        ends_in_label,
    } = opening(text);
    let starts_with_letter = rest.chars().next().is_none_or(char::is_alphabetic);
    let class = if ends_in_label {
        None
    } else if scheme == ShelfScheme::LibraryOfCongress {
        library_of_congress(&mut words, rest)
    } else if starts_with_letter {
        // `B869.3`: letters written against the class are its prefix. After another word
        // they are a book number instead, as in `F A848`.
        let number = rest
            .trim_start_matches(char::is_alphabetic)
            .trim_start_matches(['.', '/', ';', ',', '-']);
        let letters = rest.split(|c: char| !c.is_alphabetic()).next()?;
        if words.is_empty() && !letters.is_empty() {
            decimal(number, scheme)
                .filter(|(_, after)| !after.starts_with(char::is_alphabetic))
                .filter(|(class, _)| !matches!(class, Class::Udc(steps) if udc::has_letters(steps)))
                .inspect(|_| words.push(parts::fold(letters)))
        } else {
            None
        }
    } else {
        decimal(rest, scheme)
    };
    let (prefix, class, after) = match class {
        Some((class, after)) => (words, Some(class), after),
        // A number that is not a class of the scheme: the rule does not apply.
        None if !starts_with_letter && !ends_in_label => return None,
        // Fiction arranged by author, such as `F A848d`: one word, then the book number.
        None => {
            words.truncate(1);
            (words, None, after_first)
        }
    };
    Some(Reading::ByScheme {
        prefix,
        class,
        parts: parts::read(&parts::runs(after), scheme),
    })
}

/// A Dewey or UDC number at the start of `text`, and what follows it.
fn decimal(text: &str, scheme: ShelfScheme) -> Option<(Class, &str)> {
    if scheme == ShelfScheme::Udc {
        let (steps, after) = udc::read(text)?;
        return Some((Class::Udc(steps), after));
    }
    let (whole, mut after) = leading_digits(text);
    if whole.len() != 3 {
        return None;
    }
    let mut digits = whole.to_owned();
    if let Some((decimals, rest)) = decimals(after) {
        digits.push_str(decimals);
        after = rest;
    }
    // The marks where a library may cut the number short (`301.45/0973`) are not part of it.
    while let Some((more, rest)) = after
        .strip_prefix(['/', '\''])
        .map(leading_digits)
        .filter(|(more, _)| !more.is_empty())
    {
        digits.push_str(more);
        after = rest;
    }
    // Another point or a UDC sign: this is not a Dewey number.
    // A hyphen before a letter only separates the book number.
    let subdivided = after
        .strip_prefix('-')
        .is_some_and(|rest| !rest.starts_with(char::is_alphabetic));
    let foreign = subdivided
        || decimals(after).is_some()
        || after.starts_with(['(', '=', ':', '+', '"', '*']);
    (!foreign).then_some((Class::Dewey(digits), after))
}

/// A Library of Congress class: up to three letters, a whole number and its decimals. The
/// letters may stand apart from the number, and are then the last of `words`.
fn library_of_congress<'a>(words: &mut Vec<String>, rest: &'a str) -> Option<(Class, &'a str)> {
    let number = rest.trim_start_matches(char::is_alphabetic);
    let apart = number.len() == rest.len();
    let letters = if apart {
        words.last()?.clone()
    } else {
        parts::fold(rest.strip_suffix(number)?)
    };
    let (whole, mut after) = leading_digits(number);
    if whole.is_empty() || letters.len() > 3 || !letters.bytes().all(|b| b.is_ascii_uppercase()) {
        return None;
    }
    let mut fraction = "";
    if let Some((digits, rest)) = decimals(after) {
        fraction = digits;
        after = rest;
    }
    if decimals(after).is_some() || after.starts_with(char::is_alphabetic) {
        return None;
    }
    if apart {
        words.pop();
    }
    Some((
        Class::LibraryOfCongress {
            letters,
            number: Whole::new(whole),
            decimals: fraction.to_owned(),
        },
        after,
    ))
}

/// The digits `text` starts with, and what follows them.
fn leading_digits(text: &str) -> (&str, &str) {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text.split_at(end)
}

/// The digits after a point `text` starts with, and what follows them.
fn decimals(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix('.')
        .map(leading_digits)
        .filter(|(digits, _)| !digits.is_empty())
}

#[cfg(test)]
mod tests;
