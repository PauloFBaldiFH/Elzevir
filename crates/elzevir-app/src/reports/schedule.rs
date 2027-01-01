// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports on a schedule (docs/specs/operations/reports.md, "Reports on a schedule"): the days
//! and the time of one, which day is due at an instant, and the days told by their place.
//!
//! Koha: `tools/scheduler.pl`, `misc/cronjobs/runreport.pl`.

use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, Zoned};

use super::definition::{Answer, Asked};
use super::delivery::Recipients;
use super::kept::ResultId;
use super::model::Exposure;
use super::studio::PreviewError;
use super::{ReportError, compiler::CompileError, kept::KeepError, run::RunError};
use crate::read_mark::ReadMark;
use crate::staff::StaffId;

/// The most schedules of one report.
pub const MOST_SCHEDULES: usize = 10;
/// The results of a schedule that stay.
pub const MOST_RESULTS: usize = 12;
/// The longest name of a schedule, in characters.
pub const SCHEDULE_NAME: usize = 80;
/// How many days in a row a schedule stops for something only a person can remove before it
/// pauses.
pub const MOST_STOPPED: u8 = 3;

/// The number of a schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScheduleId(pub i64);

/// Some days of the week, at least one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weekdays(u8);

impl Weekdays {
    /// Those of a list; `None` when it is empty.
    #[must_use]
    pub fn of(days: &[Weekday]) -> Option<Self> {
        Self::from_bits(days.iter().fold(0, |bits, day| bits | bit(*day)))
    }

    /// Those of the number that is stored, where Monday is 1, Tuesday 2, and Sunday 64.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits == 0 || bits > 0x7f {
            None
        } else {
            Some(Self(bits))
        }
    }

    /// The number that is stored.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether it has this one.
    #[must_use]
    pub fn has(self, day: Weekday) -> bool {
        self.0 & bit(day) != 0
    }
}

fn bit(day: Weekday) -> u8 {
    1 << day.to_monday_zero_offset()
}

/// The days a schedule runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Days {
    /// Some days of every week.
    OfWeek(Weekdays),
    /// One day of every month, from 1 to 31; the last one of a shorter month.
    OfMonth(MonthDay),
}

/// A day of the month, from 1 to 31.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthDay(i8);

impl MonthDay {
    /// The day of this number, if a month may have it.
    #[must_use]
    pub fn new(day: i8) -> Option<Self> {
        (1..=31).contains(&day).then_some(Self(day))
    }

    /// Its number.
    #[must_use]
    pub const fn number(self) -> i8 {
        self.0
    }
}

/// When a report runs by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    /// The days.
    pub days: Days,
    /// The time of the library.
    pub at: Time,
}

impl When {
    /// Whether it runs on this day.
    #[must_use]
    pub fn on(self, day: Date) -> bool {
        match self.days {
            Days::OfWeek(days) => days.has(day.weekday()),
            Days::OfMonth(MonthDay(of)) => day.day() == of.min(day.days_in_month()),
        }
    }

    /// The instant it runs on `day`: the first after a time that the clock skips, and the
    /// first of two that it repeats.
    fn instant(self, day: Date, zone: &TimeZone) -> Option<Timestamp> {
        let ambiguous = zone.to_ambiguous_zoned(day.to_datetime(self.at));
        ambiguous.compatible().ok().map(|zoned| zoned.timestamp())
    }

    /// The day to run now, if there is one: the latest scheduled day whose time came after
    /// `since` (when the schedule was made, changed, or resumed) and that was not `claimed`.
    /// However many were missed, it is one.
    #[must_use]
    pub fn due(self, since: Timestamp, claimed: Option<Date>, now: &Zoned) -> Option<Date> {
        let today = now.date();
        // A claim from a clock that was wrong does not stop the schedule.
        let claimed = claimed.filter(|day| {
            let latest = today.checked_add(2.days()).unwrap_or(Date::MAX);
            *day <= latest
        });
        // Within a month and a day, any schedule had its turn.
        for back in 0..=31_i64 {
            let day = today.checked_sub(back.days()).ok()?;
            if claimed.is_some_and(|claimed| day <= claimed) {
                return None;
            }
            if !self.on(day) {
                continue;
            }
            let at = self.instant(day, now.time_zone())?;
            if at <= since {
                return None;
            }
            if at <= now.timestamp() {
                return Some(day);
            }
        }
        None
    }

