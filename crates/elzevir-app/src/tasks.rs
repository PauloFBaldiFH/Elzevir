// SPDX-License-Identifier: GPL-3.0-or-later
//! The tasks the server runs by itself, and the history of their runs
//! (docs/specs/operations/tasks.md).

use jiff::civil::Date;
use jiff::{SignedDuration, Timestamp, ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};

use crate::clock_hold::{CLOCK_CAME_RIGHT, CLOCK_CONFIRMED, CLOCK_HELD, ClockHold};
use crate::staff::StaffId;

/// How many days the history of a task goes back (item 12).
pub const KEPT_DAYS: i32 = 90;

/// The days between two runs of a monthly task (item 24).
pub const MONTH: i32 = 30;

/// How long after its day a monthly task that was not done is late: it is tried every day.
const MONTHLY_SLACK: i32 = 2;

/// How often a task runs while the server is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
    /// Looked at every minute. A round that finds nothing to do leaves no line in the history.
    EachMinute,
    /// Every hour, since running again changes only what is new.
    Hourly,
    /// Once a day in the library's time zone, tried every hour until it is done.
    Daily,
    /// On the days and at the time the library chose (item 21).
    Scheduled,
    /// Once in [`MONTH`] days, and whenever somebody asks (item 24).
    Monthly,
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
    /// The requests for any edition of a title, brought to the editions it has now.
    AnyEditionRequests,
    /// The bookings nobody collected, and those whose Item cannot be there.
    Bookings,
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
    /// The deposits whose embargo is over (docs/specs/repository/academic-output.md, item 4).
    Embargoes,
    /// The staged import batches past their retention.
    ImportBatches,
    /// The covers looked up in the outside sources.
    Covers,
    /// The backup on the server's own disk (item 21).
    Backup,
    /// The copy of the backup that leaves the computer (item 21).
    RemoteCopy,
    /// The last backup opened aside, to prove that it can be restored (item 24).
    RestoreRehearsal,
    /// The batches of subscriptions whose day came.
    SubscriptionBatches,
    /// The reports on a schedule.
    ScheduledReports,
    /// The repositories harvested every day.
    Harvests,
    /// The subscribed titles whose access began or ended.
    OnlineAccess,
    /// The Items whose temporary place began or ended, for the search by location
    /// (docs/specs/catalog/temporary-places.md, item 14).
    TemporaryPlaces,
    /// The database read whole, in search of damage (item 24a).
    DatabaseCheck,
    /// The files of vendors by EDIFACT, and the messages applied by themselves.
    EdiFiles,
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
        Self::AnyEditionRequests,
        Self::Bookings,
        Self::LongOverdue,
        Self::ReturnClaims,
        Self::LateIssues,
        Self::SubscriptionBatches,
        Self::AccountClosing,
        Self::AgeMoves,
        Self::Retention,
        Self::Embargoes,
        Self::BinPurge,
        Self::ImportBatches,
        Self::Harvests,
        Self::UnusedImages,
        Self::OnlineAccess,
        Self::EdiFiles,
        Self::TemporaryPlaces,
        Self::Covers,
        Self::DatabaseCheck,
        Self::Backup,
        Self::RemoteCopy,
        Self::RestoreRehearsal,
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
            Self::AnyEditionRequests => "any_edition_requests",
            Self::Bookings => "bookings",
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
            Self::Embargoes => "embargoes",
            Self::ImportBatches => "import_batches",
            Self::Covers => "covers",
            Self::Backup => "backup",
            Self::RemoteCopy => "remote_copy",
            Self::RestoreRehearsal => "restore_rehearsal",
            Self::SubscriptionBatches => "serials.batches",
            Self::ScheduledReports => "scheduled_reports",
            Self::Harvests => "harvests",
            Self::OnlineAccess => "online_access",
            Self::TemporaryPlaces => "temporary_places",
            Self::DatabaseCheck => "database_check",
            Self::EdiFiles => "edi_files",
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
            Self::Backup => 16,
            Self::Covers => 17,
            Self::RemoteCopy => 18,
            Self::AgeMoves => 19,
            Self::ReturnClaims => 20,
            Self::RestoreRehearsal => 21,
            Self::SubscriptionBatches => 22,
            Self::ScheduledReports => 23,
            Self::AnyEditionRequests => 24,
            Self::Harvests => 25,
            Self::OnlineAccess => 26,
            Self::Bookings => 27,
            Self::DatabaseCheck => 28,
            Self::Embargoes => 29,
            Self::EdiFiles => 30,
            Self::TemporaryPlaces => 31,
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
            | Self::AnyEditionRequests
            | Self::Bookings
            | Self::LongOverdue
            | Self::ReturnClaims
            | Self::AccountClosing
            | Self::AgeMoves
            | Self::UnusedImages
            | Self::Embargoes
            | Self::SubscriptionBatches
            | Self::OnlineAccess
            | Self::EdiFiles
            | Self::TemporaryPlaces
            | Self::Covers => Cadence::Hourly,
            Self::AutoRenewals
            | Self::OverdueNotices
            | Self::DueNotices
            | Self::ExpiryNotices
            | Self::HoldReminders
            | Self::Retention
            | Self::LateIssues
            | Self::BinPurge
            | Self::ImportBatches
            | Self::Harvests
            | Self::DatabaseCheck => Cadence::Daily,
            Self::Backup | Self::RemoteCopy => Cadence::Scheduled,
            Self::RestoreRehearsal => Cadence::Monthly,
        }
    }

    /// Whether `task_runs` tells its story. The copies have a history of their own, which the
    /// server's panel writes and shows too, and a second record could only disagree with it
    /// (item 21).
    #[must_use]
    pub const fn has_runs(self) -> bool {
        !matches!(self, Self::Backup | Self::RemoteCopy)
    }

    /// Whether the only records this task leaves out are those it could not read, so that one
    /// left needs somebody to look at it (item 19). The automatic renewals also leave the loans
    /// that the rules refuse.
    const fn leaves_only_unread(self) -> bool {
        matches!(
            self,
            Self::Fines
                | Self::OverdueNotices
                | Self::DueNotices
                | Self::HoldReminders
                | Self::LongOverdue
        )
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
    /// A staff member asked for a copy, whose run another history keeps (item 21): only who
    /// asked and when.
    AskCopy {
        /// Which copy.
        task: Task,
        /// When.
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
    /// The date of the computer is in doubt, and what depends on it waits (clock.md, item 3).
    HoldForClock(ClockHold),
    /// The date came right by itself before anybody worked with the wrong one (clock.md,
    /// item 8).
    ClockCameRight,
    /// A staff member says that the date is right (clock.md, item 7).
    ConfirmClock {
        /// The date confirmed.
        at: Timestamp,
    },
}

impl TaskCommand {
    /// Whether no person may send it: only the server records its own runs (tasks.md,
    /// items 7 and 17) and doubts the date (clock.md, item 3).
    #[must_use]
    pub const fn only_the_server_sends(&self) -> bool {
        matches!(
            self,
            Self::Begin { .. }
                | Self::Finish { .. }
                | Self::Interrupted { .. }
                | Self::HoldForClock(_)
                | Self::ClockCameRight
        )
    }

    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Begin { .. } => "tasks.begin",
            Self::Ask { .. } | Self::AskCopy { .. } => "tasks.run_now",
            Self::Finish { .. } => "tasks.finish",
            Self::Interrupted { .. } => "tasks.interrupted",
            Self::HoldForClock(_) => CLOCK_HELD,
            Self::ClockCameRight => CLOCK_CAME_RIGHT,
            Self::ConfirmClock { .. } => CLOCK_CONFIRMED,
        }
    }
}

