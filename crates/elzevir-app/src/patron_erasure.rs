// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking on the OPAC for their data to be erased, and the staff carrying it out
//! or declining it with a reason (docs/specs/opac/patron-account.md, items 79 to 83;
//! docs/specs/circulation/lgpd.md, items 48 to 50).
//!
//! Koha has no such request: the staff anonymize or delete a patron with no trace of who
//! asked.

use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::patron_account::PatronAccountError;
use crate::patrons::PatronRefusal;
use crate::staff::StaffId;

/// Most characters of the reason for declining.
pub const MAX_ANSWER: usize = 500;

/// A write on a patron's request to erase their data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErasureCommand {
    /// The patron asks; one that waits keeps its day, an answered one starts again.
    Ask {
        /// The patron.
        patron: PatronId,
        /// When they asked.
        at: Timestamp,
    },
    /// The patron takes back a request that waits.
    Withdraw(PatronId),
    /// The staff anonymize the patron because of the request that waits.
    Approve(PatronId),
    /// The staff decline the request that waits.
    Decline {
        /// The patron.
        patron: PatronId,
        /// Why, for the patron to read.
        answer: String,
        /// When it was declined.
        at: Timestamp,
    },
}

impl ErasureCommand {
    /// Short, stable name for the audit log.
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Ask { .. } => "patrons.ask_erasure",
            Self::Withdraw(_) => "patrons.withdraw_erasure",
            Self::Approve(_) => "patrons.approve_erasure",
            Self::Decline { .. } => "patrons.decline_erasure",
        }
    }

    /// The patron it is about: all that `audit_log` keeps (item 83).
    #[must_use]
    pub const fn patron(&self) -> PatronId {
        match self {
            Self::Ask { patron, .. }
            | Self::Withdraw(patron)
            | Self::Approve(patron)
            | Self::Decline { patron, .. } => *patron,
        }
    }
}

/// The reason for declining with its ends trimmed.
///
/// # Errors
/// [`PatronRefusal::BadErasureAnswer`] when it is empty or longer than [`MAX_ANSWER`]
/// (item 82).
pub fn checked_answer(answer: &str) -> Result<&str, PatronRefusal> {
    let answer = answer.trim();
    if answer.is_empty() || answer.chars().count() > MAX_ANSWER {
        return Err(PatronRefusal::BadErasureAnswer);
    }
    Ok(answer)
}

/// What a write on a request did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ErasureOutput {
    /// The request waits for the staff.
    Asked(PatronId),
    /// The patron took it back.
    Withdrawn(PatronId),
    /// The staff declined it.
    Declined(PatronId),
}

/// What stands in the way of erasing a patron's data, and the balance that stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErasureObstacles {
    /// Open loans: none may be left.
    pub loans: u64,
    /// Active holds: none may be left.
    pub holds: u64,
    /// What the patron owes, which stays on the account and stops nothing.
    pub owed: Money,
}

impl ErasureObstacles {
    /// Whether the request can be carried out now.
    #[must_use]
    pub const fn none(&self) -> bool {
        self.loans == 0 && self.holds == 0
    }
}

/// How far a patron's request went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErasureState {
    /// It waits for the staff.
    Waiting {
        /// When the patron asked.
        asked_at: Timestamp,
    },
    /// The library declined it.
    Declined {
        /// When.
        answered_at: Timestamp,
        /// Why.
        answer: String,
    },
}

/// The patron's own request, for the Privacy page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnErasure {
    /// The last request, if any.
    pub state: Option<ErasureState>,
    /// What stands in the way now.
    pub obstacles: ErasureObstacles,
    /// How many days the patron has to withdraw it before the account is closed; zero for no
    /// end (docs/specs/opac/privacy-policy-consent.md, item 14).
    pub reflection_days: u32,
    /// Whether the account was closed for this request.
    pub closed: bool,
}

/// A request that waits, for the staff list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErasureRequest {
    /// The patron.
    pub patron: PatronId,
    /// Their name, first name first.
    pub name: String,
    /// Their card number.
    pub cardnumber: String,
    /// When they asked.
    pub asked_at: Timestamp,
    /// What stands in the way now.
    pub obstacles: ErasureObstacles,
}

/// The requests to erase data. The staff's answers go through
/// [`crate::patrons::PatronDesk::apply`], as the other writes of the staff.
pub trait ErasureRequests: Send + Sync {
    /// The patron's request and what stands in the way; `None` for a patron gone or
    /// anonymized.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn own(&self, patron: PatronId) -> Result<Option<OwnErasure>, PatronAccountError>;

    /// The patron asks, or takes the request back, with no staff member acting.
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails or the command is one of the staff.
    fn send(
        &self,
        command: ErasureCommand,
    ) -> Result<Result<ErasureOutput, PatronRefusal>, PatronAccountError>;

    /// The requests that wait, oldest first,
    /// among the patrons `actor` sees (docs/specs/operations/staff-profiles.md, item 42b).
    ///
    /// # Errors
    /// [`PatronAccountError`] when storage fails.
    fn waiting(&self, actor: StaffId) -> Result<Vec<ErasureRequest>, PatronAccountError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_is_needed_and_fits() {
        assert_eq!(
            checked_answer("  Há um processo aberto. "),
            Ok("Há um processo aberto.")
        );
        assert_eq!(checked_answer(" \n"), Err(PatronRefusal::BadErasureAnswer));
        assert!(checked_answer(&"á".repeat(MAX_ANSWER)).is_ok());
        assert_eq!(
            checked_answer(&"á".repeat(MAX_ANSWER + 1)),
            Err(PatronRefusal::BadErasureAnswer)
        );
    }

    #[test]
    fn a_debt_does_not_stand_in_the_way() {
        let owing = ErasureObstacles {
            loans: 0,
            holds: 0,
            owed: Money(500),
        };
        assert!(owing.none());
        assert!(!ErasureObstacles { loans: 1, ..owing }.none());
        assert!(!ErasureObstacles { holds: 1, ..owing }.none());
    }
}