    /// The next instant it runs after `now`, for a schedule whose day of today was `claimed` or
    /// is still to come.
    #[must_use]
    pub fn next(self, claimed: Option<Date>, now: &Zoned) -> Option<Zoned> {
        (0..=62_i64).find_map(|ahead| {
            let day = now.date().checked_add(ahead.days()).ok()?;
            if !self.on(day) || claimed == Some(day) {
                return None;
            }
            let at = self.instant(day, now.time_zone())?;
            (at > now.timestamp()).then(|| at.to_zoned(now.time_zone().clone()))
        })
    }
}

/// A day told by its place, read again on every run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The day of the run.
    Today,
    /// The day before.
    Yesterday,
    /// The first day of this month.
    MonthStart,
    /// The first day of last month.
    LastMonthStart,
    /// The last day of last month.
    LastMonthEnd,
    /// The first day of this year.
    YearStart,
    /// The first day of last year.
    LastYearStart,
    /// The last day of last year.
    LastYearEnd,
}

impl Place {
    /// Every one, in the order they are offered.
    pub const ALL: &[Self] = &[
        Self::Today,
        Self::Yesterday,
        Self::LastMonthStart,
        Self::LastMonthEnd,
        Self::MonthStart,
        Self::LastYearStart,
        Self::LastYearEnd,
        Self::YearStart,
    ];

    /// The word that stands for it among the answers of a schedule. No day is written so.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Yesterday => "yesterday",
            Self::MonthStart => "month_start",
            Self::LastMonthStart => "last_month_start",
            Self::LastMonthEnd => "last_month_end",
            Self::YearStart => "year_start",
            Self::LastYearStart => "last_year_start",
            Self::LastYearEnd => "last_year_end",
        }
    }

    /// The one of a word.
    #[must_use]
    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|place| place.word() == word)
    }

    /// The day it is, seen from `today`. The first days of the calendar have none before.
    #[must_use]
    pub fn day(self, today: Date) -> Date {
        let before = |day: Date| day.yesterday().unwrap_or(day);
        match self {
            Self::Today => today,
            Self::Yesterday => before(today),
            Self::MonthStart => today.first_of_month(),
            Self::LastMonthStart => before(today.first_of_month()).first_of_month(),
            Self::LastMonthEnd => before(today.first_of_month()),
            Self::YearStart => today.first_of_year(),
            Self::LastYearStart => before(today.first_of_year()).first_of_year(),
            Self::LastYearEnd => before(today.first_of_year()),
        }
    }
}

/// Whether the answer to this question may say who a patron is: what is typed in words about
/// something personal, such as a name or a card. A schedule would keep it beyond the record of
/// the patron, so it takes none.
#[must_use]
pub const fn names_somebody(asked: &Asked) -> bool {
    matches!(asked.answer, Answer::Text)
        && asked.choice.is_none()
        && matches!(asked.field.exposure, Exposure::Personal(_))
}

/// Why the report of a schedule gave no result on a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// The account is disabled, or no longer runs the report.
    Account,
    /// The report reads something the account may no longer see.
    Permission,
    /// The report asks something the schedule does not answer.
    Questions,
    /// It went over the time a run has.
    Slow,
    /// Its result is over the limits of what is kept.
    Large,
    /// The server or its database failed.
    Failed,
}

impl Stopped {
    /// Every one.
    pub const ALL: &[Self] = &[
        Self::Account,
        Self::Permission,
        Self::Questions,
        Self::Slow,
        Self::Large,
        Self::Failed,
    ];

    /// The word that is stored.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Permission => "permission",
            Self::Questions => "questions",
            Self::Slow => "slow",
            Self::Large => "large",
            Self::Failed => "failed",
        }
    }

    /// The one of a stored word.
    #[must_use]
    pub fn of_code(code: &str) -> Option<Self> {
        Self::ALL.iter().find(|why| why.code() == code).cloned()
    }

    /// Whether only a person can remove it, so that running again changes nothing.
    #[must_use]
    pub const fn needs_a_person(&self) -> bool {
        !matches!(self, Self::Failed)
    }
}

impl From<&KeepError> for Stopped {
    fn from(error: &KeepError) -> Self {
        match error {
            KeepError::Run(RunError::TooSlow { .. }) => Self::Slow,
            KeepError::Lines
            | KeepError::Bytes
            | KeepError::Patrons
            | KeepError::Run(RunError::TooWide { .. }) => Self::Large,
            KeepError::Run(RunError::Unavailable(_)) => Self::Failed,
            KeepError::Run(RunError::NotAllowed) => Self::Account,
            KeepError::Run(RunError::Refused(
                CompileError::Answers { .. } | CompileError::WrongAnswer(_),
            )) => Self::Questions,
            KeepError::Run(RunError::Refused(_)) => Self::Permission,
        }
    }
}

