// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a subscribed title can be read today, and which issues of it
//! (docs/specs/acquisitions/electronic-resources.md, section 8). Pure: today is an argument.

use jiff::Span;
use jiff::civil::Date;

use super::kbart::{Embargo, EmbargoSide, EmbargoUnit, Issue, ListedTitle, PartialDay};

/// What an agreement of the package says of the access.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Grant {
    /// Whether it is active.
    pub is_active: bool,
    /// Whether what was paid stays after its end.
    pub is_perpetual: bool,
    /// Its periods: the first and the last day of each, when it has them.
    pub periods: Vec<(Option<Date>, Option<Date>)>,
}

impl Grant {
    /// Whether it gives access on `day`.
    fn holds(&self, day: Date) -> bool {
        self.is_active
            && (self.periods.is_empty()
                || self.periods.iter().any(|(first, last)| {
                    first.is_none_or(|first| first <= day) && last.is_none_or(|last| day <= last)
                }))
    }

    /// The last day of what stays for ever, when it ended before `day`.
    fn kept_until(&self, day: Date) -> Option<Date> {
        let ended = self.periods.iter().filter_map(|(_, last)| *last);
        self.is_perpetual
            .then(|| ended.filter(|last| *last < day).max())
            .flatten()
    }
}

/// What gives access today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// All that is on the list of the package.
    Whole,
    /// Only what came out until this day, by a perpetual right.
    Until(Date),
}

/// What gives access to a package on `today`, by its agreements (items 36 and 37).
#[must_use]
pub fn right(is_in_use: bool, grants: &[Grant], today: Date) -> Option<Right> {
    if is_in_use && (grants.is_empty() || grants.iter().any(|grant| grant.holds(today))) {
        return Some(Right::Whole);
    }
    grants
        .iter()
        .filter_map(|grant| grant.kept_until(today))
        .max()
        .map(Right::Until)
}

/// The issues that can be read: from the first to the last, each when it is known.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coverage {
    /// The first issue.
    pub first: Issue,
    /// The last issue; empty when it goes on to this day.
    pub last: Issue,
}

/// The issues of `title` that `right` and the moving walls leave today; `None` when they
/// leave nothing (item 38).
#[must_use]
pub fn coverage(title: &ListedTitle, right: Right, today: Date) -> Option<Coverage> {
    let mut covers = Coverage {
        first: title.first.clone(),
        last: title.last.clone(),
    };
    if let Right::Until(day) = right {
        covers.end_by(day);
    }
    for wall in &title.embargo {
        let stands = wall_day(*wall, today)?;
        match wall.side {
            EmbargoSide::Oldest => covers.end_by(stands),
            EmbargoSide::Newest => covers.begin_at(stands),
        }
    }
    let first = covers.first.day.and_then(PartialDay::first);
    let last = covers.last.day.and_then(PartialDay::last);
    match (first, last) {
        (Some(first), Some(last)) if last < first => None,
        _ => Some(covers),
    }
}

impl Coverage {
    /// Ends it by `day`, when it goes beyond it: the volume and the number of the last issue
    /// are not known any more.
    fn end_by(&mut self, day: Date) {
        let last = self.last.day.and_then(PartialDay::last);
        if last.is_none_or(|last| last > day) {
            self.last = Issue {
                day: Some(PartialDay::Day(day)),
                ..Issue::default()
            };
        }
    }

    /// Begins it at `day`, when it starts before it.
    fn begin_at(&mut self, day: Date) {
        let first = self.first.day.and_then(PartialDay::first);
        if first.is_none_or(|first| first < day) {
            self.first = Issue {
                day: Some(PartialDay::Day(day)),
                ..Issue::default()
            };
        }
    }
}

