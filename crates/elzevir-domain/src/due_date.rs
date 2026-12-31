// SPDX-License-Identifier: GPL-3.0-or-later
//! Due date of a loan or a renewal. See `docs/specs/circulation/due-date.md`.

use jiff::civil::{Date, Time};
use jiff::{Span, ToSpan, Zoned};

use crate::calendar::{Calendar, NoOpenDay, Push, add_days};

/// How a loan period is counted against the calendar (`daysmode` rule or `useDaysMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaysMode {
    /// Calendar days; closed days are ignored.
    Days,
    /// Only open days count.
    Calendar,
    /// Calendar days; a due date on a closed day moves to the next open day.
    Datedue,
    /// Like `Datedue`, but searches for an open day move a week at a time.
    Dayweek,
    /// A value Koha does not define (`noDays` in its own tests). Koha adds the period like
    /// `Days`, but still applies the calendar where it only checks for "not `Days`".
    Other,
}

impl DaysMode {
    /// The mode for Koha's value; values Koha does not define are [`DaysMode::Other`].
    #[must_use]
    pub fn from_koha(value: &str) -> Self {
        match value {
            "Days" => Self::Days,
            "Calendar" => Self::Calendar,
            "Datedue" => Self::Datedue,
            "Dayweek" => Self::Dayweek,
            _ => Self::Other,
        }
    }

    /// How searches for an open day step in this mode.
    ///
    /// Koha: `Koha::Calendar::get_push_amt`
    const fn push(self) -> Push {
        match self {
            Self::Dayweek => Push::Weekly,
            Self::Days | Self::Calendar | Self::Datedue | Self::Other => Push::Daily,
        }
    }
}

/// The day a reading of the return box counts from: one day before `today` in `mode`, the
/// last open day when closed days do not count or a closed day moves to an open one
/// (docs/specs/circulation/check-in.md, item 23).
///
/// Koha: `Koha::Checkouts::calculate_dropbox_date`, which is `Koha::Calendar::addDuration`
/// of -1 day.
///
/// # Errors
///
/// [`NoOpenDay`] when the calendar has no open day to go back to.
pub fn return_box_day(today: Date, mode: DaysMode, calendar: &Calendar) -> Result<Date, NoOpenDay> {
    let yesterday = add_days(today, -1).ok_or(NoOpenDay { from: today })?;
    match mode {
        DaysMode::Days | DaysMode::Other => Ok(yesterday),
        DaysMode::Datedue | DaysMode::Dayweek if !calendar.is_closed(yesterday) => Ok(yesterday),
        DaysMode::Calendar => calendar.previous_open(today, 1, mode.push()),
        DaysMode::Datedue | DaysMode::Dayweek => calendar.previous_open(yesterday, 1, mode.push()),
    }
}

/// The unit of a loan period (`lengthunit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LengthUnit {
    /// Whole days, due at 23:59.
    Days,
    /// Hours from the checkout.
    Hours,
}

/// What a hard due date does to the computed one (`hardduedatecompare`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardDueDateCompare {
    /// A ceiling: a later due date becomes the hard one (Koha `-1`).
    Before,
    /// Every loan is due on the hard date (Koha `0`).
    Exactly,
    /// A floor: an earlier due date becomes the hard one (Koha `1`).
    After,
}

/// A hard due date, at 23:59 of its day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardDueDate {
    /// The day.
    pub date: Date,
    /// How it limits the computed due date.
    pub compare: HardDueDateCompare,
}

/// The loan-period part of a circulation rule, already resolved for the context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoanRule {
    /// `issuelength`.
    pub issue_length: u32,
    /// `renewalperiod`; `None` when empty, so renewals use `issue_length` (Koha reads an
    /// unset one as 0).
    pub renewal_period: Option<u32>,
    /// `lengthunit`.
    pub unit: LengthUnit,
    /// The effective `daysmode` (the rule's, else `useDaysMode`).
    pub days_mode: DaysMode,
    /// `hardduedate` with `hardduedatecompare`.
    pub hard_due_date: Option<HardDueDate>,
}

/// One weekday of a library's opening hours (`library_hours`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpeningHours {
    /// Opening time, if set.
    pub open: Option<Time>,
    /// Closing time, if set.
    pub close: Option<Time>,
}