/// What a person sets of a schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Its name.
    pub name: String,
    /// When it runs.
    pub when: When,
    /// The fields of the form with the answers, a day by its place as its [`Place::word`].
    pub typed: Vec<(String, String)>,
    /// Who gets its results.
    pub to: Recipients,
}

impl Plan {
    /// A name that a schedule can have, without the spaces around it.
    #[must_use]
    pub fn name(typed: &str) -> Option<String> {
        let name = typed.trim();
        let fits = !name.is_empty()
            && name.chars().count() <= SCHEDULE_NAME
            && !name.chars().any(char::is_control);
        fits.then(|| name.to_owned())
    }

    /// The mark of what its form shows.
    #[must_use]
    pub fn mark(&self) -> ReadMark {
        let (week, month) = match self.when.days {
            Days::OfWeek(days) => (Some(days.bits()), None),
            Days::OfMonth(day) => (None, Some(day.number())),
        };
        let mut accounts: Vec<_> = self.to.accounts.iter().map(|it| it.0).collect();
        let mut destinations: Vec<_> = self.to.destinations.iter().map(|it| it.0).collect();
        accounts.sort_unstable();
        destinations.sort_unstable();
        let at = self.when.at.to_string();
        let to = (accounts, destinations, self.to.empty);
        ReadMark::of(&(&self.name, week, month, at, &self.typed, to))
    }
}

/// How the last run of a schedule ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It gave a result with this many lines, which opens while it is kept.
    Kept {
        /// The result, while it is there.
        result: Option<ResultId>,
        /// How many lines it had, for an account the result opens for.
        lines: Option<u64>,
    },
    /// It gave none.
    Stopped(Stopped),
    /// It began, and the server stopped before its end.
    Unfinished,
}

/// The last run of a schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastRun {
    /// The day it was of.
    pub day: Date,
    /// When it began, in UTC.
    pub at: Timestamp,
    /// How it ended.
    pub ended: Ended,
}

/// A schedule of a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// Its number.
    pub id: ScheduleId,
    /// The report.
    pub report_id: i64,
    /// The account it runs as.
    pub account: StaffId,
    /// The login of that account.
    pub login: String,
    /// What was set.
    pub plan: Plan,
    /// When it was made, changed, or resumed.
    pub since: Timestamp,
    /// Whether it does not run for now.
    pub paused: bool,
    /// Its last run.
    pub last: Option<LastRun>,
}

impl Schedule {
    /// The day to run now, if there is one.
    #[must_use]
    pub fn due(&self, now: &Zoned) -> Option<Date> {
        let claimed = self.last.as_ref().map(|last| last.day);
        (!self.paused)
            .then(|| self.plan.when.due(self.since, claimed, now))
            .flatten()
    }

    /// The next instant it runs, if it does.
    #[must_use]
    pub fn next(&self, now: &Zoned) -> Option<Zoned> {
        let claimed = self.last.as_ref().map(|last| last.day);
        (!self.paused)
            .then(|| self.plan.when.next(claimed, now))
            .flatten()
    }
}

/// What a person does to the schedules of a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleChange {
    /// Makes one.
    Make(Plan),
    /// Sets one anew, unless it was changed since the form read it.
    Set(ScheduleId, Plan, Option<ReadMark>),
    /// Stops it for now.
    Pause(ScheduleId),
    /// Runs it again from now on.
    Resume(ScheduleId),
    /// Deletes it. Its results stay until their validity ends.
    Delete(ScheduleId),
}

impl ScheduleChange {
    /// The name of the command in the log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Make(_) => "reports.schedule",
            Self::Set(..) => "reports.change_schedule",
            Self::Pause(_) => "reports.pause_schedule",
            Self::Resume(_) => "reports.resume_schedule",
            Self::Delete(_) => "reports.delete_schedule",
        }
    }

    /// The name it gives the schedule, when it gives one.
    #[must_use]
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Make(plan) | Self::Set(_, plan, _) => Some(&plan.name),
            Self::Pause(_) | Self::Resume(_) | Self::Delete(_) => None,
        }
    }
}

/// A change as the log keeps it: never an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeSchedule {
    /// The report.
    pub report_id: i64,
    /// What changes.
    pub change: ScheduleChange,
    /// When.
    pub at: Timestamp,
}