/// The day where the wall stands today; `None` when it is out of the calendar.
fn wall_day(wall: Embargo, today: Date) -> Option<Date> {
    let length = i64::from(wall.length);
    let span = match wall.unit {
        EmbargoUnit::Days => Span::new().try_days(length),
        EmbargoUnit::Months => Span::new().try_months(length),
        EmbargoUnit::Years => Span::new().try_years(length),
    };
    today.checked_sub(span.ok()?).ok()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use proptest::prelude::*;

    use super::*;

    fn grant(first: Date, last: Option<Date>) -> Grant {
        Grant {
            is_active: true,
            is_perpetual: false,
            periods: vec![(Some(first), last)],
        }
    }

    fn title(first: &str, last: &str, embargo: &str) -> ListedTitle {
        let issue = |text: &str| Issue {
            day: PartialDay::read(text),
            ..Issue::default()
        };
        ListedTitle {
            first: issue(first),
            last: issue(last),
            embargo: Embargo::read(embargo).unwrap(),
            ..ListedTitle::default()
        }
    }

    #[test]
    fn the_day_after_the_end_nothing_is_left() {
        let year = grant(date(2026, 1, 1), Some(date(2026, 12, 31)));
        let on = |today| right(true, std::slice::from_ref(&year), today);
        assert_eq!(on(date(2025, 12, 31)), None);
        assert_eq!(on(date(2026, 1, 1)), Some(Right::Whole));
        assert_eq!(on(date(2026, 12, 31)), Some(Right::Whole));
        assert_eq!(on(date(2027, 1, 1)), None);
    }

    #[test]
    fn a_package_without_agreement_gives_access_while_in_use() {
        let today = date(2027, 3, 10);
        assert_eq!(right(true, &[], today), Some(Right::Whole));
        assert_eq!(right(false, &[], today), None);
        let negotiating = Grant::default();
        assert_eq!(right(true, &[negotiating], today), None);
    }

    #[test]
    fn a_perpetual_right_keeps_what_was_paid() {
        let paid = Grant {
            is_perpetual: true,
            ..grant(date(2020, 1, 1), Some(date(2024, 12, 31)))
        };
        let today = date(2027, 3, 10);
        let kept = Some(Right::Until(date(2024, 12, 31)));
        assert_eq!(right(true, std::slice::from_ref(&paid), today), kept);
        // Also when the package is out of use, or the agreement closed.
        let closed = Grant {
            is_active: false,
            ..paid.clone()
        };
        assert_eq!(right(false, &[closed], today), kept);
        // Another agreement that holds the day gives all of it.
        let renewed = grant(date(2027, 1, 1), None);
        assert_eq!(right(true, &[paid, renewed], today), Some(Right::Whole));
        // Issues that began after what was paid are not in it.
        let late = title("2025", "", "");
        assert_eq!(
            coverage(&late, Right::Until(date(2024, 12, 31)), today),
            None
        );
    }

    #[test]
    fn a_moving_wall_moves_with_the_day() {
        let but_the_last_year = title("1998-05", "", "P1Y");
        let read = coverage(&but_the_last_year, Right::Whole, date(2027, 3, 10)).unwrap();
        let end = |covers: &Coverage| covers.last.day.and_then(PartialDay::last);
        assert_eq!(end(&read), Some(date(2026, 3, 10)));
        let next = coverage(&but_the_last_year, Right::Whole, date(2027, 3, 11)).unwrap();
        assert_eq!(end(&next), Some(date(2026, 3, 11)));
        let only_the_last_year = title("1998-05", "", "R1Y");
        let read = coverage(&only_the_last_year, Right::Whole, date(2027, 3, 10)).unwrap();
        let first = read.first.day.and_then(PartialDay::first);
        assert_eq!((first, end(&read)), (Some(date(2026, 3, 10)), None));
    }

    proptest! {
        /// No right and no wall ever gives an issue outside the list of the vendor.
        #[test]
        fn nothing_is_given_beyond_the_list(
            first in 1990_i16..2030, length in 0_i16..30, until in 1990_i16..2030,
            wall in 1_u16..40, side in any::<bool>(), today in 2000_i16..2040,
        ) {
            let (from, to) = (format!("{first}"), format!("{}", first + length));
            let title = title(&from, &to, &format!("{}{wall}Y", if side { 'P' } else { 'R' }));
            for right in [Right::Whole, Right::Until(date(until, 6, 30))] {
                if let Some(covers) = coverage(&title, right, date(today, 6, 15)) {
                    let begins = covers.first.day.and_then(PartialDay::first).unwrap();
                    let ends = covers.last.day.and_then(PartialDay::last).unwrap();
                    prop_assert!(begins >= date(first, 1, 1) && ends <= date(first + length, 12, 31));
                    prop_assert!(begins <= ends);
                }
            }
        }
    }
}
