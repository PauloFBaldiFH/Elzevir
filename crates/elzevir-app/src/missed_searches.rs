// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public searched for and did not find, without anyone who searched
//! (docs/specs/opac/searches-without-result.md). Koha has no equivalent.
//!
//! The page counts in memory, and the server writes the counts from time to time, so a
//! public search never becomes a write. What is kept is the words as they compare, the day
//! and how many times. Words that look like a document, a phone or an e-mail address are
//! never counted.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};

use elzevir_domain::catalog::isbn13;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::authority_duplicates::folded;
use crate::staff::{Permission, StaffId};

/// How many different terms one day keeps (item 8): a robot that searches at random fills
/// a day, and never the database.
pub const TERMS_PER_DAY: usize = 500;

/// How many times a term was searched before staff see it (item 7): a term searched once
/// may be somebody's own name.
pub const SHOWN_FROM: u64 = 2;

/// How many days the counts and the marks are kept, the library's choice (item 19), from 0,
/// which counts nothing, to [`KeptDays::MOST`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct KeptDays(u16);

impl KeptDays {
    /// A year: a term older than that says little of what to buy today.
    pub const MOST: u16 = 365;

    /// The period of `days`; `None` above [`Self::MOST`].
    #[must_use]
    pub const fn new(days: u16) -> Option<Self> {
        if days <= Self::MOST {
            Some(Self(days))
        } else {
            None
        }
    }

    /// How many days; 0 counts nothing.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// The first day kept on `today`; tomorrow when nothing is kept.
    #[must_use]
    pub fn first_day(self, today: Date) -> Date {
        match self.0 {
            0 => today.saturating_add(jiff::Span::new().days(1)),
            days => today.saturating_sub(jiff::Span::new().days(i32::from(days))),
        }
    }
}

impl Default for KeptDays {
    /// Half a year, while the library does not choose.
    fn default() -> Self {
        Self(180)
    }
}

/// More days than [`KeptDays::MOST`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{0} days is more than the searches without a result are kept")]
pub struct TooManyDays(pub u16);

impl TryFrom<u16> for KeptDays {
    type Error = TooManyDays;

    fn try_from(days: u16) -> Result<Self, TooManyDays> {
        Self::new(days).ok_or(TooManyDays(days))
    }
}

impl From<KeptDays> for u16 {
    fn from(days: KeptDays) -> Self {
        days.0
    }
}

/// The shortest and the longest term kept, in characters (item 5).
const LENGTH: std::ops::RangeInclusive<usize> = 3..=80;

/// From how many digits on a term looks like a document, a card or a phone (item 6).
const NUMBER_DIGITS: usize = 7;

/// For how long the same words again count as the same search (item 4): a page loaded
/// again, or somebody who tries twice.
const SAME_SEARCH: SignedDuration = SignedDuration::from_mins(10);

/// How many counts wait for the writer at most, when it cannot write for days.
const WAITING: usize = TERMS_PER_DAY * 4;

/// The words of a search as they are kept, lower case, without accents, with one space
/// between them; `None` when they are not kept (items 5 and 6).
#[must_use]
pub fn kept_form(text: &str) -> Option<String> {
    let term = folded(text);
    let term = term.trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    if !LENGTH.contains(&term.chars().count()) || term.chars().any(char::is_control) {
        return None;
    }
    if let Some(isbn) = whole_isbn(&term) {
        return Some(isbn);
    }
    let digits = term.chars().filter(|c| c.is_numeric()).count();
    let letters = term.chars().any(char::is_alphabetic);
    let address = term.contains('@') || term.contains("://") || term.starts_with("www.");
    (letters && digits < NUMBER_DIGITS && !address).then_some(term)
}

/// The ISBN-13 that is the whole term. Only thirteen digits that start with 978 or 979 and
/// have the right check digit pass: a phone or an ID number has ten or eleven digits, and
/// one in eleven would pass as an ISBN-10.
fn whole_isbn(term: &str) -> Option<String> {
    let digits: String = term.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    (digits.len() == 13 && digits.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| isbn13(&digits))
        .flatten()
}

/// How many times one term was searched without a result on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissedCount {
    /// The day, in the library's time zone.
    pub day: Date,
    /// The words, as [`kept_form`] gives them.
    pub term: String,
    /// How many searches.
    pub searches: u32,
}

/// `opac.keep_missed_searches`: adds the counts to the ones kept, and deletes the days
/// before `before`. The audit log keeps that it ran and nothing of what it wrote (item 10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepMissedSearches {
    /// The counts since the last time.
    pub counts: Vec<MissedCount>,
    /// The first day still kept.
    pub before: Date,
}