/// What the server notes of the run of a day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSchedule {
    /// The schedule.
    pub schedule: ScheduleId,
    /// The day it is of.
    pub day: Date,
    /// When.
    pub at: Timestamp,
    /// What happened.
    pub run: ScheduleRun,
}

/// What the server notes of a run of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScheduleRun {
    /// It begins the run of a day, which nobody else then begins.
    Claim,
    /// The run gave no result.
    Stopped(Stopped),
}

/// A schedule among those of every report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedSchedule {
    /// The schedule.
    pub schedule: Schedule,
    /// The name of its report, when the account that asks may open it.
    pub report: Option<String>,
}

/// The schedules of the reports.
pub trait ReportSchedules: Send + Sync {
    /// The schedules of a report that this account sees, by name: its own, and for whoever
    /// changes the reports of the institution, all those of one of them.
    ///
    /// # Errors
    /// On a storage failure.
    fn schedules(&self, operator: StaffId, report: i64) -> Result<Vec<Schedule>, ReportError>;

    /// Makes a change for the account that asks it.
    ///
    /// # Errors
    /// [`PreviewError::Told`] with the limit it passes, and a refusal when the account may not
    /// or what it is about is gone.
    fn change_schedule(
        &self,
        by: StaffId,
        report: i64,
        change: ScheduleChange,
        at: Timestamp,
    ) -> Result<(), PreviewError>;

    /// The schedules of every report, by account and name, for who sees what the server does by
    /// itself. The name of a report goes only to an account that may open it.
    ///
    /// # Errors
    /// On a storage failure.
    fn every_schedule(&self, operator: StaffId) -> Result<Vec<ListedSchedule>, ReportError>;

    /// Every schedule that is not paused.
    ///
    /// # Errors
    /// On a storage failure.
    fn running_schedules(&self) -> Result<Vec<Schedule>, ReportError>;

    /// Notes what the server did of the run of a day. `false` when that day was begun already,
    /// or the schedule is gone.
    ///
    /// # Errors
    /// On a storage failure.
    fn note_schedule(&self, note: NoteSchedule) -> Result<bool, ReportError>;
}

#[cfg(test)]
mod tests {
    use jiff::civil::{date, time};
    use proptest::prelude::*;

    use super::*;

    fn weekly(days: &[Weekday], hour: i8) -> When {
        When {
            days: Days::OfWeek(Weekdays::of(days).unwrap()),
            at: time(hour, 0, 0, 0),
        }
    }

    fn monthly(day: i8, hour: i8) -> When {
        When {
            days: Days::OfMonth(MonthDay::new(day).unwrap()),
            at: time(hour, 0, 0, 0),
        }
    }

    fn at(text: &str) -> Zoned {
        text.parse().unwrap()
    }

    const LONG_AGO: &str = "2023-01-01T00:00:00-03:00[America/Bahia]";

    #[test]
    fn a_day_is_due_from_its_time_until_it_is_claimed() {
        let when = weekly(&[Weekday::Monday, Weekday::Thursday], 7);
        let since = at(LONG_AGO).timestamp();
        let monday = date(2024, 3, 4);
        let before = at("2024-03-04T06:59:59-03:00[America/Bahia]");
        let sharp = at("2024-03-04T07:00:00-03:00[America/Bahia]");
        // Before its time, the last one missed is of Thursday.
        assert_eq!(when.due(since, None, &before), Some(date(2024, 2, 29)));
        assert_eq!(when.due(since, Some(date(2024, 2, 29)), &before), None);
        assert_eq!(
            when.due(since, Some(date(2024, 2, 29)), &sharp),
            Some(monday)
        );
        assert_eq!(when.due(since, Some(monday), &sharp), None);
        let next = when.next(Some(monday), &sharp).unwrap();
        assert_eq!(
            next.datetime(),
            date(2024, 3, 7).to_datetime(time(7, 0, 0, 0))
        );
    }

    #[test]
    fn however_many_were_missed_it_runs_once() {
        let when = weekly(&[Weekday::Monday, Weekday::Tuesday, Weekday::Wednesday], 7);
        let since = at(LONG_AGO).timestamp();
        let back = at("2024-03-10T09:00:00-03:00[America/Bahia]");
        let due = when.due(since, Some(date(2024, 2, 27)), &back);
        assert_eq!(due, Some(date(2024, 3, 6)));
        assert_eq!(when.due(since, due, &back), None);
    }