/// What a change to the history did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskOutput {
    /// The run started.
    Begun(TaskRunId),
    /// Who asked for a copy was recorded.
    Asked,
    /// The end was recorded.
    Finished,
    /// How many open runs were closed as interrupted.
    Interrupted(usize),
    /// What depends on the date waits, or goes on.
    Clock,
}

/// Why a run did not start or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TaskRefusal {
    /// A daily task that was already done on the day.
    #[error("the task was already done today")]
    DoneToday,
    /// The history keeps the runs of this task, so a run is asked for with a line of its own.
    #[error("the history keeps the runs of this task")]
    HasRuns,
    /// The run is not open: it ended, or was taken as interrupted.
    #[error("the run is not open")]
    NotOpen,
    /// No run was left open, the usual start of a server.
    #[error("no run was left open")]
    NothingOpen,
    /// Nothing waits for the date of the computer: somebody else confirmed it.
    #[error("nothing waits for the date of the computer")]
    ClockNotHeld,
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

/// A record a run could not read and left behind, by its number (item 6a). None of them is a
/// patron: the number goes to the log of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unread {
    /// A loan.
    Loan(i64),
    /// A hold.
    Hold(i64),
}

impl Unread {
    /// What it is, as the log names it.
    #[must_use]
    pub const fn kind(self) -> &'static str {
        match self {
            Self::Loan(_) => "loan",
            Self::Hold(_) => "hold",
        }
    }

    /// Its number.
    #[must_use]
    pub const fn number(self) -> i64 {
        match self {
            Self::Loan(number) | Self::Hold(number) => number,
        }
    }
}

