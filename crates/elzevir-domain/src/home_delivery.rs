// SPDX-License-Identifier: GPL-3.0-or-later
//! Books taken to patrons at home: when they like to be visited, until when they agreed to it,
//! and the next day that fits (docs/specs/circulation/home-delivery.md).

use jiff::civil::{Date, Weekday};
use jiff::{Span, ToSpan as _};

/// Most weeks between two visits (item 3).
pub const MAX_WEEKS: u8 = 52;
/// For how many days a patron who comes from Koha waits to be asked (item 19).
pub const DAYS_TO_ASK: u16 = 90;
/// How many days before its end an agreement is told to be ending (item 7).
pub const ENDING_DAYS: u16 = 30;

/// How often a patron is visited (item 3).
///
/// Koha: `housebound_profile.frequency`, an authorised value of the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    /// Every so many weeks, from 1 to [`MAX_WEEKS`].
    Weeks(u8),
    /// Only when the patron asks.
    WhenAsked,
}

impl Frequency {
    /// The frequency of this many weeks; 0 is "only when the patron asks".
    #[must_use]
    pub const fn new(weeks: u8) -> Option<Self> {
        match weeks {
            0 => Some(Self::WhenAsked),
            1..=MAX_WEEKS => Some(Self::Weeks(weeks)),
            _ => None,
        }
    }

    /// The weeks, as they are kept; 0 when the patron asks.
    #[must_use]
    pub const fn weeks(self) -> u8 {
        match self {
            Self::Weeks(weeks) => weeks,
            Self::WhenAsked => 0,
        }
    }

    /// The one a library had in Koha (item 18).
    #[must_use]
    pub fn from_koha(code: &str) -> Self {
        if code == "EW" {
            Self::Weeks(1)
        } else {
            Self::WhenAsked
        }
    }
}

/// A part of a day (item 9).
///
/// Koha: `housebound_visit.day_segment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DayPart {
    /// The morning.
    Morning,
    /// The afternoon.
    Afternoon,
    /// The evening.
    Evening,
}

impl DayPart {
    /// Each of them, in the order of the day.
    pub const ALL: [Self; 3] = [Self::Morning, Self::Afternoon, Self::Evening];

    /// Its name in the database, which is Koha's.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Morning => "morning",
            Self::Afternoon => "afternoon",
            Self::Evening => "evening",
        }
    }

    /// The part of this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// The days of the week, as they are kept: 1 is Monday.
#[must_use]
pub fn weekday(number: i8) -> Option<Weekday> {
    Weekday::from_monday_one_offset(number).ok()
}

/// The day of the week a library had in Koha; `None` for any.
#[must_use]
pub fn weekday_from_koha(name: &str) -> Option<Weekday> {
    match name {
        "monday" => Some(Weekday::Monday),
        "tuesday" => Some(Weekday::Tuesday),
        "wednesday" => Some(Weekday::Wednesday),
        "thursday" => Some(Weekday::Thursday),
        "friday" => Some(Weekday::Friday),
        "saturday" => Some(Weekday::Saturday),
        "sunday" => Some(Weekday::Sunday),
        _ => None,
    }
}

/// The last day of an agreement given on `day` for this many months (item 5).
#[must_use]
pub fn kept_until(day: Date, months: u16) -> Date {
    day.saturating_add(i64::from(months).months())
}

/// The last day to ask whoever came from Koha on `day` (item 19).
#[must_use]
pub fn asked_until(day: Date) -> Date {
    day.saturating_add(i64::from(DAYS_TO_ASK).days())
}

/// The next day that fits a patron: the day of the week they like, so many weeks after the last
/// visit, and never before tomorrow (item 10).
#[must_use]
pub fn next_visit(
    preferred: Option<Weekday>,
    frequency: Frequency,
    last: Option<Date>,
    today: Date,
) -> Date {
    let tomorrow = today.saturating_add(1.day());
    let due = last.map(|last| last.saturating_add(Span::new().weeks(frequency.weeks())));
    // The week is that of the visit, whatever day it was made on.
    let from = match (due, preferred) {
        (Some(due), Some(_)) => {
            let into_week = due.weekday().to_monday_zero_offset();
            due.saturating_sub(i64::from(into_week).days())
        }
        (Some(due), None) => due,
        (None, _) => tomorrow,
    }
    .max(tomorrow);
    match preferred {
        Some(day) => {
            let ahead = from.weekday().until(day);
            from.saturating_add(i64::from(ahead).days())
        }
        None => from,
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn each_name_and_number_is_read_back() {
        for part in DayPart::ALL {
            assert_eq!(DayPart::from_name(part.name()), Some(part));
        }
        assert_eq!(DayPart::from_name("night"), None);
        for weeks in 0..=MAX_WEEKS {
            assert_eq!(Frequency::new(weeks).map(Frequency::weeks), Some(weeks));
        }
        assert_eq!(Frequency::new(MAX_WEEKS + 1), None);
        assert_eq!(weekday(7), Some(Weekday::Sunday));
        assert_eq!((weekday(0), weekday(8)), (None, None));
    }

    #[test]
    fn what_a_library_had_in_koha() {
        assert_eq!(Frequency::from_koha("EW"), Frequency::Weeks(1));
        assert_eq!(Frequency::from_koha("MONTHLY"), Frequency::WhenAsked);
        assert_eq!(weekday_from_koha("friday"), Some(Weekday::Friday));
        assert_eq!(weekday_from_koha("any"), None);
    }

    #[test]
    fn an_agreement_ends_after_its_months() {
        assert_eq!(kept_until(date(2027, 1, 31), 1), date(2027, 2, 28));
        assert_eq!(kept_until(date(2027, 1, 1), 12), date(2028, 1, 1));
        assert_eq!(asked_until(date(2027, 1, 1)), date(2027, 4, 1));
    }

    #[test]
    fn the_next_day_keeps_the_weeks_and_the_day_the_patron_likes() {
        // A Friday.
        let today = date(2027, 1, 1);
        let next = |day, weeks, last| next_visit(day, Frequency::new(weeks).unwrap(), last, today);
        assert_eq!(next(None, 1, None), date(2027, 1, 2));
        assert_eq!(next(Some(Weekday::Friday), 1, None), date(2027, 1, 8));
        // Two weeks after the last visit, though it was made on another day of its week.
        let last = Some(date(2026, 12, 30));
        assert_eq!(next(Some(Weekday::Tuesday), 2, last), date(2027, 1, 12));
        assert_eq!(next(None, 2, last), date(2027, 1, 13));
        // One that is long past starts again from tomorrow on.
        let long_past = Some(date(2026, 6, 2));
        assert_eq!(next(Some(Weekday::Tuesday), 1, long_past), date(2027, 1, 5));
        // Only when asked: the day they like, soon.
        assert_eq!(next(Some(Weekday::Monday), 0, last), date(2027, 1, 4));
    }

    proptest! {
        #[test]
        fn the_next_day_is_ahead_and_the_one_they_like(
            weeks in 0..=MAX_WEEKS,
            day in proptest::option::of(1_i8..=7),
            last in proptest::option::of(0_i64..800),
            today in 0_i64..800,
        ) {
            let start = date(2026, 1, 1);
            let today = start.saturating_add(today.days());
            let last = last.map(|days| start.saturating_add(days.days()));
            let preferred = day.and_then(weekday);
            let next = next_visit(preferred, Frequency::new(weeks).unwrap(), last, today);
            prop_assert!(next > today);
            if let Some(preferred) = preferred {
                prop_assert_eq!(next.weekday(), preferred);
            }
        }
    }
}
