// SPDX-License-Identifier: GPL-3.0-or-later
//! The tasks the server runs by itself, and the history of their runs
//! (docs/specs/operations/tasks.md).

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;

/// How many days the history of a task goes back (item 12).
pub const KEPT_DAYS: i32 = 90;

/// How often a task runs while the server is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    /// Looked at every minute. A round that finds nothing to do leaves no line in the history.
    EachMinute,
    /// Every hour, since running again changes only what is new.
    Hourly,
    /// Once a day in the library's time zone, tried every hour until it is done.
    Daily,
}

/// A task the server runs by itself on the library's data (item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Task {
    /// The fines of overdue loans.
    Fines,
    /// The end of holds past their last day to pick up.
    ExpiredHolds,
    /// The suspended holds whose day came.
    SuspendedHolds,
    /// The automatic renewals.
    AutoRenewals,
    /// The overdue notices.
    OverdueNotices,
    /// The notices before and on the due date.
    DueNotices,
    /// The notices of enrolments about to end.
    ExpiryNotices,
    /// The reminders of holds waiting for pickup.
    HoldReminders,
    /// The long overdue Items that become lost.
    LongOverdue,
    /// The claims past the library's term, and the settled ones past their days.
    ReturnClaims,
    /// The accounts closed after a refusal of the privacy policy.
    AccountClosing,
    /// The change of category of who grew past its ages.
    AgeMoves,
    /// The retention periods of patrons' data.
    Retention,
    /// The serial issues that did not come.
    LateIssues,
    /// The images no text mentions.
    UnusedImages,
    /// What is past the period of the bin.
    BinPurge,
    /// The staged import batches past their retention.
    ImportBatches,
    /// The reports on a schedule.
    ScheduledReports,
}

impl Task {
    /// Every task, in the order the screens show them.
    pub const ALL: &[Self] = &[
        Self::Fines,
        Self::AutoRenewals,
        Self::OverdueNotices,
        Self::DueNotices,
        Self::ExpiryNotices,
        Self::HoldReminders,
        Self::ExpiredHolds,
        Self::SuspendedHolds,
        Self::LongOverdue,
        Self::ReturnClaims,
        Self::LateIssues,
        Self::AccountClosing,
        Self::AgeMoves,
        Self::Retention,
        Self::BinPurge,
        Self::ImportBatches,
        Self::UnusedImages,
        Self::ScheduledReports,
    ];

    /// The stable name, stored in `task_runs` and, by the tasks that claim their day in the
    /// transaction of their work, in `daily_runs`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fines => "fines",
            Self::ExpiredHolds => "expired_holds",
            Self::SuspendedHolds => "suspended_holds",
            Self::AutoRenewals => "auto_renewals",
            Self::OverdueNotices => "overdue_notices",
            Self::DueNotices => "due_notices",
            Self::ExpiryNotices => "expiry_notices",
            Self::HoldReminders => "hold_reminders",
            Self::LongOverdue => "long_overdue",
            Self::ReturnClaims => "return_claims",
            Self::AccountClosing => "account_closing",
            Self::AgeMoves => "age_moves",
            Self::Retention => "patrons.retention",
            Self::LateIssues => "serials.late",
            Self::UnusedImages => "unused_images",
            Self::BinPurge => "bin_purge",
            Self::ImportBatches => "import_batches",
            Self::ScheduledReports => "scheduled_reports",
        }
    }

    /// The task of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|task| task.as_str() == name)
    }

    /// Its number in the History and in the address of its page; it never changes.
    #[must_use]
    pub const fn number(self) -> i64 {
        match self {
            Self::Fines => 1,
            Self::ExpiredHolds => 2,
            Self::SuspendedHolds => 3,
            Self::AutoRenewals => 4,
            Self::OverdueNotices => 5,
            Self::DueNotices => 6,
            Self::ExpiryNotices => 7,
            Self::HoldReminders => 8,
            Self::LongOverdue => 9,
            Self::AccountClosing => 10,
            Self::Retention => 11,
            Self::LateIssues => 12,
            Self::UnusedImages => 13,
            Self::BinPurge => 14,
            Self::ImportBatches => 15,
            // 16 to 18 are the copies and the covers (tasks.md, items 21 and 23).
            Self::AgeMoves => 19,
            Self::ReturnClaims => 20,
            // 21 is the rehearsal of a restore.
            Self::ScheduledReports => 22,
        }
    }

    /// The task of a number.
    #[must_use]
    pub fn from_number(number: i64) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|task| task.number() == number)
    }

    /// How often it runs.
    #[must_use]
    pub const fn cadence(self) -> Cadence {
        match self {
            Self::ScheduledReports => Cadence::EachMinute,
            Self::Fines
            | Self::ExpiredHolds
            | Self::SuspendedHolds
            | Self::LongOverdue
            | Self::ReturnClaims
            | Self::AccountClosing
            | Self::AgeMoves
            | Self::UnusedImages => Cadence::Hourly,
            Self::AutoRenewals
            | Self::OverdueNotices
            | Self::DueNotices
            | Self::ExpiryNotices
            | Self::HoldReminders
            | Self::Retention
            | Self::LateIssues
            | Self::BinPurge
            | Self::ImportBatches => Cadence::Daily,
        }
    }
}

