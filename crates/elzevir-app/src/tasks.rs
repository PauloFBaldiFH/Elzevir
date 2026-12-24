// SPDX-License-Identifier: GPL-3.0-or-later
//! The tasks the server runs by itself, and the history of their runs
//! (docs/specs/operations/tasks.md).

use jiff::Timestamp;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

/// How many days the history of a task goes back (item 12).
pub const KEPT_DAYS: i32 = 90;

/// How often a task runs while the server is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cadence {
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
        }
    }

    /// How often it runs.
    #[must_use]
    pub const fn cadence(self) -> Cadence {
        match self {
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_task_is_listed_once_with_a_name_of_its_own() {
        let names: BTreeSet<&str> = Task::ALL.iter().map(|task| task.as_str()).collect();
        assert_eq!(names.len(), Task::ALL.len());
        // `ImportBatches` is the last variant: a task added after it has to be listed.
        assert_eq!(Task::ALL.len(), Task::ImportBatches as usize + 1);
    }
}