/// A library's opening hours by weekday, Sunday first; `None` when the day has no row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LibraryHours(pub [Option<OpeningHours>; 7]);

impl LibraryHours {
    fn on(&self, date: Date) -> Option<OpeningHours> {
        let index = usize::from(date.weekday().to_sunday_zero_offset().unsigned_abs());
        self.0.get(index).copied().flatten()
    }

    /// When the library opens and closes on `date`; `None` when the week does not say both.
    fn bounds(&self, date: Date) -> Option<(Time, Time)> {
        self.on(date).and_then(|day| day.open.zip(day.close))
    }
}

/// How hourly loans meet the library's closing time (`ConsiderLibraryHoursInCirculation`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsiderLibraryHours {
    /// Opening hours do not matter.
    Ignore,
    /// A loan that would end after closing ends at closing time.
    Close,
    /// A loan that would end after closing ends when the library opens the next day.
    Open,
    /// A loan that would end while the library is closed ends when it opens again, on whichever
    /// day that is. Koha has no such value.
    NextOpening,
}

impl ConsiderLibraryHours {
    /// The name of the value: Koha's, but for the one of our own.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Ignore => "ignore",
            Self::Close => "close",
            Self::Open => "open",
            Self::NextOpening => "next_opening",
        }
    }

    /// The value with this name.
    #[must_use]
    pub const fn from_koha(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"ignore" => Some(Self::Ignore),
            b"close" => Some(Self::Close),
            b"open" => Some(Self::Open),
            b"next_opening" => Some(Self::NextOpening),
            _ => None,
        }
    }
}

/// Everything `calc_date_due` reads besides the start.
#[derive(Debug, Clone, Copy)]
pub struct DueDateContext<'a> {
    /// The circulation rule.
    pub rule: &'a LoanRule,
    /// The library's calendar.
    pub calendar: &'a Calendar,
    /// The library's opening hours.
    pub hours: &'a LibraryHours,
    /// `ConsiderLibraryHoursInCirculation`.
    pub consider_hours: ConsiderLibraryHours,
    /// `ReturnBeforeExpiry`.
    pub return_before_expiry: bool,
    /// The patron's `dateexpiry`.
    pub patron_expiry: Option<Date>,
}

/// Fixed hour an hourly loan moved off a closed day is due at.
///
/// Koha: `$return_by_hour` in `Koha::Calendar::addDuration` ("should be set as a branch
/// parameter").
const RETURN_BY_HOUR: i8 = 10;

/// The due date could not be computed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DueDateError {
    /// The calendar has no open day to land on.
    #[error(transparent)]
    NoOpenDay(#[from] NoOpenDay),
    /// The due date falls outside the supported range of dates.
    #[error("due date out of range")]
    OutOfRange,
}

/// When a loan (or, with `renewal`, a renewal) that starts at `start` is due, in `start`'s
/// time zone.
///
/// # Errors
///
/// [`DueDateError::NoOpenDay`] when the calendar has no open day to land on,
/// or [`DueDateError::OutOfRange`] when the period or date cannot be represented.
///
/// Koha: `C4::Circulation::CalcDateDue`
pub fn calc_date_due(
    start: &Zoned,
    renewal: bool,
    context: &DueDateContext<'_>,
) -> Result<Zoned, DueDateError> {
    let rule = context.rule;
    let length = match (renewal, rule.renewal_period) {
        (true, Some(period)) => period,
        _ => rule.issue_length,
    };
    let mut due = match rule.unit {
        LengthUnit::Days => {
            let day = due_day(start.date(), length, rule.days_mode, context.calendar)?;
            at(&with_date(start, day)?, 23, 59)?
        }
        LengthUnit::Hours => hourly_due(start, length, context)?,
    };
    if let Some(hard) = rule.hard_due_date {
        due = apply_hard_due_date(due, hard)?;
    }
    if context.return_before_expiry {
        due = before_expiry(due, context)?;
    }
    Ok(due)
}

