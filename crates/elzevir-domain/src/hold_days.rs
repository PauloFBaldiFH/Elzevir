// SPDX-License-Identifier: GPL-3.0-or-later
//! The first and the last day of a hold: who may choose them, and what a hold for a later day
//! does before that day (docs/specs/circulation/holds.md, items 3b and 9a).

use jiff::civil::Date;

use crate::hold::QueueState;

/// The days the hold form of the OPAC asks for and does not go on without (Koha:
/// `OPACMandatoryHoldDates`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredHoldDays {
    /// Neither: both may stay empty.
    None,
    /// The first day.
    Start,
    /// The last day.
    End,
    /// Both.
    Both,
}

impl RequiredHoldDays {
    /// The name the registry gives it; Koha leaves the first one empty.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "OFF",
            Self::Start => "start",
            Self::End => "end",
            Self::Both => "both",
        }
    }

    /// The value with this name.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"OFF" => Some(Self::None),
            b"start" => Some(Self::Start),
            b"end" => Some(Self::End),
            b"both" => Some(Self::Both),
            _ => None,
        }
    }
}

/// What whoever places a hold may and must say about its days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HoldDaysRules {
    /// The hold may enter the queue on a later day.
    pub may_start_later: bool,
    /// The first day must be given.
    pub start_required: bool,
    /// The last day must be given.
    pub end_required: bool,
}

/// Why the days of a hold were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HoldDaysRefusal {
    /// The last day has already gone by.
    #[error("the last day {0} is in the past")]
    LastDayPast(Date),
    /// The first day has already gone by.
    #[error("the first day {0} is in the past")]
    FirstDayPast(Date),
    /// The library takes no hold for a later day from whoever asked.
    #[error("holds for a later day are not allowed")]
    LaterDayNotAllowed,
    /// The last day comes before the first.
    #[error("the last day {last} comes before the first day {first}")]
    LastBeforeFirst {
        /// The first day asked for.
        first: Date,
        /// The last day asked for.
        last: Date,
    },
    /// The library asks for the first day.
    #[error("the first day is missing")]
    FirstDayMissing,
    /// The library asks for the last day.
    #[error("the last day is missing")]
    LastDayMissing,
}

/// Checks the days asked for on `today`, and gives the day the hold enters the queue when it
/// is a later one.
///
/// Koha: `reserve/request.tt` and `opac-reserve.tt`, whose date fields take no such day; its
/// server checks nothing more than whether a later day is allowed at all
/// (`Koha::REST::V1::Holds::add`).
///
/// # Errors
/// The first [`HoldDaysRefusal`] that applies.
pub fn check_days(
    rules: HoldDaysRules,
    today: Date,
    (first, last): (Option<Date>, Option<Date>),
) -> Result<Option<Date>, HoldDaysRefusal> {
    match first {
        None if rules.start_required => return Err(HoldDaysRefusal::FirstDayMissing),
        Some(first) if first < today => return Err(HoldDaysRefusal::FirstDayPast(first)),
        Some(first) if first > today && !rules.may_start_later => {
            return Err(HoldDaysRefusal::LaterDayNotAllowed);
        }
        _ => {}
    }
    let Some(last) = last else {
        return if rules.end_required {
            Err(HoldDaysRefusal::LastDayMissing)
        } else {
            Ok(first.filter(|first| *first > today))
        };
    };
    if last < today {
        return Err(HoldDaysRefusal::LastDayPast(last));
    }
    match first {
        Some(first) if last < first => Err(HoldDaysRefusal::LastBeforeFirst { first, last }),
        _ => Ok(first.filter(|first| *first > today)),
    }
}

/// The last first day a hold may have to count already on `today`, `ahead` days before it.
#[must_use]
pub fn counted_until(today: Date, ahead: u32) -> Date {
    jiff::Span::new()
        .try_days(i64::from(ahead))
        .ok()
        .and_then(|span| today.checked_add(span).ok())
        .unwrap_or(Date::MAX)
}

/// Where a hold not yet set aside stands, when only those that start by `until` count.
///
/// Koha: `reservedate <= DATE_ADD(NOW(), INTERVAL ? DAY)` in `_Findgroupreserve`.
#[must_use]
pub fn state_in_queue(suspended: bool, starts: Option<Date>, until: Date) -> QueueState {
    if suspended {
        QueueState::Suspended
    } else if starts.is_some_and(|starts| starts > until) {
        QueueState::Later
    } else {
        QueueState::Queued
    }
}

#[cfg(test)]
mod tests {
    use jiff::ToSpan;
    use jiff::civil::date;

    use super::*;
    use crate::catalog::{BranchId, ItemId, PolicyId};
    use crate::hold::{Found, HoldId, HoldItem, QueuedHold, hold_for_item};
    use crate::rule_branch::HoldRules;

    const TODAY: Date = date(2026, 12, 22);

    /// The recording of `tools/koha-parity/future_holds.pl`.
    const ORACLE: &str = include_str!("../tests/data/koha-future-holds-oracle.tsv");

