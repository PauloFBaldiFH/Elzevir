// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of the "not for loan" status an Item gets when it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2a).

use elzevir_domain::catalog::PolicyId;
pub use elzevir_domain::desk_status::{DeskMoment, DeskStatusRule, StatusMove};
use serde::{Deserialize, Serialize};

use crate::item_status::MAX_STATUS_NUMBER;
use crate::order_line_items::ON_ORDER;

/// Changes one rule. A rule is found by its moment, its policy and the status it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeskStatusChange {
    /// Writes the rule, in the place of the one for the same status.
    Set(DeskStatusRule),
    /// Takes the rule out.
    Remove {
        /// When the rule applies.
        moment: DeskMoment,
        /// The policy it is for.
        policy: Option<PolicyId>,
        /// The status it reads.
        from: i64,
    },
    /// Says whether an Item with a status fills holds (holds.md, item 13).
    FillsHolds {
        /// The status, below zero: the ones above never do.
        status: i64,
        /// Whether it fills them.
        fills: bool,
    },
    /// Says whether an Item with a status is read at the library, though it is not lent
    /// (docs/specs/opac/search-and-record.md, item 4a).
    ReadHere {
        /// The status.
        status: i64,
        /// Whether it is read there.
        read_here: bool,
    },
}

impl DeskStatusChange {
    /// The policy whose Items the rule is for.
    #[must_use]
    pub const fn policy(&self) -> Option<PolicyId> {
        match self {
            Self::Set(rule) => rule.policy,
            Self::Remove { policy, .. } => *policy,
            Self::FillsHolds { .. } | Self::ReadHere { .. } => None,
        }
    }
}

/// Why a change of a rule was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum DeskStatusRefusal {
    /// A status is outside the numbers an Item may have.
    #[error("the status number is out of range")]
    BadNumber,
    /// The rule leaves the status as it is.
    #[error("the rule gives the status the item already has")]
    SameStatus,
    /// A loan has nobody to tell: its rule gives a status.
    #[error("a rule for checkout gives a status")]
    CheckoutOnlyTells,
    /// Only a status below zero may fill holds or not: an Item with one above fills none,
    /// and one without a status fills them.
    #[error("only a status below zero may be left out of the holds")]
    NotBeforeTheShelf,
    /// An Item without a status is lent, and one on order is not at the library: neither is
    /// kept to be read there.
    #[error("only an item kept from loans at the library is read there")]
    NothingToReadHere,
}

impl DeskStatusRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadNumber => "desk-status-error-number",
            Self::SameStatus => "desk-status-error-same",
            Self::CheckoutOnlyTells => "desk-status-error-checkout",
            Self::NotBeforeTheShelf => "desk-status-error-fills",
            Self::NothingToReadHere => "desk-status-error-read-here",
        }
    }
}

/// Checks a rule before it is written.
///
/// # Errors
///
/// [`DeskStatusRefusal`] when a number is out of range, the rule changes nothing, or a rule
/// for checkout gives no status.
pub fn checked(rule: &DeskStatusRule) -> Result<(), DeskStatusRefusal> {
    let range = -MAX_STATUS_NUMBER..=MAX_STATUS_NUMBER;
    if !range.contains(&rule.from) || rule.to.is_some_and(|to| !range.contains(&to)) {
        return Err(DeskStatusRefusal::BadNumber);
    }
    if rule.to == Some(rule.from) {
        return Err(DeskStatusRefusal::SameStatus);
    }
    if rule.moment == DeskMoment::CheckOut && rule.to.is_none() {
        return Err(DeskStatusRefusal::CheckoutOnlyTells);
    }
    Ok(())
}

/// Checks a status before the library says whether it fills holds.
///
/// # Errors
///
/// [`DeskStatusRefusal::NotBeforeTheShelf`] for a status that is not below zero, or
/// [`DeskStatusRefusal::BadNumber`] for one out of range.
pub fn checked_fills(status: i64) -> Result<(), DeskStatusRefusal> {
    match status {
        0.. => Err(DeskStatusRefusal::NotBeforeTheShelf),
        _ if status < -MAX_STATUS_NUMBER => Err(DeskStatusRefusal::BadNumber),
        _ => Ok(()),
    }
}

/// Checks a status before the library says whether its Items are read there.
///
/// # Errors
///
/// [`DeskStatusRefusal::NothingToReadHere`] for no status or for on order, or
/// [`DeskStatusRefusal::BadNumber`] for one out of range.
pub fn checked_read_here(status: i64) -> Result<(), DeskStatusRefusal> {
    match status {
        0 | ON_ORDER => Err(DeskStatusRefusal::NothingToReadHere),
        _ if (-MAX_STATUS_NUMBER..=MAX_STATUS_NUMBER).contains(&status) => Ok(()),
        _ => Err(DeskStatusRefusal::BadNumber),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_gives_another_status_within_the_range() {
        let rule = |moment, from, to| DeskStatusRule {
            moment,
            policy: None,
            from,
            to,
        };
        let (check_in, check_out) = (DeskMoment::CheckIn, DeskMoment::CheckOut);
        assert_eq!(checked(&rule(check_in, -1, Some(0))), Ok(()));
        assert_eq!(checked(&rule(check_in, 1, None)), Ok(()));
        for (rule, refusal) in [
            (rule(check_in, 100, Some(0)), DeskStatusRefusal::BadNumber),
            (rule(check_in, 0, Some(-100)), DeskStatusRefusal::BadNumber),
            (rule(check_in, 1, Some(1)), DeskStatusRefusal::SameStatus),
            (
                rule(check_out, 1, None),
                DeskStatusRefusal::CheckoutOnlyTells,
            ),
        ] {
            assert_eq!(checked(&rule), Err(refusal));
        }
    }

    #[test]
    fn only_a_status_below_zero_may_be_left_out_of_the_holds() {
        assert_eq!(checked_fills(-1), Ok(()));
        assert_eq!(checked_fills(-99), Ok(()));
        assert_eq!(checked_fills(-100), Err(DeskStatusRefusal::BadNumber));
        for status in [0, 1] {
            assert_eq!(
                checked_fills(status),
                Err(DeskStatusRefusal::NotBeforeTheShelf)
            );
        }
    }

    #[test]
    fn what_is_lent_or_still_to_come_is_not_read_here() {
        for status in [1, 99, -2, -99] {
            assert_eq!(checked_read_here(status), Ok(()));
        }
        for status in [0, ON_ORDER] {
            let refusal = DeskStatusRefusal::NothingToReadHere;
            assert_eq!(checked_read_here(status), Err(refusal));
        }
        for status in [100, -100, i64::MIN] {
            assert_eq!(checked_read_here(status), Err(DeskStatusRefusal::BadNumber));
        }
    }
}