/// A run in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRunId(pub i64);

/// How a run ended, and what it did (item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskEnd {
    /// Whether it went to its end.
    pub done: bool,
    /// The records it changed or queued.
    pub handled: u64,
    /// The records it looked at and had to leave.
    pub left_out: u64,
}

impl TaskEnd {
    /// A run that did not go to its end, before it handled anything.
    pub const FAILED: Self = Self {
        done: false,
        handled: 0,
        left_out: 0,
    };

    /// A run that went to its end.
    #[must_use]
    pub const fn done(handled: u64) -> Self {
        Self {
            done: true,
            handled,
            left_out: 0,
        }
    }

    /// The same run, with the records it had to leave.
    #[must_use]
    pub const fn leaving(self, left_out: u64) -> Self {
        Self { left_out, ..self }
    }
}

/// A change to the history of the runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskCommand {
    /// A run starts, unless the task was already done on the day (items 7 and 8).
    Begin {
        /// Which task.
        task: Task,
        /// The day in the library's time zone.
        day: Date,
        /// When it starts.
        at: Timestamp,
    },
    /// A staff member asks for a run now, under the same rule (items 17 and 18). It is a
    /// command of its own, so that the History has what a person did and not every hour.
    Ask {
        /// Which task.
        task: Task,
        /// The day in the library's time zone.
        day: Date,
        /// When it starts.
        at: Timestamp,
    },
    /// A run ended.
    Finish {
        /// Which run.
        run: TaskRunId,
        /// When it ended.
        at: Timestamp,
        /// How, and what it did.
        end: TaskEnd,
    },
    /// The server started: a run still open is one a stopped server left (item 10).
    Interrupted {
        /// When it was found.
        at: Timestamp,
    },
}

impl TaskCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Begin { .. } => "tasks.begin",
            Self::Ask { .. } => "tasks.run_now",
            Self::Finish { .. } => "tasks.finish",
            Self::Interrupted { .. } => "tasks.interrupted",
        }
    }
}

/// What a change to the history did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutput {
    /// The run started.
    Begun(TaskRunId),
    /// The end was recorded.
    Finished,
    /// How many open runs were closed as interrupted.
    Interrupted(usize),
}

/// Why a run did not start or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TaskRefusal {
    /// A daily task that was already done on the day.
    #[error("the task was already done today")]
    DoneToday,
    /// The run is not open: it ended, or was taken as interrupted.
    #[error("the run is not open")]
    NotOpen,
    /// No run was left open, the usual start of a server.
    #[error("no run was left open")]
    NothingOpen,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutcome {
    /// It went to its end.
    Done,
    /// It did not go to its end; the next try is in an hour.
    Failed,
    /// The server stopped in the middle.
    Interrupted,
}

impl TaskOutcome {
    /// The stable name the history stores.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
        }
    }

    /// The outcome of a stored name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Done, Self::Failed, Self::Interrupted]
            .into_iter()
            .find(|outcome| outcome.as_str() == name)
    }
}

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRun {
    /// The day in the library's time zone.
    pub day: Date,
    /// When it started.
    pub started: Timestamp,
    /// When and how it ended; `None` while it runs.
    pub ended: Option<(Timestamp, TaskOutcome)>,
    /// The records it changed or queued.
    pub handled: u64,
    /// The records it had to leave.
    pub left_out: u64,
    /// The login of who asked for it; `None` when the server ran it by itself.
    pub asked_by: Option<String>,
}

impl TaskRun {
    /// How it ended, when it did.
    #[must_use]
    pub fn outcome(&self) -> Option<TaskOutcome> {
        self.ended.map(|(_, outcome)| outcome)
    }
}

/// What the history says of a task (item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskPast {
    /// The latest run.
    pub last: Option<TaskRun>,
    /// The last day it was done, whether or not a run says so (item 8).
    pub last_done: Option<Date>,
}

/// Runs of a task on one page of its history.
pub const RUNS_PER_PAGE: usize = 50;

/// Which runs of a task to list (item 16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunsAsk {
    /// Which task.
    pub task: Task,
    /// Only the runs that changed or left something, or that did not go to their end.
    pub eventful: bool,
    /// The page, from 1.
    pub page: usize,
}

