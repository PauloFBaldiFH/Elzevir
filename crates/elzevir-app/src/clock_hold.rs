// SPDX-License-Identifier: GPL-3.0-or-later
//! What waits while the date of the computer is in doubt (docs/specs/operations/clock.md).

use elzevir_domain::catalog::ItemId;
use elzevir_domain::clock::{ClockDoubt, doubt};
use jiff::Timestamp;
use jiff::civil::DateTime;
use serde::{Deserialize, Serialize};

use crate::staff::StaffId;
use crate::system_health::HealthUnread;
use crate::tasks::Task;

/// The names of the three commands in the audit log, where the store reads the state from.
pub const CLOCK_HELD: &str = "tasks.clock_held";
/// See [`CLOCK_HELD`].
pub const CLOCK_CAME_RIGHT: &str = "tasks.clock_came_right";
/// See [`CLOCK_HELD`].
pub const CLOCK_CONFIRMED: &str = "tasks.clock_confirmed";

/// How many loans in doubt the page lists.
pub const LOANS_SHOWN: usize = 50;

/// The date of the computer, in doubt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClockHold {
    /// The last moment recorded before the doubt.
    pub last: Timestamp,
    /// What the clock said when it was doubted.
    pub found: Timestamp,
    /// The newest loan then: those after it were dated by the clock in doubt.
    pub loan: i64,
    /// The newest renewal then.
    pub renewal: i64,
}

impl ClockHold {
    /// Why the date `now` is still in doubt; `None` once the clock was set right.
    #[must_use]
    pub fn doubt(&self, now: Timestamp) -> Option<ClockDoubt> {
        doubt(self.last, now)
    }
}

/// A loan made or renewed while the date was in doubt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoanInDoubt {
    /// The Item lent.
    pub item: ItemId,
    /// Its barcode, if it has one.
    pub barcode: Option<String>,
    /// The title of its Instance.
    pub title: String,
    /// When the loan is due, by the date in doubt.
    pub due: DateTime,
}

/// The loans in doubt that are still open.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LoansInDoubt {
    /// How many there are.
    pub total: u64,
    /// The first [`LOANS_SHOWN`], by due date.
    pub first: Vec<LoanInDoubt>,
}

/// What the store knows of the date of the computer.
pub trait StoredClock {
    /// The date in doubt that waits for an answer; `None` when nothing waits.
    ///
    /// # Errors
    /// The database could not be read.
    fn clock_hold(&self) -> Result<Option<ClockHold>, HealthUnread>;

    /// The doubt of `now` against the last moment the server was seen working; `None` when
    /// the date can be trusted, as in a library that recorded nothing yet.
    ///
    /// # Errors
    /// The database could not be read.
    fn clock_doubt(&self, now: Timestamp) -> Result<Option<ClockHold>, HealthUnread>;

    /// Whether anybody worked with the date in doubt since it was held.
    ///
    /// # Errors
    /// The database could not be read.
    fn worked_while_held(&self) -> Result<bool, HealthUnread>;

    /// The open loans of `hold`.
    ///
    /// # Errors
    /// The database could not be read.
    fn loans_in_doubt(&self, hold: &ClockHold) -> Result<LoansInDoubt, HealthUnread>;
}

/// The date of the computer, as the staff pages reach it. Implemented by the binary.
pub trait ClockWatch: Send + Sync {
    /// The date in doubt, from memory: every staff page asks.
    fn held(&self) -> Option<ClockHold>;

    /// The open loans of `hold`; `None` when they could not be read. It blocks.
    fn loans(&self, hold: &ClockHold) -> Option<LoansInDoubt>;

    /// Records that `staff` says the date is right; `false` when it could not be recorded.
    /// It blocks.
    fn confirm(&self, staff: StaffId) -> bool;
}

/// Whether `task` waits while the date is in doubt (item 4): every one that charges, tells,
/// ends or deletes by the date. The covers, the copies and what only reads hurt nobody on a wrong day.
#[must_use]
pub const fn waits(task: Task) -> bool {
    !matches!(
        task,
        Task::Covers
            | Task::DatabaseCheck
            | Task::RestoreRehearsal
            | Task::Backup
            | Task::RemoteCopy
    )
}