/// One line of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRun {
    /// The day in the library's time zone.
    pub day: Date,
    /// When it started.
    pub started: Timestamp,
    /// When it ended, where that is recorded.
    pub ended: Option<Timestamp>,
    /// How it ended; `None` while it runs.
    pub outcome: Option<TaskOutcome>,
    /// The records it changed or queued.
    pub handled: u64,
    /// The records it had to leave.
    pub left_out: u64,
    /// The login of who asked for it; `None` when the server ran it by itself.
    pub asked_by: Option<String>,
}

/// What the history says of a task (item 14).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskPast {
    /// The latest run.
    pub last: Option<TaskRun>,
    /// The last day it was done, whether or not a run says so (item 8).
    pub last_done: Option<Date>,
    /// Why the latest copy did not leave the computer, when that is known (item 21a).
    pub trouble: Option<CopyTrouble>,
    /// The day of the oldest run the history keeps, however it ended.
    pub first_try: Option<Date>,
}

/// Why a copy did not leave the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyTrouble {
    /// The account or the password was refused.
    Key,
    /// The access was refused: permissions, or a clock that is wrong.
    Denied,
    /// The remote account is full.
    Full,
    /// The connection fell or was too slow.
    Network,
    /// The remote folder was not found.
    Missing,
    /// A part of the copy in the remote folder is damaged.
    Damaged,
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
    /// It runs only when somebody asks, because the library chose no days for it (item 21).
    OnlyAsked,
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
    /// For a task with days of its own, the last day it should have been done.
    pub expected: Option<Date>,
}

/// How the search index follows the database (item 22).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexState {
    /// The changes that are not in the search yet.
    pub waiting: u64,
    /// Whether the last try to put them there failed.
    pub failed: bool,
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
    /// The date of the computer is in doubt, and the task depends on it (clock.md, item 4).
    Held,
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

    /// How the search index follows the database; `None` when it could not be read.
    fn index(&self) -> Option<IndexState>;

    /// Runs `task` for `staff`, waiting a moment for its end. It blocks.
    fn run_now(&self, task: Task, staff: StaffId) -> AskedRun;
}

/// Whether the server should run `task` by itself on `today`. A monthly task waits for its
/// day, and one that failed today waits for tomorrow, since its work is long (item 24). Any
/// other task answers for itself when it begins.
#[must_use]
pub fn due(task: Task, past: &TaskPast, today: Date) -> bool {
    if task.cadence() != Cadence::Monthly {
        return true;
    }
    let tried_today = past.last.as_ref().is_some_and(|run| run.day == today);
    !tried_today
        && past
            .last_done
            .is_none_or(|day| day.saturating_add(MONTH.days()) <= today)
}

/// How long after the server starts a task that was not done yesterday is still not late:
/// every loop has tried by then (item 19).
const GRACE: SignedDuration = SignedDuration::from_hours(1);

/// Why a task needs somebody's attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    /// Its latest run failed.
    Failed,
    /// It found the database damaged (item 24a).
    Damaged,
    /// It did the rest of its work, and left these many records it could not read (item 6a).
    Unread(u64),
    /// It has not been done since this day, which is before yesterday.
    Since(Date),
    /// It was first tried on this day, which is before yesterday, and never ended.
    Never(Date),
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
    let last = past.last.as_ref();
    if last.and_then(|run| run.outcome) == Some(TaskOutcome::Failed) {
        return Some(Behind::Failed);
    }
    if task == Task::DatabaseCheck && last.is_some_and(|run| run.left_out > 0) {
        return Some(Behind::Damaged);
    }
    if let Some(run) = last.filter(|run| run.left_out > 0 && task.leaves_only_unread()) {
        return Some(Behind::Unread(run.left_out));
    }
    let up = now.timestamp().duration_since(schedule.up_since) >= GRACE;
    let expected = if task.cadence() == Cadence::Scheduled {
        // A long copy that is being made is not late.
        if last.is_some_and(|run| run.outcome.is_none()) {
            return None;
        }
        schedule.expected?
    } else if task.cadence() == Cadence::Monthly && past.last_done.is_some() {
        now.date()
            .checked_sub((MONTH + MONTHLY_SLACK).days())
            .ok()?
    } else {
        now.date().yesterday().ok()?
    };
    let late = |day: &Date| up && *day < expected && task.cadence() != Cadence::EachMinute;
    match past.last_done {
        Some(day) => Some(day).filter(late).map(Behind::Since),
        None => past.first_try.filter(late).map(Behind::Never),
    }
}