/// A change of what is kept of the searches without a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MissedSearchCommand {
    /// Adds the counts of the running server.
    Keep(KeepMissedSearches),
    /// Forgets a term and stops counting it (item 17).
    MarkNoise {
        /// The words, as they are kept.
        term: String,
        /// The day of the mark, which expires like a count.
        on: Date,
    },
    /// Counts a term marked as noise again (item 17).
    CountAgain {
        /// The words, as they are kept.
        term: String,
    },
}

impl MissedSearchCommand {
    /// The command's name in the audit log, whose payload is always empty (items 10 and 18).
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Keep(_) => "opac.keep_missed_searches",
            Self::MarkNoise { .. } => "opac.mark_missed_noise",
            Self::CountAgain { .. } => "opac.count_missed_again",
        }
    }

    /// Who keeps the portal marks the noise (item 12); the server keeps the counts itself.
    #[must_use]
    pub const fn permission(&self) -> Permission {
        match self {
            Self::Keep(_) => Permission::System,
            Self::MarkNoise { .. } | Self::CountAgain { .. } => Permission::NewsAndPages,
        }
    }
}

/// A term marked as noise, and the day it was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoiseTerm {
    /// The words, as they are kept.
    pub term: String,
    /// The day of the mark.
    pub marked: Date,
}

/// A term the public did not find, over a period.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissedTerm {
    /// The words, as they are kept.
    pub term: String,
    /// How many searches in the period, [`SHOWN_FROM`] at least.
    pub searches: u64,
    /// On how many days.
    pub days: u64,
    /// The last of those days.
    pub last: Date,
}

/// The terms the public did not find cannot be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("cannot read the searches without a result: {0}")]
pub struct MissedSearchesError(pub String);

/// Why the list could not change.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MissedSearchFailed {
    /// The account may not change it.
    #[error("not permitted")]
    NotPermitted,
    /// The writer is busy, or storage failed.
    #[error("the searches without a result are unavailable")]
    Unavailable,
}

/// Reads what the public searched for and did not find, and marks noise.
pub trait MissedSearchBook: Send + Sync {
    /// Marks `term` as noise on `on`, or counts it again when `on` is `None`, on behalf of
    /// `actor`; the call blocks until the writer answers.
    ///
    /// # Errors
    ///
    /// [`MissedSearchFailed`].
    fn set_noise(
        &self,
        actor: StaffId,
        term: String,
        on: Option<Date>,
    ) -> Result<(), MissedSearchFailed>;

    /// The terms marked as noise, in alphabetical order.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn noise_terms(&self) -> Result<Vec<NoiseTerm>, MissedSearchesError>;

    /// The terms searched [`SHOWN_FROM`] times or more since `since`, the most searched
    /// first, and how many there are.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn missed_terms(
        &self,
        since: Date,
        skip: usize,
        limit: usize,
    ) -> Result<(Vec<MissedTerm>, usize), MissedSearchesError>;

    /// The oldest day kept, of a count or of a mark, to know whether there is something past its period.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn oldest_missed_day(&self) -> Result<Option<Date>, MissedSearchesError>;

    /// How many terms have a count or a mark before `day`, which a shorter period would
    /// delete.
    ///
    /// # Errors
    ///
    /// Storage failures.
    fn missed_before(&self, day: Date) -> Result<u64, MissedSearchesError>;
}

/// The counts of the running server that were not written yet.
#[derive(Debug, Default)]
pub struct MissedSearches(Mutex<Counting>);

#[derive(Debug, Default)]
struct Counting {
    /// The day being counted.
    today: Option<Date>,
    /// When each term of the day was last searched.
    searched: HashMap<String, Timestamp>,
    waiting: BTreeMap<(Date, String), u32>,
}

impl MissedSearches {
    /// Counts a search for `text` that found nothing at `now`; says whether it counted.
    pub fn note(&self, text: &str, now: Timestamp, zone: &TimeZone) -> bool {
        let Some(term) = kept_form(text) else {
            return false;
        };
        let day = now.to_zoned(zone.clone()).date();
        let mut counting = self.counting();
        if counting.today != Some(day) {
            counting.today = Some(day);
            counting.searched.clear();
        }
        match counting.searched.get(&term) {
            Some(last) if now.duration_since(*last) < SAME_SEARCH => return false,
            None if counting.searched.len() >= TERMS_PER_DAY => return false,
            _ => {}
        }
        counting.searched.insert(term.clone(), now);
        counting.add(day, term, 1);
        true
    }

    /// The counts not written yet, which leave the memory.
    #[must_use]
    pub fn take(&self) -> Vec<MissedCount> {
        std::mem::take(&mut self.counting().waiting)
            .into_iter()
            .map(|((day, term), searches)| MissedCount {
                day,
                term,
                searches,
            })
            .collect()
    }

    /// Puts back what could not be written, for the next time.
    pub fn put_back(&self, counts: Vec<MissedCount>) {
        let mut counting = self.counting();
        for count in counts {
            counting.add(count.day, count.term, count.searches);
        }
    }

