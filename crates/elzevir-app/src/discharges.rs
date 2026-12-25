// SPDX-License-Identifier: GPL-3.0-or-later
//! Statements that a patron owes nothing (docs/specs/circulation/discharge.md).

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::discharge::{DischargeCode, DischargeKind, DischargeObstacle};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::CirculationDeskError;
use crate::discharge_classes::{ClassPage, ClassPreview, ClassRow};
use crate::patron_batches::BatchId;
use crate::staff::StaffId;

/// Most characters of the reason of a reversal, or of a request declined.
pub const MAX_REASON_CHARS: usize = 500;

/// How many requests a page of the staff list has (item 21a).
pub const REQUESTS_PER_PAGE: usize = 50;

/// A statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DischargeId(pub i64);

/// States that a patron owes nothing (items 6 and 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueDischarge {
    /// The patron.
    pub patron: PatronId,
    /// The desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// Reverses a statement issued by mistake, or of a patron who came back (items 17 and 18).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReverseDischarge {
    /// The patron.
    pub patron: PatronId,
    /// Which of their statements.
    pub discharge: DischargeId,
    /// Why, for the staff.
    pub reason: String,
    /// The desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

impl ReverseDischarge {
    /// The reason as stored: trimmed.
    ///
    /// # Errors
    ///
    /// A [`DischargeRefusal`] for a missing or too long reason.
    pub fn checked_reason(&self) -> Result<&str, DischargeRefusal> {
        checked(&self.reason)
    }
}

/// Asks for a statement (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskDischarge {
    /// The patron.
    pub patron: PatronId,
    /// Which of the two kinds.
    pub kind: DischargeKind,
    /// The desk that records it in the patron's name; `None` when the patron asks.
    pub desk: Option<BranchId>,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// The patron takes back a request that waits (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WithdrawDischarge {
    /// The patron.
    pub patron: PatronId,
    /// Their request.
    pub request: DischargeId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// The staff decline a request that waits (item 21a).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclineDischarge {
    /// The patron.
    pub patron: PatronId,
    /// Their request.
    pub request: DischargeId,
    /// Why, for the patron to read.
    pub reason: String,
    /// The desk.
    pub desk: BranchId,
    /// When, in the library's time zone.
    pub at: Zoned,
}

impl DeclineDischarge {
    /// The reason as stored: trimmed.
    ///
    /// # Errors
    ///
    /// A [`DischargeRefusal`] for a missing or too long reason.
    pub fn checked_reason(&self) -> Result<&str, DischargeRefusal> {
        checked(&self.reason)
    }
}

fn checked(reason: &str) -> Result<&str, DischargeRefusal> {
    let reason = reason.trim();
    match reason.chars().count() {
        0 => Err(DischargeRefusal::ReasonRequired),
        length if length > MAX_REASON_CHARS => Err(DischargeRefusal::ReasonTooLong { length }),
        _ => Ok(reason),
    }
}

/// What the staff do with statements, and the patron with their request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DischargeCommand {
    /// Issues one "on the date", which changes nothing else.
    IssueOnDate(IssueDischarge),
    /// Issues a "closing", with everything it changes on the record (item 12).
    Close(IssueDischarge),
    /// Takes one back.
    Reverse(ReverseDischarge),
    /// Asks for one (item 21).
    Ask(AskDischarge),
    /// The patron takes their request back.
    Withdraw(WithdrawDischarge),
    /// Declines a request.
    Decline(DeclineDischarge),
}

impl DischargeCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::IssueOnDate(_) => "circ.issue_discharge",
            Self::Close(_) => "circ.close_with_discharge",
            Self::Reverse(_) => "circ.reverse_discharge",
            Self::Ask(_) => "circ.ask_discharge",
            Self::Withdraw(_) => "circ.withdraw_discharge_request",
            Self::Decline(_) => "circ.decline_discharge_request",
        }
    }

    /// The desk that sends it; `None` when the patron does.
    #[must_use]
    pub const fn desk(&self) -> Option<BranchId> {
        match self {
            Self::IssueOnDate(issue) | Self::Close(issue) => Some(issue.desk),
            Self::Reverse(reverse) => Some(reverse.desk),
            Self::Ask(ask) => ask.desk,
            Self::Withdraw(_) => None,
            Self::Decline(decline) => Some(decline.desk),
        }
    }

    /// Whom the statement is about.
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::IssueOnDate(issue) | Self::Close(issue) => issue.patron,
            Self::Reverse(reverse) => reverse.patron,
            Self::Ask(ask) => ask.patron,
            Self::Withdraw(withdraw) => withdraw.patron,
            Self::Decline(decline) => decline.patron,
        }
    }
}

