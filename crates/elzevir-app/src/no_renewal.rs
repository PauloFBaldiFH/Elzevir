// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of what an Item has when its loan is not renewed
//! (docs/specs/circulation/renewal.md, item 9b).

use elzevir_domain::catalog::PolicyId;
pub use elzevir_domain::no_renewal::NoRenewal;
use serde::{Deserialize, Serialize};

use crate::item_status::MAX_STATUS_NUMBER;

/// Puts one condition on the list or takes it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoRenewalChange {
    /// What the Items have.
    pub items: NoRenewal,
    /// Whether their loans are renewed.
    pub renews: bool,
}

impl NoRenewalChange {
    /// The policy it is about, when it is about one.
    #[must_use]
    pub const fn policy(&self) -> Option<PolicyId> {
        match self.items {
            NoRenewal::Policy(policy) => Some(policy),
            _ => None,
        }
    }
}

/// Why a condition was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum NoRenewalRefusal {
    /// The status is not a number an Item may be marked with.
    #[error("the status number is out of range")]
    BadNumber,
    /// The location, the collection or the policy does not exist.
    #[error("the library has no such place, collection or policy")]
    Unknown,
}

impl NoRenewalRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::BadNumber => "no-renewal-error-number",
            Self::Unknown => "no-renewal-error-unknown",
        }
    }
}

/// Checks a condition before it goes on the list. Status 0 is an Item with nothing the
/// matter, so it would stop almost every renewal.
///
/// # Errors
///
/// [`NoRenewalRefusal::BadNumber`] for a status no Item is marked with.
pub fn checked(items: NoRenewal) -> Result<(), NoRenewalRefusal> {
    let fits = match items {
        NoRenewal::Location(_) | NoRenewal::Collection(_) | NoRenewal::Policy(_) => true,
        NoRenewal::Lost(status) | NoRenewal::Damaged(status) | NoRenewal::Withdrawn(status) => {
            (1..=MAX_STATUS_NUMBER).contains(&status)
        }
        NoRenewal::NotForLoan(status) => {
            status != 0 && (-MAX_STATUS_NUMBER..=MAX_STATUS_NUMBER).contains(&status)
        }
    };
    if fits {
        Ok(())
    } else {
        Err(NoRenewalRefusal::BadNumber)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_is_one_an_item_is_marked_with() {
        for items in [
            NoRenewal::Location(None),
            NoRenewal::Damaged(1),
            NoRenewal::NotForLoan(-1),
        ] {
            assert_eq!(checked(items), Ok(()));
        }
        for items in [
            NoRenewal::Lost(0),
            NoRenewal::Withdrawn(-1),
            NoRenewal::Damaged(MAX_STATUS_NUMBER + 1),
            NoRenewal::NotForLoan(0),
        ] {
            assert_eq!(checked(items), Err(NoRenewalRefusal::BadNumber));
        }
    }
}