    /// A panic while counting loses nothing that matters: the counts stay usable.
    fn counting(&self) -> MutexGuard<'_, Counting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Counting {
    fn add(&mut self, day: Date, term: String, searches: u32) {
        let full = self.waiting.len() >= WAITING;
        match self.waiting.entry((day, term)) {
            Entry::Occupied(mut held) => {
                let total = held.get().saturating_add(searches);
                held.insert(total);
            }
            Entry::Vacant(free) if !full => {
                free.insert(searches);
            }
            Entry::Vacant(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    #[test]
    fn words_are_kept_as_they_compare() {
        assert_eq!(
            kept_form("  Memórias   PÓSTUMAS. "),
            Some("memorias postumas".to_owned())
        );
        assert_eq!(kept_form("\"o cortiço\""), Some("o cortico".to_owned()));
        assert_eq!(
            kept_form("Fahrenheit 451"),
            Some("fahrenheit 451".to_owned())
        );
        // The ISBN of a book the library may buy; with a wrong check digit it is a number.
        assert_eq!(
            kept_form("978-85-359-0277-8"),
            Some("9788535902778".to_owned())
        );
        assert_eq!(kept_form("978-85-359-0277-5"), None);
    }

    #[test]
    fn what_may_name_somebody_is_not_kept() {
        for text in [
            // Fictional ID numbers, cards, phones and addresses.
            "111.444.777-35",
            "11144477735",
            "cpf 111.444.777-35 maria",
            "(71) 3232-1212",
            "+55 71 99999-1212",
            "71999991212",
            "000123",
            "1984",
            "maria@example.org",
            "Maria.Silva@example.org livro",
            "https://example.org/?token=abc",
            "www.example.org",
            // A number of ten digits that is also a valid ISBN-10.
            "8535902775",
            // Arabic-Indic digits are digits too.
            "٠١٢٣٤٥٦٧ a",
        ] {
            assert_eq!(kept_form(text), None, "{text}");
        }
        for text in ["", "  ", "ab", "...", &"a".repeat(81)] {
            assert_eq!(kept_form(text), None, "{text}");
        }
    }

    #[test]
    fn the_period_goes_from_nothing_to_a_year() {
        let today = date(2026, 12, 24);
        assert_eq!(KeptDays::new(366), None);
        let first = |days| KeptDays::new(days).unwrap().first_day(today);
        assert_eq!(first(0), date(2026, 12, 25), "not even today");
        assert_eq!(first(1), date(2026, 12, 23));
        assert_eq!(first(365), date(2025, 12, 24));
        // The registry gives the value in force while the library does not choose.
        let elzevir_data::policy_choice::ChoiceType::WholeNumber { koha_default } =
            elzevir_data::policy_choice::CatalogChoiceKey::MissedSearchDays
                .info()
                .value
        else {
            panic!("a number of days");
        };
        assert_eq!(u32::from(KeptDays::default().get()), koha_default);
    }

    #[test]
    fn it_counts_by_day_of_the_library() {
        let zone = TimeZone::fixed(jiff::tz::offset(-3));
        let missed = MissedSearches::default();
        assert!(missed.note("Dom Casmurro", at("2026-12-24T01:00:00Z"), &zone));
        assert!(!missed.note("dom casmurro.", at("2026-12-24T01:09:00Z"), &zone));
        assert!(missed.note("dom casmurro", at("2026-12-24T01:10:00Z"), &zone));
        assert!(missed.note("dom casmurro", at("2026-12-24T03:01:00Z"), &zone));
        assert!(!missed.note("111.444.777-35", at("2026-12-24T03:02:00Z"), &zone));
        let counts = missed.take();
        let seen: Vec<_> = counts
            .iter()
            .map(|count| (count.day, count.term.as_str(), count.searches))
            .collect();
        assert_eq!(
            seen,
            [
                (date(2026, 12, 23), "dom casmurro", 2),
                (date(2026, 12, 24), "dom casmurro", 1),
            ]
        );
        assert_eq!(missed.take(), []);
        missed.put_back(counts.clone());
        assert_eq!(missed.take(), counts, "what was not written waits");
    }

    #[test]
    fn a_robot_fills_a_day_and_no_more() {
        let missed = MissedSearches::default();
        let first = at("2026-12-24T10:00:00Z");
        for number in 0..TERMS_PER_DAY + 50 {
            missed.note(&format!("random {number}"), first, &TimeZone::UTC);
        }
        // A term of the day still counts, and the next day starts again.
        assert!(missed.note("random 7", at("2026-12-24T11:00:00Z"), &TimeZone::UTC));
        assert!(!missed.note("a real one", at("2026-12-24T11:00:00Z"), &TimeZone::UTC));
        assert_eq!(missed.take().len(), TERMS_PER_DAY);
        assert!(missed.note("a real one", at("2026-12-25T11:00:00Z"), &TimeZone::UTC));
    }
}
