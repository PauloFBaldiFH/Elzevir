// SPDX-License-Identifier: GPL-3.0-or-later
//! Statements that a patron owes nothing (docs/specs/circulation/discharge.md).

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::discharge::{DischargeCode, DischargeKind, DischargeObstacle};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::CirculationDeskError;

/// Most characters of the reason of a reversal.
pub const MAX_REVERSAL_REASON_CHARS: usize = 500;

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
        let reason = self.reason.trim();
        match reason.chars().count() {
            0 => Err(DischargeRefusal::ReasonRequired),
            length if length > MAX_REVERSAL_REASON_CHARS => {
                Err(DischargeRefusal::ReasonTooLong { length })
            }
            _ => Ok(reason),
        }
    }
}

/// What the staff do with statements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DischargeCommand {
    /// Issues one "on the date", which changes nothing else.
    IssueOnDate(IssueDischarge),
    /// Issues a "closing", with everything it changes on the record (item 12).
    Close(IssueDischarge),
    /// Takes one back.
    Reverse(ReverseDischarge),
}

impl DischargeCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::IssueOnDate(_) => "circ.issue_discharge",
            Self::Close(_) => "circ.close_with_discharge",
            Self::Reverse(_) => "circ.reverse_discharge",
        }
    }

    /// The desk that sends it.
    #[must_use]
    pub const fn desk(&self) -> BranchId {
        match self {
            Self::IssueOnDate(issue) | Self::Close(issue) => issue.desk,
            Self::Reverse(reverse) => reverse.desk,
        }
    }

    /// Whom the statement is about.
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::IssueOnDate(issue) | Self::Close(issue) => issue.patron,
            Self::Reverse(reverse) => reverse.patron,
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
    /// No reason was written.
    #[error("a reversal needs a reason")]
    ReasonRequired,
    /// The reason is longer than [`MAX_REVERSAL_REASON_CHARS`].
    #[error("the reason has {length} characters, more than {MAX_REVERSAL_REASON_CHARS}")]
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

/// Reads the statements.
pub trait DischargeReader: Send + Sync {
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
}