/// One page of a task's history.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunsPage {
    /// The runs, the newest first.
    pub runs: Vec<TaskRun>,
    /// How many the history keeps.
    pub kept: usize,
    /// How many of them changed or left something, or did not go to their end.
    pub eventful: usize,
}

impl RunsPage {
    /// How many runs the filter lets through.
    #[must_use]
    pub const fn total(&self, eventful: bool) -> usize {
        if eventful { self.eventful } else { self.kept }
    }
}

/// The history could not be read.
#[derive(Debug, thiserror::Error)]
#[error("the history of the tasks could not be read: {0}")]
pub struct TaskReadError(pub String);

/// Reads the history of the tasks. Implemented by `elzevir-store`.
pub trait TaskHistory: Send + Sync {
    /// What the history says of `task`.
    ///
    /// # Errors
    ///
    /// [`TaskReadError`] when the store could not be read.
    fn past(&self, task: Task) -> Result<TaskPast, TaskReadError>;

    /// One page of the runs of a task.
    ///
    /// # Errors
    ///
    /// [`TaskReadError`] when the store could not be read.
    fn runs(&self, ask: &RunsAsk) -> Result<RunsPage, TaskReadError>;
}

/// Whether the library wants a task to run (item 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskSwitch {
    /// It runs.
    On,
    /// The library did not choose it, or turned it off.
    Off,
    /// The choice could not be read, which the next run records as a failure.
    Unread,
}

/// When the server tries a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskSchedule {
    /// When this server started.
    pub up_since: Timestamp,
    /// The next try, once its loop has said it.
    pub next: Option<Timestamp>,
}

/// What became of a run a staff member asked for (item 17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedRun {
    /// It ran.
    Ran(TaskEnd),
    /// It started and goes on; its line in the history will say how it ended.
    GoesOn,
    /// The daily task was already done today, and doing it again would do nothing.
    DoneToday,
    /// The library turned it off.
    Off,
    /// It is running at this moment, by the server or for somebody else.
    Running,
    /// The history could not be written, so nothing ran.
    NotBegun,
}

/// The server's side of the tasks. Implemented by the binary, which runs them.
pub trait TaskRunner: Send + Sync {
    /// Whether the library wants `task` to run.
    fn switch(&self, task: Task) -> TaskSwitch;

    /// When the server tries `task`.
    fn schedule(&self, task: Task) -> TaskSchedule;

    /// Runs `task` for `staff`, waiting a moment for its end. It blocks.
    fn run_now(&self, task: Task, staff: StaffId) -> AskedRun;
}

/// How long after the server starts a task that was not done yesterday is still not late:
/// every loop has tried by then (item 19).
const GRACE: SignedDuration = SignedDuration::from_hours(1);

/// Why a task needs somebody's attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    /// Its latest run failed.
    Failed,
    /// It has not been done since this day, which is before yesterday.
    Since(Date),
}

/// Whether a task needs attention at `now`, the moment in the library's time zone (item 19).
/// A task that is off never does, nor one the history knows nothing of. One that writes only
/// the rounds that found something is never late, since a quiet week is no delay.
#[must_use]
pub fn behind(
    task: Task,
    switch: TaskSwitch,
    schedule: TaskSchedule,
    past: &TaskPast,
    now: &Zoned,
) -> Option<Behind> {
    if switch == TaskSwitch::Off {
        return None;
    }
    if past.last.as_ref().and_then(TaskRun::outcome) == Some(TaskOutcome::Failed) {
        return Some(Behind::Failed);
    }
    let up = now.timestamp().duration_since(schedule.up_since) >= GRACE;
    let yesterday = now.date().yesterday().ok()?;
    past.last_done
        .filter(|day| up && *day < yesterday && task.cadence() != Cadence::EachMinute)
        .map(Behind::Since)
}

