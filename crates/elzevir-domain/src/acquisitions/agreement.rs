// SPDX-License-Identifier: GPL-3.0-or-later
//! The dates of an agreement about electronic resources: its periods, and what the library
//! is warned of (docs/specs/acquisitions/electronic-resources.md, items 5 to 7 and 13).

use jiff::civil::Date;
use jiff::{Span, Unit};
use serde::{Deserialize, Serialize};

/// Most periods of an agreement.
pub const MAX_PERIODS: usize = 50;

/// Most days before a date that the library may choose to be warned.
pub const MAX_NOTICE_DAYS: u16 = 365;

/// How many days before a date the library is warned, until it chooses.
pub const NOTICE_DAYS: u16 = 60;

/// Where an agreement stands (item 5).
///
/// Koha: `erm_agreements.status`, from `ERM_AGREEMENT_STATUS`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgreementState {
    /// Being negotiated.
    #[default]
    Negotiating,
    /// In force.
    Active,
    /// Closed.
    Closed,
}

impl AgreementState {
    /// Every one, in the order the page offers them.
    pub const ALL: [Self; 3] = [Self::Negotiating, Self::Active, Self::Closed];

    /// The name it is stored and sent by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Negotiating => "negotiating",
            Self::Active => "active",
            Self::Closed => "closed",
        }
    }

    /// The one called `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// What the library means to do when the agreement ends (item 6).
///
/// Koha: `erm_agreements.renewal_priority`, from `ERM_AGREEMENT_RENEWAL_PRIORITY`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RenewalIntent {
    /// Nobody said.
    #[default]
    Unsaid,
    /// To be looked at before the day.
    Review,
    /// To be renewed.
    Renew,
    /// To be cancelled.
    Cancel,
}

impl RenewalIntent {
    /// Every one, in the order the page offers them.
    pub const ALL: [Self; 4] = [Self::Unsaid, Self::Review, Self::Renew, Self::Cancel];

    /// The name it is stored and sent by.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unsaid => "unsaid",
            Self::Review => "review",
            Self::Renew => "renew",
            Self::Cancel => "cancel",
        }
    }

    /// The one called `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }
}

/// The days of one period of an agreement (item 7).
///
/// Koha: `erm_agreement_periods`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodDays {
    /// The first day.
    pub start: Date,
    /// The last day; `None` when it never ends.
    pub end: Option<Date>,
    /// The last day to tell the vendor that it is not renewed.
    pub notice_by: Option<Date>,
}

/// Why the periods of an agreement are not taken. The number is the period's, from 1, in
/// the order they were typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum PeriodRefusal {
    /// It ends before it starts.
    #[error("the period {0} ends before it starts")]
    EndsBeforeStart(usize),
    /// The day of the notice comes after its last day.
    #[error("the notice of the period {0} is due after its end")]
    NoticeAfterEnd(usize),
    /// It shares a day with another.
    #[error("the periods {0} and {1} share a day")]
    Overlap(usize, usize),
    /// There are more than [`MAX_PERIODS`].
    #[error("an agreement takes at most {MAX_PERIODS} periods")]
    TooMany,
}

/// Checks the periods of one agreement (item 7).
///
/// # Errors
/// The first [`PeriodRefusal`] found.
pub fn check_periods(periods: &[PeriodDays]) -> Result<(), PeriodRefusal> {
    if periods.len() > MAX_PERIODS {
        return Err(PeriodRefusal::TooMany);
    }
    for (number, period) in (1..).zip(periods) {
        if period.end.is_some_and(|end| end < period.start) {
            return Err(PeriodRefusal::EndsBeforeStart(number));
        }
        if let (Some(notice), Some(end)) = (period.notice_by, period.end)
            && notice > end
        {
            return Err(PeriodRefusal::NoticeAfterEnd(number));
        }
    }
    let mut sorted: Vec<(usize, &PeriodDays)> = (1..).zip(periods).collect();
    sorted.sort_by_key(|(number, period)| (period.start, *number));
    for ((first, before), (second, after)) in sorted.iter().zip(sorted.iter().skip(1)) {
        if before.end.is_none_or(|end| end >= after.start) {
            return Err(PeriodRefusal::Overlap(
                *first.min(second),
                *first.max(second),
            ));
        }
    }
    Ok(())
}

/// What the library is warned of (item 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgreementWarning {
    /// The notice to the vendor is due by this day, in so many days.
    Notice {
        /// The last day to give it.
        by: Date,
        /// How many days are left; 0 on the day.
        days: i32,
    },
    /// The last day to give notice went by, and the period is not over.
    NoticePassed {
        /// The day it was.
        by: Date,
    },
    /// The last period ends on this day, and none follows.
    Ending {
        /// Its last day.
        on: Date,
        /// How many days are left; 0 on the day.
        days: i32,
    },
    /// The last period is over and the agreement is still active.
    Ended {
        /// Its last day.
        on: Date,
    },
}

impl AgreementWarning {
    /// The day it is about.
    #[must_use]
    pub const fn day(self) -> Date {
        match self {
            Self::Notice { by, .. } | Self::NoticePassed { by } => by,
            Self::Ending { on, .. } | Self::Ended { on } => on,
        }
    }
}

