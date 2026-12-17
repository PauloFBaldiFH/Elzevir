// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's list of reasons for cancelling an order line
//! (docs/specs/acquisitions/orders.md, item 19; Koha's authorised values
//! `ORDER_CANCELLATION_REASON`), kept as the payment methods are: a name unique without
//! regard to case. A cancelled line keeps the name it was cancelled with, so renaming or
//! removing a reason changes no line.

use serde::{Deserialize, Serialize};

use crate::order_lines::LineChangeRefusal;

/// Most characters of a reason's name (Koha: `authorised_values.lib`, 200 bytes).
pub const MAX_CANCEL_REASON: usize = 100;

/// A reason of the library's list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CancelReasonId(pub i64);

/// A reason as the library named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelReason {
    /// Which reason.
    pub id: CancelReasonId,
    /// Its name.
    pub name: String,
}

/// A change to the list of reasons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CancelReasonChange {
    /// A new reason.
    Add {
        /// Its name.
        name: String,
    },
    /// Another name for a reason; cancelled lines keep the name they had.
    Rename {
        /// The reason.
        id: CancelReasonId,
        /// Its new name.
        name: String,
    },
    /// The reason is no longer offered; cancelled lines keep its name.
    Remove {
        /// The reason.
        id: CancelReasonId,
    },
}

impl CancelReasonChange {
    /// The change with its name trimmed.
    ///
    /// # Errors
    /// [`LineChangeRefusal::BadCancelReasonName`] for an empty or too long name, or one
    /// with a control character.
    pub fn checked(self) -> Result<Self, LineChangeRefusal> {
        let name_of = |name: &str| {
            let name = name.trim();
            if name.is_empty()
                || name.chars().count() > MAX_CANCEL_REASON
                || name.chars().any(char::is_control)
            {
                Err(LineChangeRefusal::BadCancelReasonName)
            } else {
                Ok(name.to_owned())
            }
        };
        Ok(match self {
            Self::Add { name } => Self::Add {
                name: name_of(&name)?,
            },
            Self::Rename { id, name } => Self::Rename {
                id,
                name: name_of(&name)?,
            },
            Self::Remove { id } => Self::Remove { id },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_s_name_is_trimmed_and_checked() {
        let add = |name: &str| CancelReasonChange::Add {
            name: name.to_owned(),
        };
        assert_eq!(add("  Esgotado ").checked(), Ok(add("Esgotado")), "trimmed");
        for bad in ["", "   ", "Fora\nde linha"] {
            assert_eq!(
                add(bad).checked(),
                Err(LineChangeRefusal::BadCancelReasonName),
                "{bad:?}"
            );
        }
        assert!(add(&"x".repeat(MAX_CANCEL_REASON)).checked().is_ok());
        assert_eq!(
            add(&"x".repeat(MAX_CANCEL_REASON + 1)).checked(),
            Err(LineChangeRefusal::BadCancelReasonName)
        );
        let remove = CancelReasonChange::Remove {
            id: CancelReasonId(3),
        };
        assert_eq!(remove.clone().checked(), Ok(remove));
    }
}
