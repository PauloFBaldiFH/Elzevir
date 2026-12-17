// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's list of reasons for cancelling an order line
//! (docs/specs/acquisitions/orders.md, item 19; Koha's authorised values
//! `ORDER_CANCELLATION_REASON`), kept as the payment methods are: a name unique without
//! regard to case. A cancelled line keeps the name it was cancelled with, so renaming or
//! removing a reason changes no line.

use elzevir_domain::catalog::{InstanceId, WorkId};
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::item_deletion::{DeletedOutcome, KeepRecord};
use crate::order_lines::{LineChangeRefusal, LineId};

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

/// When and why a line was cancelled (item 19). Koha: `datecancellationprinted`,
/// `cancellationreason`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineCancelled {
    /// The day it was cancelled on.
    pub on: Date,
    /// The reason's name when it was cancelled, if one was given.
    pub reason: Option<String>,
}

/// A line to cancel (item 19).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineCancel {
    /// The line.
    pub id: LineId,
    /// The version the person read.
    pub row_version: i64,
    /// The reason of the library's list, or none given.
    pub reason: Option<CancelReasonId>,
    /// Whether the record goes too when nothing else uses it.
    pub delete_record: bool,
    /// Now in the library time zone: the day it is cancelled on, and the suggestion's
    /// status change.
    pub at: Zoned,
}

/// Why a cancelled line's record was kept, in Koha's order, then Elzevir's own reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kept", content = "reason")]
pub enum RecordKept {
    /// Another line that is not cancelled buys it. Koha:
    /// `error_delbiblio_uncancelled_orders`.
    OtherLines,
    /// It has a subscription. Koha: `error_delbiblio_subscriptions`.
    Subscription,
    /// It still has Items, such as those the cancelling kept. Koha:
    /// `error_delbiblio_items`.
    Items,
    /// A reason of the catalog's own deletion keeps it (item-batches.md, item 31).
    Catalog(KeepRecord),
}

impl RecordKept {
    /// The reason's name, as Fluent keys use it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::OtherLines => "other-lines",
            Self::Subscription => "subscription",
            Self::Items => "items",
            Self::Catalog(reason) => reason.name(),
        }
    }
}

/// What became of a cancelled line's record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "record")]
pub enum CancelledRecord {
    /// It stays: deleting it was not asked, or the line had no record left.
    Untouched,
    /// It was deleted, and kept in `deleted_instances`.
    Deleted {
        /// The record.
        instance: InstanceId,
        /// Its Work, when no other Instance was left and it went too.
        work: Option<WorkId>,
    },
    /// Deleting it was asked, and this kept it.
    Kept {
        /// The record.
        instance: InstanceId,
        /// The first reason that applied.
        reason: RecordKept,
    },
}

/// What cancelling a line did (item 19). Koha: the messages of
/// `Koha::Acquisition::Order::cancel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cancellation {
    /// The line.
    pub id: LineId,
    /// Its version now.
    pub row_version: i64,
    /// Each Item the line had, deleted or kept with its reason. Koha: `error_delitem`.
    pub items: Vec<DeletedOutcome>,
    /// What became of its record.
    pub record: CancelledRecord,
}

impl Cancellation {
    /// The Items that the cancelling could not delete.
    #[must_use]
    pub fn items_kept(&self) -> usize {
        self.items
            .iter()
            .filter(|outcome| {
                matches!(
                    outcome.result,
                    crate::item_deletion::DeletedResult::Refused(_)
                )
            })
            .count()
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