/// `days` open days after `start`, each search stepping as `mode` does.
///
/// Koha: `Koha::Calendar::days_forward`
pub(crate) fn open_days_forward(
    start: Date,
    days: u32,
    mode: DaysMode,
    calendar: &Calendar,
) -> Result<Date, NoOpenDay> {
    (0..days).try_fold(start, |day, _| calendar.next_open(day, 1, mode.push()))
}

/// The calendar day a loan in days is due.
///
/// Koha: `Koha::Calendar::addDays`
pub(crate) fn due_day(
    start: Date,
    days: u32,
    mode: DaysMode,
    calendar: &Calendar,
) -> Result<Date, DueDateError> {
    // Even counting every day must fit before we walk the calendar for open days.
    let day = add_days(start, days).ok_or(DueDateError::OutOfRange)?;
    let push = mode.push();
    match mode {
        DaysMode::Calendar => Ok(open_days_forward(start, days, mode, calendar)?),
        DaysMode::Days | DaysMode::Other => Ok(day),
        DaysMode::Datedue | DaysMode::Dayweek => {
            if !calendar.is_closed(day) {
                return Ok(day);
            }
            let first_step = if days.is_multiple_of(7) {
                calendar.step_from(day, push)
            } else {
                1
            };
            Ok(calendar.next_open(day, first_step, push)?)
        }
    }
}

/// When an hourly loan is due.
///
/// Koha: `C4::Circulation::CalcDateDue` (the `hours` branches) and
/// `Koha::Calendar::addHours`.
fn hourly_due(
    start: &Zoned,
    hours: u32,
    context: &DueDateContext<'_>,
) -> Result<Zoned, DueDateError> {
    if context.consider_hours == ConsiderLibraryHours::NextOpening {
        return next_opening(start, hours, context);
    }
    let mode = context.rule.days_mode;
    let today = context.hours.on(start.date());
    let tomorrow = context.hours.on(start
        .date()
        .tomorrow()
        .map_err(|_| DueDateError::OutOfRange)?);
    let span = Span::new()
        .try_hours(hours)
        .map_err(|_| DueDateError::OutOfRange)?;
    // Koha ignores opening hours when either day has no row, or a time is missing.
    let limits = match (context.consider_hours, today, tomorrow) {
        (ConsiderLibraryHours::Ignore, _, _) | (_, None, _) | (_, _, None) => None,
        (consider, Some(today), Some(tomorrow)) => match (today.close, tomorrow.open) {
            (Some(close), Some(open)) => Some((consider, close, open)),
            _ => None,
        },
    };
    let crosses_closing = match limits {
        Some((_, close, _)) => {
            let without_hours = start
                .checked_add(span)
                .map_err(|_| DueDateError::OutOfRange)?;
            without_hours > at(start, close.hour(), close.minute())?
        }
        None => false,
    };
    let limits = limits.filter(|_| crosses_closing);
    if mode == DaysMode::Days {
        return match limits {
            Some((ConsiderLibraryHours::Close, close, _)) => {
                at(start, close.hour(), close.minute())
            }
            Some((_, _, open)) => {
                let next = with_date(
                    start,
                    start
                        .date()
                        .tomorrow()
                        .map_err(|_| DueDateError::OutOfRange)?,
                )?;
                at(&next, open.hour(), open.minute())
            }
            None => start
                .checked_add(span)
                .map_err(|_| DueDateError::OutOfRange),
        };
    }
    match limits {
        // Koha sets the closing time and adds nothing, so the calendar is not consulted.
        Some((ConsiderLibraryHours::Close, close, _)) => at(start, close.hour(), close.minute()),
        Some((_, _, open)) => {
            add_hours(&at(start, open.hour(), open.minute())?, 24.hours(), context)
        }
        None => add_hours(start, span, context),
    }
}