    fn in_days(days: &str) -> Date {
        TODAY.saturating_add(days.parse::<i64>().unwrap().days())
    }

    fn cases(kind: &str) -> Vec<Vec<&'static str>> {
        ORACLE
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|line| line[0] == kind)
            .collect()
    }

    /// Which hold an Item answers, days before one of them starts, as Koha's
    /// `CheckReserves`. An Item already set aside is its patron's whatever the day
    /// (`DEV-0029`), where Koha passes over that hold until its day comes.
    #[test]
    fn an_item_answers_the_holds_koha_answers() {
        let (mut same, mut set_aside_early) = (0, 0);
        for case in cases("find") {
            let until = counted_until(TODAY, case[1].parse().unwrap());
            let state = if case[2] == "W" {
                QueueState::Found(Found::Waiting)
            } else {
                state_in_queue(false, Some(in_days(case[4])), until)
            };
            let on_item = case[3] == "1" || case[2] == "W";
            let hold = |id, priority, state, item| QueuedHold {
                id: HoldId(id),
                patron_branch: BranchId(1),
                rules_of: HoldRules::Patron,
                pickup: BranchId(1),
                priority,
                state,
                item,
            };
            let queue = [
                hold(
                    1,
                    u32::from(case[2] == "Q"),
                    state,
                    on_item.then_some(ItemId(1)),
                ),
                hold(2, 2, QueueState::Queued, None),
            ];
            let item = HoldItem {
                id: ItemId(1),
                home: BranchId(1),
                holding: BranchId(1),
                policy: PolicyId(1),
            };
            let answered = match hold_for_item(
                &[],
                &crate::branch_group::BranchNetwork::default(),
                &queue,
                &item,
                false,
            ) {
                Some(found) if found.hold() == HoldId(1) => "first",
                Some(_) => "second",
                None => "none",
            };
            if case[2] == "W" && in_days(case[4]) > until {
                assert_eq!((answered, case[5]), ("first", "second"), "{case:?}");
                set_aside_early += 1;
            } else {
                assert_eq!(answered, case[5], "{case:?}");
                same += 1;
            }
        }
        assert_eq!((same, set_aside_early), (58, 14));
    }

    /// What a hold for a later day does to a renewal, to a checkout to its own patron and to
    /// the holds of a day.
    #[test]
    fn a_later_hold_counts_where_it_does_in_koha() {
        for case in cases("renew") {
            let ahead = if case[2] == "1" { case[1] } else { "0" };
            let until = match case[3] {
                "1" => counted_until(TODAY, ahead.parse().unwrap()),
                _ => TODAY,
            };
            let blocked = in_days(case[4]) <= until;
            assert_eq!(blocked, case[5] == "on_reserve", "{case:?}");
        }
        for case in cases("fill") {
            let until = counted_until(TODAY, case[1].parse().unwrap());
            assert_eq!(in_days(case[2]) <= until, case[3] == "1", "{case:?}");
        }
        for case in cases("day") {
            assert_eq!(
                case[1] == "0",
                case[2] == "tooManyReservesToday",
                "{case:?}"
            );
        }
        let counts = ["renew", "fill", "day"].map(|kind| cases(kind).len());
        assert_eq!(counts, [48, 12, 6]);
    }

    #[test]
    fn the_days_asked_for_are_checked() {
        let open = HoldDaysRules {
            may_start_later: true,
            start_required: false,
            end_required: false,
        };
        let (yesterday, later) = (date(2026, 12, 21), date(2027, 1, 5));
        let check = |rules, first, last| check_days(rules, TODAY, (first, last));
        assert_eq!(check(open, None, None), Ok(None));
        assert_eq!(check(open, Some(TODAY), Some(TODAY)), Ok(None));
        assert_eq!(check(open, Some(later), Some(later)), Ok(Some(later)));
        assert_eq!(
            check(open, Some(yesterday), None),
            Err(HoldDaysRefusal::FirstDayPast(yesterday))
        );
        assert_eq!(
            check(open, None, Some(yesterday)),
            Err(HoldDaysRefusal::LastDayPast(yesterday))
        );
        assert_eq!(
            check(open, Some(later), Some(TODAY)),
            Err(HoldDaysRefusal::LastBeforeFirst {
                first: later,
                last: TODAY
            })
        );
        let closed = HoldDaysRules {
            may_start_later: false,
            ..open
        };
        assert_eq!(check(closed, Some(TODAY), None), Ok(None));
        assert_eq!(
            check(closed, Some(later), None),
            Err(HoldDaysRefusal::LaterDayNotAllowed)
        );
        let strict = HoldDaysRules {
            start_required: true,
            end_required: true,
            ..open
        };
        assert_eq!(
            check(strict, None, Some(later)),
            Err(HoldDaysRefusal::FirstDayMissing)
        );
        assert_eq!(
            check(strict, Some(TODAY), None),
            Err(HoldDaysRefusal::LastDayMissing)
        );
        assert_eq!(counted_until(TODAY, u32::MAX), Date::MAX);
    }
}