/// What an agreement warns of on `today`, soonest first, with `notice_days` of the library's
/// choice (item 13). Koha keeps these dates and reads them nowhere.
#[must_use]
pub fn agreement_warnings(
    (state, intent): (AgreementState, RenewalIntent),
    periods: &[PeriodDays],
    today: Date,
    notice_days: u16,
) -> Vec<AgreementWarning> {
    if state != AgreementState::Active {
        return Vec::new();
    }
    let within = |day: Date| (0..=i32::from(notice_days)).contains(&days_to(today, day));
    let mut warnings = Vec::new();
    for period in periods {
        // Nothing is left to say of a period that is over.
        let is_over = period.end.is_some_and(|end| end < today);
        if let Some(by) = period.notice_by.filter(|_| !is_over) {
            if within(by) {
                let days = days_to(today, by);
                warnings.push(AgreementWarning::Notice { by, days });
            } else if by < today {
                warnings.push(AgreementWarning::NoticePassed { by });
            }
        }
    }
    let last = periods
        .iter()
        .max_by_key(|period| (period.end.is_none(), period.end, period.start));
    if let Some(on) = last.and_then(|period| period.end) {
        if on < today {
            warnings.push(AgreementWarning::Ended { on });
        } else if within(on) && intent != RenewalIntent::Cancel {
            let days = days_to(today, on);
            warnings.push(AgreementWarning::Ending { on, days });
        }
    }
    warnings.sort_by_key(|warning| warning.day());
    warnings
}

/// Whole days from `from` to `to`, negative when `to` came before.
fn days_to(from: Date, to: Date) -> i32 {
    // Two civil dates always differ by a number of days that fits.
    from.until((Unit::Day, to))
        .as_ref()
        .map_or(0, Span::get_days)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn period(start: Date, end: Option<Date>, notice_by: Option<Date>) -> PeriodDays {
        PeriodDays {
            start,
            end,
            notice_by,
        }
    }

    const ACTIVE: (AgreementState, RenewalIntent) = (AgreementState::Active, RenewalIntent::Unsaid);

    #[test]
    fn periods_do_not_share_a_day() {
        let year = |year| {
            period(
                date(year, 1, 1),
                Some(date(year, 12, 31)),
                Some(date(year, 10, 1)),
            )
        };
        assert_eq!(check_periods(&[year(2028), year(2027)]), Ok(()));
        assert_eq!(
            check_periods(&[
                year(2027),
                period(date(2027, 12, 31), None, None),
                year(2026)
            ]),
            Err(PeriodRefusal::Overlap(1, 2))
        );
        assert_eq!(
            check_periods(&[year(2028), period(date(2027, 1, 1), None, None)]),
            Err(PeriodRefusal::Overlap(1, 2)),
            "nothing starts after one that never ends"
        );
        assert_eq!(
            check_periods(&[
                year(2026),
                period(date(2027, 2, 1), Some(date(2027, 1, 1)), None)
            ]),
            Err(PeriodRefusal::EndsBeforeStart(2))
        );
        assert_eq!(
            check_periods(&[period(
                date(2027, 1, 1),
                Some(date(2027, 2, 1)),
                Some(date(2027, 2, 2))
            )]),
            Err(PeriodRefusal::NoticeAfterEnd(1))
        );
        assert_eq!(
            check_periods(&vec![year(2027); MAX_PERIODS + 1]),
            Err(PeriodRefusal::TooMany)
        );
    }

    #[test]
    fn the_notice_warns_from_the_days_chosen_until_the_day() {
        let periods = [period(
            date(2027, 1, 1),
            Some(date(2027, 12, 31)),
            Some(date(2027, 10, 1)),
        )];
        let on = |today| agreement_warnings(ACTIVE, &periods, today, 30);
        assert_eq!(on(date(2027, 8, 31)), []);
        let by = date(2027, 10, 1);
        assert_eq!(
            on(date(2027, 9, 1)),
            [AgreementWarning::Notice { by, days: 30 }]
        );
        assert_eq!(on(by), [AgreementWarning::Notice { by, days: 0 }]);
        assert_eq!(
            on(date(2027, 10, 2)),
            [AgreementWarning::NoticePassed { by }]
        );
        let end = date(2027, 12, 31);
        assert_eq!(
            on(date(2027, 12, 1)),
            [
                AgreementWarning::NoticePassed { by },
                AgreementWarning::Ending { on: end, days: 30 }
            ]
        );
        assert_eq!(
            on(date(2028, 1, 1)),
            [AgreementWarning::Ended { on: end }],
            "the notice of a period that is over is of no use"
        );
    }

    #[test]
    fn a_period_that_follows_or_never_ends_silences_the_end() {
        let ends = period(date(2027, 1, 1), Some(date(2027, 12, 31)), None);
        let today = date(2027, 12, 31);
        let next = period(date(2028, 1, 1), Some(date(2028, 12, 31)), None);
        assert_eq!(agreement_warnings(ACTIVE, &[next, ends], today, 60), []);
        let forever = period(date(2028, 1, 1), None, None);
        assert_eq!(agreement_warnings(ACTIVE, &[ends, forever], today, 60), []);
        assert_eq!(agreement_warnings(ACTIVE, &[], today, 60), []);
    }

    #[test]
    fn one_to_be_cancelled_warns_of_the_notice_and_one_not_active_of_nothing() {
        let by = date(2027, 11, 30);
        let periods = [period(date(2027, 1, 1), Some(date(2027, 12, 31)), Some(by))];
        let today = date(2027, 11, 20);
        let warned =
            |state, intent| agreement_warnings((state, intent), &periods, today, MAX_NOTICE_DAYS);
        assert_eq!(
            warned(AgreementState::Active, RenewalIntent::Cancel),
            [AgreementWarning::Notice { by, days: 10 }]
        );
        assert_eq!(warned(AgreementState::Closed, RenewalIntent::Unsaid), []);
        assert_eq!(
            warned(AgreementState::Negotiating, RenewalIntent::Unsaid),
            []
        );
    }
}