/// Why a statement was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DischargeRefusal {
    /// The library does not issue statements (item 11).
    #[error("the library does not issue discharges")]
    NotOffered,
    /// There is no such patron.
    #[error("no such patron")]
    UnknownPatron,
    /// The patron has loans in progress or owes money; everything that stops it (item 1).
    #[error("{0:?} stop the discharge")]
    Obstacles(Vec<DischargeObstacle>),
    /// A closing is in force: no other statement is issued until it is reversed (item 16).
    #[error("the record was closed on {on}")]
    ClosedAlready {
        /// The day it was closed.
        on: Date,
        /// The account that closed it, while it exists.
        by: Option<String>,
    },
    /// The patron has no such statement.
    #[error("the patron has no such statement")]
    UnknownDischarge,
    /// It was reversed before, at another desk perhaps (item 19).
    #[error("the statement was reversed on {on}")]
    ReversedAlready {
        /// The day it was reversed.
        on: Date,
        /// The account that reversed it, while it exists.
        by: Option<String>,
    },
    /// The patron already has a request waiting, which nothing changed (item 21).
    #[error("a request waits since {on}")]
    AskedAlready {
        /// The day it was made.
        on: Date,
    },
    /// The request no longer waits: withdrawn, or answered at another desk (edge case 3b).
    #[error("the request no longer waits")]
    NotWaiting,
    /// No class has this number.
    #[error("there is no such class")]
    UnknownClass,
    /// The class ended, or was reversed.
    #[error("the class has ended")]
    ClassEnded,
    /// The whole class was reversed before (item 24d).
    #[error("the class was reversed")]
    ClassReversed,
    /// Nobody, or more patrons than a slice of a class takes.
    #[error("a slice of a class has another size")]
    ClassSize,
    /// No reason was written.
    #[error("a reversal, or declining a request, needs a reason")]
    ReasonRequired,
    /// The reason is longer than [`MAX_REASON_CHARS`].
    #[error("the reason has {length} characters, more than {MAX_REASON_CHARS}")]
    ReasonTooLong {
        /// How many characters it has.
        length: usize,
    },
}

impl DischargeRefusal {
    /// The message shown to the operator.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::NotOffered => "discharges-not-offered",
            Self::UnknownPatron => "discharges-unknown-patron",
            Self::Obstacles(_) => "discharges-refused",
            Self::ClosedAlready { .. } => "discharges-closed-already",
            Self::UnknownDischarge => "discharges-unknown",
            Self::ReversedAlready { .. } => "discharges-reversed-already",
            Self::AskedAlready { .. } => "discharges-asked-already",
            Self::NotWaiting => "discharges-not-waiting",
            Self::UnknownClass => "discharge-class-unknown",
            Self::ClassEnded => "discharge-class-ended",
            Self::ClassReversed => "discharge-class-reversed-already",
            Self::ClassSize => "discharge-class-size",
            Self::ReasonRequired => "discharges-reason-required",
            Self::ReasonTooLong { .. } => "discharges-reason-long",
        }
    }
}

/// A statement issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discharge {
    /// The statement.
    pub id: DischargeId,
    /// Its kind.
    pub kind: DischargeKind,
    /// When it was issued.
    pub issued: Zoned,
    /// The account that issued it, while it exists.
    pub by: Option<String>,
    /// The branch that issued it, while it exists.
    pub branch: Option<String>,
    /// Its code; `None` on one that came from Koha.
    pub code: Option<DischargeCode>,
    /// Its reversal, once it was reversed.
    pub reversed: Option<Reversal>,
}

impl Discharge {
    /// Whether it is a closing that nobody reversed (item 16).
    #[must_use]
    pub fn closes(&self) -> bool {
        self.kind == DischargeKind::Closing && self.reversed.is_none()
    }
}

/// The reversal of a statement (item 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reversal {
    /// When.
    pub at: Zoned,
    /// The account that reversed it, while it exists.
    pub by: Option<String>,
    /// Why, for the staff.
    pub reason: Option<String>,
}

