// SPDX-License-Identifier: GPL-3.0-or-later
//! The code on a serial's cover: the ISSN in its EAN-13 and the add-on that tells which
//! issue it is (docs/specs/serials/receiving.md, items 31 to 33).

use std::fmt;

use jiff::civil::Date;

use super::frequency::{FrequencyRule, TimeUnit};
use super::numbering::{CounterDisplay, NumberingPattern, Slot};

/// What an EAN-13 that carries an ISSN starts with.
const PREFIX: &str = "977";
/// Digits of an EAN-13.
const EAN_DIGITS: usize = 13;
/// What a reader may send between the EAN-13 and its add-on (item 32).
const SEPARATORS: [char; 3] = [' ', '-', '+'];

/// An ISSN with a right check digit, kept as its eight characters without the hyphen.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Issn(String);

impl Issn {
    /// The ISSN of its first seven digits, with the check digit they give.
    fn of_digits(first7: &str) -> Option<Self> {
        if first7.len() != 7 {
            return None;
        }
        let sum = first7
            .chars()
            .zip((2..=8).rev())
            .map(|(digit, weight)| digit.to_digit(10).map(|digit| digit * weight))
            .sum::<Option<u32>>()?;
        let check = match (11 - sum % 11) % 11 {
            10 => 'X',
            digit => char::from_digit(digit, 10)?,
        };
        Some(Self(format!("{first7}{check}")))
    }

    /// The ISSN `text` is, with or without its hyphen; `None` when it is not one or its
    /// check digit is wrong.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let compact = match text.split_once('-') {
            Some((left, right)) if left.len() == 4 => format!("{left}{right}"),
            Some(_) => return None,
            None => text.to_owned(),
        };
        let first7 = compact.get(..7)?;
        Self::of_digits(first7).filter(|issn| issn.0.eq_ignore_ascii_case(&compact))
    }

    /// Its eight characters, as identifiers are compared.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Issn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (left, right) = self.0.split_at(4);
        write!(f, "{left}-{right}")
    }
}

/// The smaller code beside the EAN-13.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddOn {
    /// Two digits: the month, the ISO week or the issue of the year.
    Two(u8),
    /// Five digits: the edition's number.
    Five(u32),
}

impl AddOn {
    /// The add-on in `digits`: exactly two or five of them.
    fn read(digits: &str) -> Option<Self> {
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        match digits.len() {
            2 => digits.parse().ok().map(Self::Two),
            5 => digits.parse().ok().map(Self::Five),
            _ => None,
        }
    }
}

impl fmt::Display for AddOn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Two(value) => write!(f, "{value:02}"),
            Self::Five(value) => write!(f, "{value:05}"),
        }
    }
}

/// What a cover's code says: the title, and perhaps the issue.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CoverCode {
    /// The title's ISSN.
    pub issn: Issn,
    /// The add-on, when the cover has one and the reader sends it.
    pub add_on: Option<AddOn>,
}

impl CoverCode {
    /// The code read from a cover's barcode: an EAN-13 with the ISSN's prefix and its
    /// check digit right, and its add-on (items 31 and 32). `None` for anything else.
    #[must_use]
    pub fn barcode(text: &str) -> Option<Self> {
        let text = text.trim();
        let ean = text.get(..EAN_DIGITS)?;
        if !ean.starts_with(PREFIX) || !ean_is_right(ean) {
            return None;
        }
        let issn = Issn::of_digits(ean.get(3..10)?)?;
        let rest = text
            .get(EAN_DIGITS..)?
            .trim_start_matches(SEPARATORS.as_slice());
        let add_on = if rest.is_empty() {
            None
        } else {
            Some(AddOn::read(rest)?)
        };
        Some(Self { issn, add_on })
    }

    /// The code read from a cover's barcode, or an ISSN typed by hand with its add-on
    /// after a space, if any (item 32).
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        Self::barcode(text).or_else(|| {
            let mut words = text.split_whitespace();
            let issn = Issn::read(words.next()?)?;
            let add_on = match words.next() {
                None => None,
                Some(digits) => Some(AddOn::read(digits)?),
            };
            words.next().is_none().then_some(Self { issn, add_on })
        })
    }
}

/// Whether `ean` is thirteen digits, the last one their check digit.
fn ean_is_right(ean: &str) -> bool {
    let digits: Option<Vec<u8>> = ean
        .chars()
        .map(|digit| {
            digit
                .to_digit(10)
                .and_then(|digit| u8::try_from(digit).ok())
        })
        .collect();
    digits
        .as_deref()
        .and_then(<[u8]>::split_last)
        .is_some_and(|(check, body)| crate::symbology::ean13_check_digit(body) == *check)
}

/// What an add-on is compared with: one issue of a subscription.
#[derive(Debug, Clone, Copy)]
pub struct CoverIssue<'a> {
    /// The subscription's numbering pattern, when it is known.
    pub pattern: Option<&'a NumberingPattern>,
    /// The subscription's frequency, when it is known.
    pub frequency: Option<FrequencyRule>,
    /// The counters' values that number the issue.
    pub values: [i64; 3],
    /// Its number as staff typed it, if they did.
    pub typed: Option<&'a str>,
    /// Its published date, else its planned one.
    pub date: Option<Date>,
}

/// How far an add-on names an issue (item 33).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Naming {
    /// It is another issue's.
    No,
    /// Its number agrees and its date does not: a person decides.
    Perhaps,
    /// It is this issue's.
    Names,
}

impl CoverIssue<'_> {
    /// How far `add_on` names this issue (item 33).
    #[must_use]
    pub fn named_by(&self, add_on: AddOn) -> Naming {
        match add_on {
            AddOn::Two(value) if self.date.is_some_and(|date| self.period(date) == value) => {
                Naming::Names
            }
            AddOn::Two(value) if self.is_number(i64::from(value)) => {
                if self.date.is_some() {
                    Naming::Perhaps
                } else {
                    Naming::Names
                }
            }
            AddOn::Five(value) if self.is_number(i64::from(value)) => Naming::Names,
            AddOn::Two(_) | AddOn::Five(_) => Naming::No,
        }
    }

    /// The two digits publishers give an issue dated `date`: its ISO week when the serial
    /// comes out by day or by week, else its month (item 33.1).
    fn period(&self, date: Date) -> u8 {
        let unit = match self.frequency {
            Some(
                FrequencyRule::IssuesPerUnit { unit, .. } | FrequencyRule::OneEvery { unit, .. },
            ) => Some(unit),
            Some(FrequencyRule::Irregular) | None => None,
        };
        // A week or a month is never negative.
        match unit {
            Some(TimeUnit::Day | TimeUnit::Week) => date.iso_week_date().week().unsigned_abs(),
            Some(TimeUnit::Month | TimeUnit::Year) | None => date.month().unsigned_abs(),
        }
    }

    /// Whether `number` is the issue's number: the value of a counter that moves at every
    /// issue and prints as a number (item 33.4).
    fn is_number(&self, number: i64) -> bool {
        let Some(pattern) = self.pattern else {
            return false;
        };
        let counted = Slot::ALL.into_iter().zip(self.values).any(|(slot, value)| {
            value == number
                && pattern.names(slot)
                && pattern.counter(slot).is_some_and(|counter| {
                    counter.every == 1 && counter.display == CounterDisplay::Number
                })
        });
        counted
            && self.typed.is_none_or(|typed| {
                typed
                    .split(|c: char| !c.is_ascii_digit())
                    .any(|run| run.parse() == Ok(number))
            })
    }
}

#[cfg(test)]
#[path = "cover_code_tests.rs"]
mod tests;
