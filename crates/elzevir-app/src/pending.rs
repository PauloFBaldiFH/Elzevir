// SPDX-License-Identifier: GPL-3.0-or-later
//! What waits for the circulation desk, counted for the staff home
//! (`docs/UI_BIBFRAME_INTERACTION_SPEC.md`, §22 item 14).

use elzevir_domain::catalog::BranchId;
use jiff::Timestamp;

use crate::enrolments_ending::EndingReader;
use crate::outside_ages::OutsideAgesReader;
use crate::overdue_loans::OverdueReader;
use crate::staff::StaffId;

/// The desk's pending work. Only counts: no patron is named.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PendingCounts {
    /// Loans past their due time whose Item is not lost; at a branch, the loans made there.
    pub overdue: u64,
    /// Holds waiting on the hold shelf; at a branch, those to be picked up there.
    pub waiting_holds: u64,
    /// Those of the waiting holds whose patrons asked to cancel them (Koha: `mainpage.pl`,
    /// `holds_with_cancellation_requests`).
    pub cancellation_requests: u64,
    /// Holds still in the queue whose patrons asked the staff to cancel them, at the branch
    /// where they are to be picked up.
    pub queued_requests: u64,
    /// Notices queued to be printed.
    pub notices_to_print: u64,
}

/// Counting failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("pending counts unavailable: {0}")]
pub struct PendingError(pub String);

/// Counts the desk's pending work.
pub trait PendingReader: Send + Sync {
    /// The counts at `now`, at `branch` (the session's active branch, interface §22
    /// item 14) or at every branch. The notices to print are those of the patrons `actor`
    /// sees, whatever the branch (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn pending(
        &self,
        actor: StaffId,
        now: Timestamp,
        branch: Option<BranchId>,
    ) -> Result<PendingCounts, PendingError>;
}

/// The Circulation hub's work lists, each counted as its page opens (interface §22 item
/// 19): every branch, the holds to pull from the list's opening days. Only counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CirculationWork {
    /// Rows of the list of holds to pull: Instances with Items on the shelf for holds; at a
    /// branch, Items on its shelves.
    pub holds_to_pull: u64,
    /// Loans overdue, lost Items left out; at a branch, the loans made there.
    pub overdue: u64,
    /// Holds set aside and waiting for pickup; at a branch, those to be picked up there.
    pub waiting_holds: u64,
    /// Items on the hold shelf whose hold the hourly run ended, to collect; at a branch, those
    /// on its shelf (docs/specs/circulation/holds.md, item 26a).
    pub left_on_hold_shelf: u64,
    /// Notices queued to be printed.
    pub notices_to_print: u64,
    /// Patrons' notes on loans that nobody has seen; at a branch, of the loans made there
    /// (docs/specs/circulation/loan-notes.md, item 6).
    pub loan_notes: u64,
    /// Items patrons say they returned, still to be found; at a branch, those that should
    /// be there (docs/specs/circulation/return-claims.md, item 27).
    pub claimed_items: u64,
}

/// The Circulation domain's reading port for the hub page. The page shows each count only
/// to staff whose access to its list passes (the circulation permission, and the holds
/// permission for the waiting holds), so the port itself names no patron.
pub trait CirculationPending: Send + Sync {
    /// The counts at `now`, at `branch` or at every branch, each equal to its list opened
    /// at the same branch. The notices to print are those of the patrons `actor` sees.
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn circulation_work(
        &self,
        actor: StaffId,
        now: &jiff::Zoned,
        branch: Option<BranchId>,
    ) -> Result<CirculationWork, PendingError>;
}

/// The Patrons hub's work lists, counted as their pages open (interface §22 item 19).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PatronsWork {
    /// Patrons' requests to change their details, waiting for staff
    /// (docs/specs/opac/patron-account.md, items 47 to 53).
    pub detail_requests: u64,
    /// Patrons' requests to erase their data, waiting for staff (items 79 to 83 there).
    pub erasure_requests: u64,
    /// Patrons' requests for the statement that they owe nothing
    /// (docs/specs/circulation/discharge.md, item 21a).
    pub discharge_requests: u64,
}

/// The Patrons domain's reading port for the hub page. The page shows the count only to
/// staff who review the requests; the port names no patron.
pub trait PatronsPending: Send + Sync {
    /// The counts now, of the patrons `actor` sees
    /// (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    /// [`PendingError`] when storage fails.
    fn patrons_work(&self, actor: StaffId) -> Result<PatronsWork, PendingError>;
}

/// Every reading port of pending work the staff pages use: the home's counts and each
/// hub's. One implementation serves them all.
pub trait HubPending:
    PendingReader
    + OverdueReader
    + CirculationPending
    + PatronsPending
    + EndingReader
    + OutsideAgesReader
{
}

impl<T> HubPending for T where
    T: PendingReader
        + OverdueReader
        + CirculationPending
        + PatronsPending
        + EndingReader
        + OutsideAgesReader
{
}
