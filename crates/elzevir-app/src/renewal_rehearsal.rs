// SPDX-License-Identifier: GPL-3.0-or-later
//! Saying what the renewal of several loans of a patron would give, before anyone confirms
//! it (docs/specs/circulation/renewal.md, items 22 to 26).

use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::patron::PatronId;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::loans::{RenewRefusal, RenewRequest};

/// Most loans one rehearsal takes.
pub const MAX_LOANS: usize = 50;

/// Which loans to rehearse. The command writes nothing to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewalRehearsal {
    /// The patron.
    pub patron: PatronId,
    /// Only the loans due up to this day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_until: Option<Date>,
    /// The branch of the desk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub desk: Option<BranchId>,
    /// When, in the library's time zone.
    pub at: Zoned,
}

/// A renewal as it was shown to whoever confirms it: the command gives exactly this or
/// refuses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownRenewal {
    /// The loan, since the Item may have been lent again.
    pub loan: i64,
    /// When it was due.
    pub before: Zoned,
    /// The new due day. The time of day is left out: a loan by the hour counts from the
    /// moment of the renewal.
    pub after: Date,
    /// The fine of the period that ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fine: Option<Money>,
}

/// What a rehearsal found for one loan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RehearsedRenewal {
    /// The loan.
    pub loan: i64,
    /// The Item's barcode; empty when it has none.
    pub barcode: String,
    /// The title of the Item's Instance.
    pub title: String,
    /// When it is due.
    pub before: Zoned,
    /// The new due day and the fine, or why it would not be renewed.
    pub outcome: Result<ShownRenewal, RenewRefusal>,
}

impl RehearsedRenewal {
    /// The command that renews this loan as it was shown, for one that would be renewed.
    #[must_use]
    pub fn renewal(&self, desk: Option<BranchId>, at: &Zoned) -> Option<RenewRequest> {
        let shown = self.outcome.as_ref().ok()?;
        Some(RenewRequest {
            barcode: self.barcode.clone(),
            override_limit: false,
            exception: None,
            desk,
            at: at.clone(),
            by_patron: None,
            as_shown: Some(shown.clone()),
            self_check: false,
            at_desk: false,
            through_api: false,
            chosen_due: None,
        })
    }
}

/// Why a rehearsal was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RehearsalRefusal {
    /// More loans than one rehearsal takes.
    #[error("{loans} loans, and at most {MAX_LOANS} are rehearsed at once")]
    TooMany {
        /// How many loans entered.
        loans: usize,
    },
}

impl RehearsalRefusal {
    /// Fluent key of the message.
    #[must_use]
    pub const fn message_key(&self) -> &'static str {
        match self {
            Self::TooMany { .. } => "renewal-rehearsal-too-many",
        }
    }
}