/// A request that waits for the library (item 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DischargeRequest {
    /// The request, which becomes the statement when it is met.
    pub id: DischargeId,
    /// The kind asked for.
    pub kind: DischargeKind,
    /// When.
    pub asked: Zoned,
    /// Who recorded it at the desk.
    pub recorded: Recorded,
}

/// Who made a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// The patron, on their account.
    ByPatron,
    /// The staff, in the patron's name, with their account while it exists.
    AtDesk(Option<String>),
}

/// A request the library declined (item 21a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclinedRequest {
    /// The kind asked for.
    pub kind: DischargeKind,
    /// When it was declined.
    pub at: Zoned,
    /// Why, for the patron to read.
    pub reason: String,
}

/// What became of the patron's last request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PatronRequests {
    /// The one that waits.
    pub waiting: Option<DischargeRequest>,
    /// The last one, declined, while nothing came after it (item 21b).
    pub declined: Option<DeclinedRequest>,
}

/// One line of the staff list of requests (item 21a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingDischarge {
    /// The request.
    pub request: DischargeRequest,
    /// Whose.
    pub patron: PatronId,
    /// Their name, first name first.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// What stops it now; empty when it can be issued.
    pub obstacles: Vec<DischargeObstacle>,
}

/// A page of the staff list of requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WaitingDischarges {
    /// How many wait, on every page.
    pub total: usize,
    /// The page's, oldest first.
    pub rows: Vec<WaitingDischarge>,
}

/// All that a code tells whoever has it (item 23): never the name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfirmedDischarge {
    /// The kind.
    pub kind: DischargeKind,
    /// When it was issued.
    pub issued: Zoned,
    /// The branch that issued it, while it exists.
    pub branch: Option<String>,
    /// The patron's initials.
    pub initials: String,
}

/// Reads the statements and the requests, and writes what the patrons do with theirs.
pub trait Discharges: Send + Sync {
    /// The statements issued to `patron`, newest first.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn discharges(&self, patron: PatronId) -> Result<Vec<Discharge>, CirculationDeskError>;

    /// What the patron's guarantees owe together, whether their category limits it or not
    /// (item 5).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn guarantees_owe(&self, patron: PatronId) -> Result<Money, CirculationDeskError>;

    /// The request of `patron` that waits, or the last one, declined.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn requests(&self, patron: PatronId) -> Result<PatronRequests, CirculationDeskError>;

    /// The requests that wait, oldest first: `page`, from 1,
    /// among the patrons `actor` sees (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn waiting(
        &self,
        actor: StaffId,
        page: usize,
    ) -> Result<WaitingDischarges, CirculationDeskError>;

    /// What `code` confirms; `None`, with no reason, for one that confirms nothing.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn confirm(
        &self,
        code: &DischargeCode,
    ) -> Result<Option<ConfirmedDischarge>, CirculationDeskError>;

    /// What a class with the patrons of these card numbers would do (item 24a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn class_preview(
        &self,
        actor: StaffId,
        cards: &[String],
    ) -> Result<ClassPreview, CirculationDeskError>;

    /// The classes, the newest first: `page`, from 1, of
    /// [`BATCH_PAGE`](crate::patron_batches::BATCH_PAGE); and how many there are.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn classes(&self, page: usize) -> Result<(Vec<ClassRow>, usize), CirculationDeskError>;

    /// One class, with a page of its statements, from 1; `None` when there is none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn class(&self, id: BatchId, page: usize) -> Result<Option<ClassPage>, CirculationDeskError>;

    /// The patron asks or withdraws, with no staff member acting.
    ///
    /// # Errors
    ///
    /// When the rules refuse it, when storage fails, or when only the staff may send the
    /// command.
    fn send_own(&self, command: DischargeCommand) -> Result<DischargeId, CirculationDeskError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_needed_and_fits() {
        assert_eq!(checked("  Falta um livro. "), Ok("Falta um livro."));
        assert_eq!(checked(" \n"), Err(DischargeRefusal::ReasonRequired));
        assert!(checked(&"á".repeat(MAX_REASON_CHARS)).is_ok());
        assert_eq!(
            checked(&"á".repeat(MAX_REASON_CHARS + 1)),
            Err(DischargeRefusal::ReasonTooLong {
                length: MAX_REASON_CHARS + 1
            })
        );
    }
}
