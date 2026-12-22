// SPDX-License-Identifier: GPL-3.0-or-later
//! The day a hold ends by itself (docs/specs/circulation/holds.md, items 9a and 18).

use jiff::ToSpan;
use jiff::civil::Date;

/// The unit of the time a hold stays in the queue (Koha:
/// `DefaultHoldExpirationdateUnitOfTime`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldEndUnit {
    /// Days.
    Days,
    /// Weeks.
    Weeks,
    /// Months.
    Months,
    /// Years.
    Years,
}

impl HoldEndUnit {
    /// Koha's name of the unit.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Days => "days",
            Self::Weeks => "weeks",
            Self::Months => "months",
            Self::Years => "years",
        }
    }

    /// The unit with this name.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"days" => Some(Self::Days),
            b"weeks" => Some(Self::Weeks),
            b"months" => Some(Self::Months),
            b"years" => Some(Self::Years),
            _ => None,
        }
    }
}

/// How long a hold nobody gave a last day to stays in the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultHoldEnd {
    /// How many units.
    pub after: u32,
    /// Of what.
    pub unit: HoldEndUnit,
}

impl DefaultHoldEnd {
    /// The last day of a hold placed on `placed`. A month without that day counts on into the
    /// next one: from 31 January, one month goes to 3 March, or to 2 March in a leap year.
    ///
    /// Koha: `Koha::Hold::_set_default_expirationdate`, which adds with `DateTime`.
    fn last_day(self, placed: Date) -> Date {
        let after = i64::from(self.after);
        let last = match self.unit {
            HoldEndUnit::Days => days_later(placed, after),
            HoldEndUnit::Weeks => days_later(placed, after * 7),
            HoldEndUnit::Months => months_later(placed, after),
            HoldEndUnit::Years => months_later(placed, after * 12),
        };
        last.unwrap_or(Date::MAX)
    }
}

fn days_later(day: Date, days: i64) -> Option<Date> {
    let span = jiff::Span::new().try_days(days).ok()?;
    day.checked_add(span).ok()
}

fn months_later(day: Date, months: i64) -> Option<Date> {
    let span = jiff::Span::new().try_months(months).ok()?;
    let month = day.first_of_month().checked_add(span).ok()?;
    month.checked_add((day.day() - 1).days()).ok()
}

/// The last day of a hold in the queue: the one `asked` for, or the library's default time
/// from the day it was `placed`, or none.
///
/// Koha: `Koha::Hold::store`, `revert_found`.
#[must_use]
pub fn queue_end(
    placed: Date,
    asked: Option<Date>,
    default: Option<DefaultHoldEnd>,
) -> Option<Date> {
    asked.or_else(|| default.map(|default| default.last_day(placed)))
}

/// The last day to pick up: the end of the time to pick up, or the day `asked` for when it
/// comes before.
///
/// Koha: `Koha::Hold::set_waiting`.
#[must_use]
pub fn waiting_end(pickup_ends: Date, asked: Option<Date>) -> Date {
    asked.map_or(pickup_ends, |asked| asked.min(pickup_ends))
}

/// The day that counts for a hold past its end, or none while it goes on: its last day, or
/// the one asked for. A hold that waits to be picked up ends only where the library chose
/// so (`waiting_expires`).
///
/// Koha: the search of `C4::Reserves::CancelExpiredReserves`.
#[must_use]
pub fn past_end(
    waiting: bool,
    (last, asked): (Option<Date>, Option<Date>),
    today: Date,
    waiting_expires: bool,
) -> Option<Date> {
    if waiting && !waiting_expires {
        return None;
    }
    let past = [last, asked].into_iter().flatten().any(|day| day < today);
    past.then(|| last.or(asked)).flatten()
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    /// The recording of `tools/koha-parity/hold_end.pl`.
    const ORACLE: &str = include_str!("../tests/data/koha-hold-end-oracle.tsv");

    fn cases(kind: &str) -> Vec<Vec<&'static str>> {
        ORACLE
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .filter(|fields| fields[0] == kind)
            .collect()
    }

    fn day(text: &str) -> Option<Date> {
        (!text.is_empty()).then(|| text.parse().unwrap())
    }

    #[test]
    fn a_hold_ends_when_it_ends_in_koha() {
        let mut same_day = 0;
        let cases = cases("end");
        assert_eq!(cases.len(), 150);
        for fields in cases {
            let [_, on, period, unit, placed, asked, queued, waiting, back] = fields[..] else {
                panic!("{fields:?}");
            };
            let (placed, asked) = (day(placed).unwrap(), day(asked));
            // Koha reads an empty unit as days.
            let unit = HoldEndUnit::from_koha(if unit.is_empty() { "days" } else { unit });
            let default = (on == "1").then(|| period.parse().unwrap_or(0));
            let default = default
                .filter(|after| *after > 0)
                .map(|after| DefaultHoldEnd {
                    after,
                    unit: unit.unwrap(),
                });
            assert_eq!(
                waiting_end(date(2026, 12, 17), asked),
                day(waiting).unwrap(),
                "{fields:?}"
            );
            if period == "0" && asked.is_none() {
                // DEV-0021: a time of zero is no time here, not a hold for its own day.
                assert_eq!((day(queued), day(back)), (Some(placed), Some(placed)));
                assert_eq!(queue_end(placed, asked, default), None);
                same_day += 1;
                continue;
            }
            let end = queue_end(placed, asked, default);
            assert_eq!((end, end), (day(queued), day(back)), "{fields:?}");
        }
        assert_eq!(same_day, 5);
    }

    #[test]
    fn the_run_ends_the_holds_koha_ends() {
        let cases = cases("cancel");
        assert_eq!(cases.len(), 36);
        for fields in cases {
            let [_, state, expires, last, asked, today, cancelled] = fields[..] else {
                panic!("{fields:?}");
            };
            let ended = past_end(
                state == "W",
                (day(last), day(asked)),
                day(today).unwrap(),
                expires == "1",
            );
            assert_eq!(ended.is_some(), cancelled == "1", "{fields:?}");
        }
    }

    #[test]
    fn a_time_past_the_calendar_ends_on_its_last_day() {
        for unit in [
            HoldEndUnit::Days,
            HoldEndUnit::Weeks,
            HoldEndUnit::Months,
            HoldEndUnit::Years,
        ] {
            assert_eq!(HoldEndUnit::from_koha(unit.koha_name()), Some(unit));
            let default = DefaultHoldEnd {
                after: u32::MAX,
                unit,
            };
            assert_eq!(
                queue_end(date(2026, 12, 1), None, Some(default)),
                Some(Date::MAX)
            );
        }
        assert_eq!(HoldEndUnit::from_koha("fortnights"), None);
    }
}