/// What the staff home says of the backup, for whoever answers for the library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupReminder {
    /// None was ever made.
    Never,
    /// The last one is this many days old.
    Days(i32),
}

/// Most days a backup may be old before the staff home says so.
const BACKUP_DAYS: i32 = 2;

/// Whether the staff home reminds of the backup (docs/specs/operations/system-health.md,
/// item 7a): the last one is more than two days old, or none was ever made.
///
/// A library that chose the days of its backup is reminded only once one of them failed or
/// was missed, so a weekly backup is not a daily reminder.
#[must_use]
pub fn backup_reminder(
    switch: TaskSwitch,
    schedule: TaskSchedule,
    past: &TaskPast,
    now: &Zoned,
) -> Option<BackupReminder> {
    if switch == TaskSwitch::On && behind(Task::Backup, switch, schedule, past, now).is_none() {
        return None;
    }
    let Some(day) = past.last_done else {
        return Some(BackupReminder::Never);
    };
    let days = now.date().since(day).ok()?.get_days();
    (days > BACKUP_DAYS).then_some(BackupReminder::Days(days))
}

/// When a task runs next: the next try of the server, or the first one of tomorrow for a
/// daily task already done today. `None` while the server has not said it.
#[must_use]
pub fn next_run(task: Task, schedule: TaskSchedule, past: &TaskPast, now: &Zoned) -> Option<Zoned> {
    let mut next = schedule.next?.to_zoned(now.time_zone().clone());
    if task.cadence() == Cadence::Monthly {
        let tomorrow = now.date().tomorrow().ok()?;
        let day = match past.last_done {
            Some(day) => day.checked_add(MONTH.days()).ok()?,
            None => next.date(),
        };
        let day = if due(task, past, now.date()) {
            day
        } else {
            day.max(tomorrow)
        };
        if day > next.date() {
            next = day.to_zoned(now.time_zone().clone()).ok()?;
        }
        return Some(next);
    }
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
        // `EdiFiles` is the last variant: a task added after it has to be listed.
        assert_eq!(Task::ALL.len(), Task::EdiFiles as usize + 1);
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
            first_try: None,
            trouble: None,
        }
    }

    fn up_since(moment: &str) -> TaskSchedule {
        TaskSchedule {
            up_since: at(moment).timestamp(),
            next: None,
            expected: None,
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

    /// Item 19: the first run was cut in the middle, and no other ended since.
    #[test]
    fn a_task_that_never_ended_is_late_from_its_first_try() {
        let now = at("2026-12-23T10:10:00[America/Sao_Paulo]");
        let up = up_since("2026-12-20T08:00:00[America/Sao_Paulo]");
        let tried = |day: i8, outcome| TaskPast {
            last: Some(TaskRun {
                day: now.date(),
                started: now.timestamp(),
                ended: None,
                outcome,
                handled: 0,
                left_out: 0,
                asked_by: None,
            }),
            last_done: None,
            first_try: Some(jiff::civil::date(2026, 12, day)),
            trouble: None,
        };
        let of = |task, past: &TaskPast| behind(task, TaskSwitch::On, up, past, &now);
        let since = |day| Some(Behind::Never(jiff::civil::date(2026, 12, day)));
        for outcome in [Some(TaskOutcome::Interrupted), None] {
            assert_eq!(of(Task::Fines, &tried(20, outcome)), since(20));
            assert_eq!(of(Task::RestoreRehearsal, &tried(20, outcome)), since(20));
            // Yesterday's may still end today.
            assert_eq!(of(Task::Fines, &tried(22, outcome)), None);
        }
        let cut = tried(20, Some(TaskOutcome::Interrupted));
        // The server has just started and is catching up, or the library turned it off.
        let started = up_since("2026-12-23T09:30:00[America/Sao_Paulo]");
        let fines = Task::Fines;
        assert_eq!(behind(fines, TaskSwitch::On, started, &cut, &now), None);
        assert_eq!(behind(fines, TaskSwitch::Off, up, &cut, &now), None);
        // A backup answers for its chosen days.
        let chosen = TaskSchedule {
            expected: Some(jiff::civil::date(2026, 12, 22)),
            ..up
        };
        let backup = |past| behind(Task::Backup, TaskSwitch::On, chosen, past, &now);
        assert_eq!(backup(&cut), since(20));
        assert_eq!(
            backup(&tried(22, Some(TaskOutcome::Interrupted))),
            None,
            "it was tried on its day"
        );
    }

    /// Item 19: a record that could not be read needs somebody, and a refused renewal does not.
    #[test]
    fn what_a_task_could_not_read_needs_attention() {
        let now = at("2026-12-23T08:10:00[America/Sao_Paulo]");
        let up = up_since("2026-12-23T08:00:00[America/Sao_Paulo]");
        let left = |left_out| TaskPast {
            last: Some(TaskRun {
                day: now.date(),
                started: now.timestamp(),
                ended: Some(now.timestamp()),
                outcome: Some(TaskOutcome::Done),
                handled: 5,
                left_out,
                asked_by: None,
            }),
            last_done: Some(now.date()),
            first_try: None,
            trouble: None,
        };
        let of = |task, left_out| behind(task, TaskSwitch::On, up, &left(left_out), &now);
        for task in [
            Task::Fines,
            Task::OverdueNotices,
            Task::DueNotices,
            Task::HoldReminders,
            Task::LongOverdue,
        ] {
            assert_eq!(of(task, 2), Some(Behind::Unread(2)), "{task:?}");
            assert_eq!(of(task, 0), None, "{task:?}");
        }
        assert_eq!(of(Task::AutoRenewals, 2), None);
    }

    #[test]
    fn a_failure_needs_attention_until_a_run_goes_well() {
        let up = up_since("2026-12-23T08:00:00[America/Sao_Paulo]");
        let now = at("2026-12-23T08:10:00[America/Sao_Paulo]");
        let ended = |outcome| TaskPast {
            last: Some(TaskRun {
                day: now.date(),
                started: now.timestamp(),
                ended: Some(now.timestamp()),
                outcome: Some(outcome),
                handled: 0,
                left_out: 0,
                asked_by: None,
            }),
            last_done: Some(jiff::civil::date(2026, 12, 22)),
            trouble: None,
            first_try: None,
        };
        let of = |outcome| behind(Task::Fines, TaskSwitch::On, up, &ended(outcome), &now);
        assert_eq!(of(TaskOutcome::Failed), Some(Behind::Failed));
        assert_eq!(of(TaskOutcome::Done), None);
        assert_eq!(of(TaskOutcome::Interrupted), None);
        // What the check of the database found damaged is no failure of the check, and what
        // another task left out is no damage.
        let mut found = ended(TaskOutcome::Done);
        found.last.as_mut().unwrap().left_out = 1;
        let of = |task| behind(task, TaskSwitch::On, up, &found, &now);
        assert_eq!(of(Task::DatabaseCheck), Some(Behind::Damaged));
        assert_eq!(of(Task::AutoRenewals), None);
    }

    /// Item 21: a copy follows the days the library chose, not every day.
    #[test]
    fn a_copy_is_late_only_after_a_day_it_was_due() {
        let now = at("2026-12-23T08:10:00[America/Sao_Paulo]");
        let weekly = |expected: Option<&str>| TaskSchedule {
            expected: expected.map(|day| day.parse().unwrap()),
            ..up_since("2026-12-01T08:00:00[America/Sao_Paulo]")
        };
        let late =
            |schedule, past: &TaskPast| behind(Task::Backup, TaskSwitch::On, schedule, past, &now);
        let monday = weekly(Some("2026-12-21"));
        assert_eq!(late(monday, &done("2026-12-21")), None);
        let since = Some(Behind::Since(jiff::civil::date(2026, 12, 14)));
        assert_eq!(late(monday, &done("2026-12-14")), since);
        assert_eq!(late(weekly(None), &done("2026-12-14")), None);
        // It is being made at this moment.
        let running = TaskPast {
            last: Some(TaskRun {
                day: now.date(),
                started: now.timestamp(),
                ended: None,
                outcome: None,
                handled: 0,
                left_out: 0,
                asked_by: None,
            }),
            ..done("2026-12-14")
        };
        assert_eq!(late(monday, &running), None);
    }

    /// System health, item 7a.
    #[test]
    fn the_home_reminds_of_a_backup_older_than_two_days_or_never_made() {
        let now = at("2026-12-23T08:10:00[America/Sao_Paulo]");
        let expected = |day: &str| TaskSchedule {
            expected: Some(day.parse().unwrap()),
            ..up_since("2026-12-01T08:00:00[America/Sao_Paulo]")
        };
        let night = expected("2026-12-22");
        let off = |past: &TaskPast| backup_reminder(TaskSwitch::Off, night, past, &now);
        assert_eq!(off(&TaskPast::default()), Some(BackupReminder::Never));
        assert_eq!(off(&done("2026-12-21")), None);
        assert_eq!(off(&done("2026-12-20")), Some(BackupReminder::Days(3)));
        let on = |schedule, past: &TaskPast| backup_reminder(TaskSwitch::On, schedule, past, &now);
        assert_eq!(
            on(night, &TaskPast::default()),
            None,
            "it comes at its hour"
        );
        assert_eq!(on(night, &done("2026-12-22")), None);
        assert_eq!(
            on(night, &done("2026-12-19")),
            Some(BackupReminder::Days(4))
        );
        // Once a week, by the library's own choice.
        let weekly = expected("2026-12-18");
        assert_eq!(on(weekly, &done("2026-12-18")), None);
        assert_eq!(
            on(weekly, &done("2026-12-11")),
            Some(BackupReminder::Days(12))
        );
    }

    /// Item 24: once in thirty days, tried once a day while it fails.
    #[test]
    fn a_monthly_task_waits_for_its_day_and_is_late_two_days_after_it() {
        let task = Task::RestoreRehearsal;
        let now = at("2026-12-31T08:10:00[America/Sao_Paulo]");
        let today = now.date();
        assert!(due(task, &TaskPast::default(), today));
        assert!(due(task, &done("2026-12-01"), today));
        assert!(!due(task, &done("2026-12-02"), today));
        assert!(due(Task::Fines, &done("2026-12-31"), today));
        let failed = TaskPast {
            last: Some(TaskRun {
                day: today,
                started: now.timestamp(),
                ended: Some(now.timestamp()),
                outcome: Some(TaskOutcome::Failed),
                handled: 0,
                left_out: 0,
                asked_by: None,
            }),
            ..done("2026-11-01")
        };
        assert!(!due(task, &failed, today));
        assert!(due(task, &failed, today.tomorrow().unwrap()));

        let up = TaskSchedule {
            next: Some(at("2026-12-31T09:00:00[America/Sao_Paulo]").timestamp()),
            ..up_since("2026-12-20T08:00:00[America/Sao_Paulo]")
        };
        let late = |past: &TaskPast| behind(task, TaskSwitch::On, up, past, &now);
        assert_eq!(late(&done("2026-11-29")), None);
        let since = Some(Behind::Since(jiff::civil::date(2026, 11, 28)));
        assert_eq!(late(&done("2026-11-28")), since);
        assert_eq!(late(&failed), Some(Behind::Failed));

        let next = |past: &TaskPast| {
            next_run(task, up, past, &now).map(|next| next.datetime().to_string())
        };
        let hour = Some("2026-12-31T09:00:00".to_owned());
        assert_eq!(next(&TaskPast::default()), hour);
        assert_eq!(next(&done("2026-12-01")), hour);
        let day = Some("2027-01-09T00:00:00".to_owned());
        assert_eq!(next(&done("2026-12-10")), day);
        assert_eq!(next(&failed), Some("2027-01-01T00:00:00".to_owned()));
    }

    #[test]
    fn a_daily_task_done_today_runs_again_on_the_first_try_of_tomorrow() {
        let now = at("2026-12-23T15:05:00[America/Sao_Paulo]");
        let schedule = TaskSchedule {
            up_since: now.timestamp(),
            next: Some(at("2026-12-23T15:20:00[America/Sao_Paulo]").timestamp()),
            expected: None,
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