    #[test]
    fn a_new_schedule_makes_up_for_nothing() {
        let when = monthly(1, 7);
        let made = at("2024-03-10T09:00:00-03:00[America/Bahia]");
        assert_eq!(when.due(made.timestamp(), None, &made), None);
        // Made on its day after its time, it waits for the next month.
        let made = at("2024-03-01T09:00:00-03:00[America/Bahia]");
        assert_eq!(when.due(made.timestamp(), None, &made), None);
        let next = when.next(None, &made).unwrap();
        assert_eq!(next.date(), date(2024, 4, 1));
        let april = at("2024-04-01T07:00:00-03:00[America/Bahia]");
        assert_eq!(
            when.due(made.timestamp(), None, &april),
            Some(date(2024, 4, 1))
        );
    }

    #[test]
    fn a_shorter_month_runs_on_its_last_day() {
        let when = monthly(31, 7);
        let days: Vec<_> = (0..366)
            .map(|day| date(2024, 1, 1).checked_add(i64::from(day).days()).unwrap())
            .filter(|day| when.on(*day))
            .collect();
        assert_eq!(days.len(), 12);
        assert!(days.contains(&date(2024, 2, 29)));
        assert!(days.contains(&date(2024, 4, 30)));
    }

    #[test]
    fn a_change_of_the_clock_neither_skips_nor_repeats() {
        // New York skips from two to three on 2024-03-10 and repeats from one to two on
        // 2024-11-03.
        let since = at("2024-01-01T00:00:00-05:00[America/New_York]").timestamp();
        let when = When {
            days: Days::OfWeek(Weekdays::from_bits(0x7f).unwrap()),
            at: time(2, 30, 0, 0),
        };
        let claimed = Some(date(2024, 3, 9));
        let before = at("2024-03-10T01:59:00-05:00[America/New_York]");
        let after = at("2024-03-10T03:30:00-04:00[America/New_York]");
        assert_eq!(when.due(since, claimed, &before), None);
        assert_eq!(when.due(since, claimed, &after), Some(date(2024, 3, 10)));

        let when = When {
            at: time(1, 30, 0, 0),
            ..when
        };
        let claimed = Some(date(2024, 11, 2));
        let first = at("2024-11-03T01:30:00-04:00[America/New_York]");
        let again = at("2024-11-03T01:30:00-05:00[America/New_York]");
        let due = when.due(since, claimed, &first);
        assert_eq!(due, Some(date(2024, 11, 3)));
        assert_eq!(when.due(since, due, &again), None);
        assert_eq!(
            when.next(due, &again).unwrap().date(),
            date(2024, 11, 4),
            "the repeated hour is not another run"
        );
    }

    #[test]
    fn a_claim_of_a_wrong_clock_does_not_stop_it() {
        let when = weekly(&[Weekday::Monday], 7);
        let since = at(LONG_AGO).timestamp();
        let now = at("2024-03-04T08:00:00-03:00[America/Bahia]");
        let wrong = Some(date(2031, 1, 6));
        assert_eq!(when.due(since, wrong, &now), Some(date(2024, 3, 4)));
    }

    #[test]
    fn a_place_is_read_from_the_day_of_the_run() {
        let day = |place: Place| place.day(date(2024, 3, 15));
        assert_eq!(day(Place::Yesterday), date(2024, 3, 14));
        assert_eq!(day(Place::LastMonthStart), date(2024, 2, 1));
        assert_eq!(day(Place::LastMonthEnd), date(2024, 2, 29));
        assert_eq!(day(Place::LastYearStart), date(2023, 1, 1));
        assert_eq!(day(Place::LastYearEnd), date(2023, 12, 31));
        for place in Place::ALL {
            assert_eq!(Place::of(place.word()), Some(*place));
        }
        assert_eq!(Place::of("2024-03-15"), None);
    }

    proptest! {
        /// Whatever the days, one claimed is never due again, and the next is after now.
        #[test]
        fn a_claimed_day_never_runs_twice(bits in 1_u8..=0x7f, hour in 0_i8..24, ahead in 0_i64..800, clock in 0_i64..24) {
            let when = When { days: Days::OfWeek(Weekdays::from_bits(bits).unwrap()), at: time(hour, 0, 0, 0) };
            let since = at("2024-01-01T00:00:00-05:00[America/New_York]");
            let now = since.checked_add((ahead * 24 + clock).hours()).unwrap();
            if let Some(day) = when.due(since.timestamp(), None, &now) {
                prop_assert!(when.on(day));
                prop_assert_eq!(when.due(since.timestamp(), Some(day), &now), None);
            }
            let next = when.next(None, &now).unwrap();
            prop_assert!(next > now);
            prop_assert!(when.on(next.date()));
        }
    }
}
