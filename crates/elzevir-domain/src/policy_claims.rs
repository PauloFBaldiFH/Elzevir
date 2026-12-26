// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about claims that an Item was returned and about the status of a lost Item.

use super::{CirculationPolicy, Resolved};
use crate::holds_to_pull::PullLoss;
use crate::return_claim::ClaimCharge;

impl CirculationPolicy {
    /// Whether a claim that an Item was returned charges the patron for its loss (Koha:
    /// `ClaimReturnedChargeFee`, `ask`).
    #[must_use]
    pub const fn return_claim_charge(&self) -> Resolved<ClaimCharge> {
        self.return_claims.charge
    }

    /// The number chosen for the lost status of a claimed Item, 0 for none chosen (Koha:
    /// `ClaimReturnedLostValue`, empty).
    #[must_use]
    pub const fn claim_returned_lost_value(&self) -> Resolved<u32> {
        self.return_claims.lost_value
    }

    /// How many days an open claim waits before the Item is given up as lost, 0 for as long
    /// as it takes. Koha has no such term.
    #[must_use]
    pub const fn claim_returned_term_days(&self) -> Resolved<u32> {
        self.return_claims.term_days
    }

    /// The number of claims above which the patron record warns (Koha:
    /// `ClaimReturnedWarningThreshold`, empty, which warns at the first).
    #[must_use]
    pub const fn claim_returned_warning_threshold(&self) -> Resolved<u32> {
        self.return_claims.warning_threshold
    }

    /// How many days a settled claim is kept, 0 for always (Koha:
    /// `CleanUpDatabaseReturnClaims`, empty).
    #[must_use]
    pub const fn clean_up_return_claims_days(&self) -> Resolved<u32> {
        self.return_claims.clean_up_days
    }

    /// Whether the hourly run has claims to settle or erase by itself: the library chose a
    /// term or a number of days to keep them.
    #[must_use]
    pub const fn settles_claims_by_itself(&self) -> bool {
        self.return_claims.term_days.value > 0 || self.return_claims.clean_up_days.value > 0
    }

    /// The lost status a claimed Item gets: the number chosen, else 1. Koha offers no claims
    /// until a number is chosen.
    #[must_use]
    pub fn return_claim_status(&self) -> i64 {
        i64::from(self.return_claims.lost_value.value).max(1)
    }

    /// The lost status of an Item whose loss was paid, 0 to leave the one it has (Koha:
    /// `UpdateItemLostStatusWhenPaid`, `0`).
    #[must_use]
    pub const fn update_item_lost_status_when_paid(&self) -> Resolved<u32> {
        self.settled_loss.paid
    }

    /// The lost status of an Item whose loss was written off, 0 to leave the one it has
    /// (Koha: `UpdateItemLostStatusWhenWriteoff`, `0`).
    #[must_use]
    pub const fn update_item_lost_status_when_writeoff(&self) -> Resolved<u32> {
        self.settled_loss.written_off
    }

    /// Whether the list of holds to pull marks an Item as lost (Koha:
    /// `CanMarkHoldsToPullAsLost`, `do_not_allow`).
    #[must_use]
    pub const fn can_mark_holds_to_pull_as_lost(&self) -> Resolved<PullLoss> {
        self.pull_loss.allowed
    }

    /// The lost status that list gives, 0 for the first one (Koha:
    /// `UpdateItemWhenLostFromHoldList`, empty).
    #[must_use]
    pub const fn update_item_when_lost_from_hold_list(&self) -> Resolved<u32> {
        self.pull_loss.status
    }
}