/// `start` plus `hours`, or when the library opens again if it is closed then: before it opens,
/// after it closes, or on a closed day of the calendar. A day whose hours are not known counts
/// as open the whole day, and opens at 10 o'clock for a loan that comes from a closed one.
fn next_opening(
    start: &Zoned,
    hours: u32,
    context: &DueDateContext<'_>,
) -> Result<Zoned, DueDateError> {
    let span = Span::new()
        .try_hours(hours)
        .map_err(|_| DueDateError::OutOfRange)?;
    let due = start
        .checked_add(span)
        .map_err(|_| DueDateError::OutOfRange)?;
    let bounds = context.hours.bounds(due.date());
    let day_off = context.calendar.is_closed(due.date());
    match bounds {
        Some((opens, _)) if !day_off && due.time() < opens => {
            return at(&due, opens.hour(), opens.minute());
        }
        Some((_, closes)) if !day_off && due.time() <= closes => return Ok(due),
        None if !day_off => return Ok(due),
        _ => {}
    }
    let day = context.calendar.next_open(due.date(), 1, Push::Daily)?;
    let opens = context.hours.bounds(day).map(|(opens, _)| opens);
    let (hour, minute) = opens.map_or((RETURN_BY_HOUR, 0), |time| (time.hour(), time.minute()));
    at(&with_date(&due, day)?, hour, minute)
}

/// `from` plus `hours`; a closed day moves to the next open day at 10 o'clock.
///
/// Koha: `Koha::Calendar::addHours`
fn add_hours(
    from: &Zoned,
    hours: Span,
    context: &DueDateContext<'_>,
) -> Result<Zoned, DueDateError> {
    let due = from
        .checked_add(hours)
        .map_err(|_| DueDateError::OutOfRange)?;
    let mode = context.rule.days_mode;
    if mode == DaysMode::Days || !context.calendar.is_closed(due.date()) {
        return Ok(due);
    }
    let day = context.calendar.next_open(due.date(), 1, mode.push())?;
    let moved = with_date(&due, day)?;
    moved
        .with()
        .hour(RETURN_BY_HOUR)
        .build()
        .map_err(|_| DueDateError::OutOfRange)
}

/// Koha: the hard due date part of `C4::Circulation::CalcDateDue`.
fn apply_hard_due_date(due: Zoned, hard: HardDueDate) -> Result<Zoned, DueDateError> {
    let hard_due = at(&with_date(&due, hard.date)?, 23, 59)?;
    let applies = match hard.compare {
        HardDueDateCompare::Exactly => true,
        HardDueDateCompare::Before => hard_due < due,
        HardDueDateCompare::After => hard_due > due,
    };
    Ok(if applies { hard_due } else { due })
}

/// No later than the patron's expiry, and not on a closed day.
///
/// Koha: the `ReturnBeforeExpiry` part of `C4::Circulation::CalcDateDue`.
fn before_expiry(due: Zoned, context: &DueDateContext<'_>) -> Result<Zoned, DueDateError> {
    let mut due = due;
    if let Some(expiry) = context.patron_expiry {
        // Koha compares wall-clock times ("floating"), not instants.
        let limit = expiry.at(23, 59, 0, 0);
        if due.datetime() > limit {
            due = limit
                .to_zoned(due.time_zone().clone())
                .map_err(|_| DueDateError::OutOfRange)?;
        }
    }
    let mode = context.rule.days_mode;
    if mode != DaysMode::Days && context.calendar.is_closed(due.date()) {
        let day = context.calendar.previous_open(due.date(), 1, mode.push())?;
        due = with_date(&due, day)?;
    }
    Ok(due)
}

/// `zoned` on another day, at the same wall-clock time.
fn with_date(zoned: &Zoned, date: Date) -> Result<Zoned, DueDateError> {
    date.to_datetime(zoned.time())
        .to_zoned(zoned.time_zone().clone())
        .map_err(|_| DueDateError::OutOfRange)
}