/// When a task runs next: the next try of the server, or the first one of tomorrow for a
/// daily task already done today. `None` while the server has not said it.
#[must_use]
pub fn next_run(task: Task, schedule: TaskSchedule, past: &TaskPast, now: &Zoned) -> Option<Zoned> {
    let mut next = schedule.next?.to_zoned(now.time_zone().clone());
    if task.cadence() == Cadence::Daily && past.last_done == Some(now.date()) {
        let hour = SignedDuration::from_hours(1);
        // At most a day of hourly tries, and one more for the day a clock goes back.
        for _ in 0..=25 {
            if next.date() > now.date() {
                break;
            }
            next = next.checked_add(hour).ok()?;
        }
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_task_is_listed_once_with_a_name_of_its_own() {
        let names: BTreeSet<&str> = Task::ALL.iter().map(|task| task.as_str()).collect();
        assert_eq!(names.len(), Task::ALL.len());
        // `ScheduledReports` is the last variant: a task added after it has to be listed.
        assert_eq!(Task::ALL.len(), Task::ScheduledReports as usize + 1);
    }

    #[test]
    fn names_and_numbers_lead_back_to_the_task() {
        let numbers: BTreeSet<i64> = Task::ALL.iter().map(|task| task.number()).collect();
        assert_eq!(numbers.len(), Task::ALL.len());
        for task in Task::ALL {
            assert_eq!(Task::from_name(task.as_str()), Some(*task));
            assert_eq!(Task::from_number(task.number()), Some(*task));
        }
        assert_eq!(Task::from_name("anything"), None);
        assert_eq!(Task::from_number(0), None);
    }

    fn at(text: &str) -> Zoned {
        text.parse().unwrap()
    }

    fn done(day: &str) -> TaskPast {
        TaskPast {
            last: None,
            last_done: Some(day.parse().unwrap()),
        }
    }

    fn up_since(moment: &str) -> TaskSchedule {
        TaskSchedule {
            up_since: at(moment).timestamp(),
            next: None,
        }
    }

    #[test]
    fn a_task_not_done_yesterday_is_late_the_next_day_and_only_then() {
        let up = up_since("2026-12-20T08:00:00[America/Sao_Paulo]");
        let now = at("2026-12-23T00:10:00[America/Sao_Paulo]");
        let on = TaskSwitch::On;
        // Yesterday's is done; today's has the whole day.
        assert_eq!(behind(Task::Fines, on, up, &done("2026-12-22"), &now), None);
        let late = Some(Behind::Since(jiff::civil::date(2026, 12, 21)));
        assert_eq!(behind(Task::Fines, on, up, &done("2026-12-21"), &now), late);
        // Off is not late, and neither is what the history does not know.
        assert_eq!(
            behind(Task::Fines, TaskSwitch::Off, up, &done("2026-12-01"), &now),
            None
        );
        assert_eq!(
            behind(Task::Fines, on, up, &TaskPast::default(), &now),
            None
        );
        // The server was off for days and has just started: its loops have an hour.
        let started = up_since("2026-12-22T23:30:00[America/Sao_Paulo]");
        assert_eq!(
            behind(Task::Fines, on, started, &done("2026-12-19"), &now),
            None
        );
        let later = at("2026-12-23T00:30:00[America/Sao_Paulo]");
        assert!(behind(Task::Fines, on, started, &done("2026-12-19"), &later).is_some());
        // One that writes only the rounds with something to do is not late after a quiet week.
        let reports = Task::ScheduledReports;
        assert_eq!(behind(reports, on, up, &done("2026-12-01"), &now), None);
        // The clock was days ahead and was corrected.
        assert_eq!(behind(Task::Fines, on, up, &done("2026-12-30"), &now), None);
    }

    #[test]
    fn a_failure_needs_attention_until_a_run_goes_well() {
        let up = up_since("2026-12-23T08:00:00[America/Sao_Paulo]");
        let now = at("2026-12-23T08:10:00[America/Sao_Paulo]");
        let ended = |outcome| TaskPast {
            last: Some(TaskRun {
                day: now.date(),
                started: now.timestamp(),
                ended: Some((now.timestamp(), outcome)),
                handled: 0,
                left_out: 0,
                asked_by: None,
            }),
            last_done: Some(jiff::civil::date(2026, 12, 22)),
        };
        let of = |outcome| behind(Task::Fines, TaskSwitch::On, up, &ended(outcome), &now);
        assert_eq!(of(TaskOutcome::Failed), Some(Behind::Failed));
        assert_eq!(of(TaskOutcome::Done), None);
        assert_eq!(of(TaskOutcome::Interrupted), None);
    }

    #[test]
    fn a_daily_task_done_today_runs_again_on_the_first_try_of_tomorrow() {
        let now = at("2026-12-23T15:05:00[America/Sao_Paulo]");
        let schedule = TaskSchedule {
            up_since: now.timestamp(),
            next: Some(at("2026-12-23T15:20:00[America/Sao_Paulo]").timestamp()),
        };
        let next = |task, past: &TaskPast| {
            next_run(task, schedule, past, &now).map(|next| next.datetime().to_string())
        };
        let today = done("2026-12-23");
        assert_eq!(
            next(Task::Fines, &today).as_deref(),
            Some("2026-12-23T15:20:00")
        );
        assert_eq!(
            next(Task::DueNotices, &today).as_deref(),
            Some("2026-12-24T00:20:00")
        );
        assert_eq!(
            next(Task::DueNotices, &done("2026-12-22")).as_deref(),
            Some("2026-12-23T15:20:00")
        );
        let unsaid = TaskSchedule {
            next: None,
            ..schedule
        };
        assert_eq!(next_run(Task::Fines, unsaid, &today, &now), None);
    }
}
