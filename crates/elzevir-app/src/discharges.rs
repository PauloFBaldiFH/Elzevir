// SPDX-License-Identifier: GPL-3.0-or-later
//! Statements that a patron owes nothing (docs/specs/circulation/discharge.md).

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::discharge::{DischargeCode, DischargeKind, DischargeObstacle};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::circulation_rules::CirculationDeskError;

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

/// What the staff do with statements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DischargeCommand {
    /// Issues one "on the date", which changes nothing else.
    IssueOnDate(IssueDischarge),
}

impl DischargeCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::IssueOnDate(_) => "circ.issue_discharge",
        }
    }

    /// The desk that sends it.
    #[must_use]
    pub const fn desk(&self) -> BranchId {
        match self {
            Self::IssueOnDate(issue) => issue.desk,
        }
    }

    /// Whom the statement is about.
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::IssueOnDate(issue) => issue.patron,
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
}

impl DischargeRefusal {
    /// The message shown to the operator.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::NotOffered => "discharges-not-offered",
            Self::UnknownPatron => "discharges-unknown-patron",
            Self::Obstacles(_) => "discharges-refused",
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