/// `zoned` at `hour:minute` of its day.
fn at(zoned: &Zoned, hour: i8, minute: i8) -> Result<Zoned, DueDateError> {
    zoned
        .with()
        .hour(hour)
        .minute(minute)
        .build()
        .map_err(|_| DueDateError::OutOfRange)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::{AnnualHoliday, DatedEntry};
    use jiff::civil::{Weekday, date};

    /// Thursday 12 November 2026, 10:30 in Palotina.
    fn thursday() -> Zoned {
        date(2026, 11, 12)
            .at(10, 30, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap()
    }

    fn library() -> Calendar {
        Calendar::always_open()
            .closed_every(Weekday::Saturday)
            .closed_every(Weekday::Sunday)
            .closed_annually(AnnualHoliday { month: 11, day: 20 })
    }

    /// Every date recorded by `tools/koha-parity/return_box.pl`.
    #[test]
    fn the_return_box_counts_from_the_day_koha_gives() {
        let calendar = Calendar::always_open()
            .closed_every(Weekday::Sunday)
            .on(date(2026, 12, 24), DatedEntry::Closed)
            .on(date(2026, 12, 25), DatedEntry::Closed);
        let recorded = include_str!("../tests/data/koha-return-box-oracle.tsv");
        let mut compared = 0;
        for line in recorded.lines().filter(|line| !line.starts_with('#')) {
            let [mode, today, koha] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let day = return_box_day(today.parse().unwrap(), DaysMode::from_koha(mode), &calendar)
                .unwrap();
            assert_eq!(Some(day.to_string().as_str()), koha.get(..10), "{line}");
            compared += 1;
        }
        assert_eq!(compared, 20);
    }

    #[test]
    fn a_calendar_without_open_days_gives_no_return_box_day() {
        let closed = (0..7).fold(Calendar::always_open(), |calendar, day| {
            calendar.closed_every(Weekday::from_sunday_zero_offset(day).unwrap())
        });
        let today = date(2026, 12, 21);
        assert!(return_box_day(today, DaysMode::Calendar, &closed).is_err());
        // Counted in plain days, a closed day is a day like any other, as in Koha.
        assert_eq!(
            return_box_day(today, DaysMode::Days, &closed),
            Ok(date(2026, 12, 20))
        );
    }

    fn rule(days: u32, mode: DaysMode) -> LoanRule {
        LoanRule {
            issue_length: days,
            renewal_period: None,
            unit: LengthUnit::Days,
            days_mode: mode,
            hard_due_date: None,
        }
    }

    fn check_period_limits(unit: LengthUnit) {
        let start = thursday();
        let calendar = Calendar::always_open();
        let hours = LibraryHours::default();
        for mode in [
            DaysMode::Days,
            DaysMode::Datedue,
            DaysMode::Dayweek,
            DaysMode::Calendar,
            DaysMode::Other,
        ] {
            for period in [3_650, i32::MAX.unsigned_abs(), u32::MAX] {
                for renewal in [false, true] {
                    let mut rule = rule(if renewal { 1 } else { period }, mode);
                    rule.unit = unit;
                    rule.renewal_period = renewal.then_some(period);
                    let context = DueDateContext {
                        rule: &rule,
                        calendar: &calendar,
                        hours: &hours,
                        consider_hours: ConsiderLibraryHours::Ignore,
                        return_before_expiry: false,
                        patron_expiry: None,
                    };
                    let due = calc_date_due(&start, renewal, &context);
                    if period == 3_650 {
                        let expected = match unit {
                            LengthUnit::Days => {
                                at(&start.checked_add(3650.days()).unwrap(), 23, 59).unwrap()
                            }
                            LengthUnit::Hours => start.checked_add(3650.hours()).unwrap(),
                        };
                        assert_eq!(due, Ok(expected));
                    } else {
                        assert_eq!(due, Err(DueDateError::OutOfRange));
                    }
                }
            }
        }
    }

    #[test]
    fn oversized_days_are_out_of_range() {
        check_period_limits(LengthUnit::Days);
    }

    #[test]
    fn oversized_hours_are_out_of_range() {
        check_period_limits(LengthUnit::Hours);
    }

    fn due_at(start: &Zoned, rule: &LoanRule, calendar: &Calendar) -> Zoned {
        let hours = LibraryHours::default();
        let context = DueDateContext {
            rule,
            calendar,
            hours: &hours,
            consider_hours: ConsiderLibraryHours::Ignore,
            return_before_expiry: false,
            patron_expiry: None,
        };
        calc_date_due(start, false, &context).unwrap()
    }

    fn due(days: u32, mode: DaysMode, calendar: &Calendar) -> String {
        due_at(&thursday(), &rule(days, mode), calendar)
            .strftime("%F %H:%M %:z")
            .to_string()
    }

    #[test]
    fn days_mode_ignores_the_calendar() {
        assert_eq!(
            due(2, DaysMode::Days, &library()),
            "2026-11-14 23:59 -03:00"
        );
    }

    #[test]
    fn zero_days_is_due_today() {
        assert_eq!(
            due(0, DaysMode::Datedue, &library()),
            "2026-11-12 23:59 -03:00"
        );
    }

    #[test]
    fn datedue_moves_a_closed_due_day_to_the_next_open_day() {
        assert_eq!(
            due(14, DaysMode::Datedue, &library()),
            "2026-11-26 23:59 -03:00"
        );
        assert_eq!(
            due(2, DaysMode::Datedue, &library()),
            "2026-11-16 23:59 -03:00"
        );
        assert_eq!(
            due(8, DaysMode::Datedue, &library()),
            "2026-11-23 23:59 -03:00"
        );
    }

    #[test]
    fn calendar_counts_only_open_days() {
        assert_eq!(
            due(2, DaysMode::Calendar, &library()),
            "2026-11-16 23:59 -03:00"
        );
        assert_eq!(
            due(6, DaysMode::Calendar, &library()),
            "2026-11-23 23:59 -03:00"
        );
    }

    #[test]
    fn dayweek_keeps_the_weekday_for_whole_weeks() {
        let calendar = library().on(date(2026, 11, 26), DatedEntry::Closed);
        assert_eq!(
            due(14, DaysMode::Dayweek, &calendar),
            "2026-12-03 23:59 -03:00"
        );
        assert_eq!(
            due(14, DaysMode::Datedue, &calendar),
            "2026-11-27 23:59 -03:00"
        );
    }

    #[test]
    fn dayweek_steps_a_week_after_the_first_day_even_for_other_periods() {
        // 10 days from Thursday 12 is Sunday 22 (closed weekly): one day to Monday 23,
        // closed by a single holiday, so the search then moves a week to Monday 30.
        let calendar = library().on(date(2026, 11, 23), DatedEntry::Closed);
        assert_eq!(
            due(10, DaysMode::Dayweek, &calendar),
            "2026-11-30 23:59 -03:00"
        );
        assert_eq!(
            due(10, DaysMode::Datedue, &calendar),
            "2026-11-24 23:59 -03:00"
        );
    }

    #[test]
    fn dayweek_moves_one_day_from_a_weekly_closed_day() {
        let start = date(2026, 11, 14)
            .at(10, 0, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap();
        let due = due_at(&start, &rule(14, DaysMode::Dayweek), &library());
        assert_eq!(due.date(), date(2026, 11, 30));
    }

    #[test]
    fn an_exception_opens_a_weekly_closed_day() {
        let calendar = library().on(date(2026, 11, 14), DatedEntry::Open);
        assert_eq!(
            due(2, DaysMode::Datedue, &calendar),
            "2026-11-14 23:59 -03:00"
        );
    }

    #[test]
    fn hard_due_dates_cap_floor_or_fix() {
        let mut capped = rule(14, DaysMode::Days);
        let hard = |compare| HardDueDate {
            date: date(2026, 11, 20),
            compare,
        };
        capped.hard_due_date = Some(hard(HardDueDateCompare::Before));
        assert_eq!(
            due_at(&thursday(), &capped, &library()).date(),
            date(2026, 11, 20)
        );
        capped.hard_due_date = Some(hard(HardDueDateCompare::After));
        assert_eq!(
            due_at(&thursday(), &capped, &library()).date(),
            date(2026, 11, 26)
        );
        let mut short = rule(2, DaysMode::Days);
        short.hard_due_date = Some(hard(HardDueDateCompare::After));
        assert_eq!(
            due_at(&thursday(), &short, &library()).date(),
            date(2026, 11, 20)
        );
        short.hard_due_date = Some(hard(HardDueDateCompare::Exactly));
        assert_eq!(
            due_at(&thursday(), &short, &library()).date(),
            date(2026, 11, 20)
        );
    }

    #[test]
    fn koha_daysmode_names() {
        assert_eq!(DaysMode::from_koha("Datedue"), DaysMode::Datedue);
        assert_eq!(DaysMode::from_koha("datedue"), DaysMode::Other);
        assert_eq!(DaysMode::from_koha("noDays"), DaysMode::Other);
    }
}
