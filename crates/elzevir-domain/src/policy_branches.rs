// SPDX-License-Identifier: GPL-3.0-or-later
//! What the group "Rules between branches" decides (docs/specs/circulation/branch-rules.md).

use super::{CirculationPolicy, Resolved};
use crate::catalog::BranchId;
use crate::rule_branch::{HoldRules, LoanRules, Places, RenewalCounted, ReturnAt, ReturnRules};

impl CirculationPolicy {
    /// Whether a returned Item that would stay at the desk goes to the branch with the fewest for
    /// its limit (Koha: `UseLibraryFloatLimits`, off; docs/specs/circulation/rotation.md, item 19).
    #[must_use]
    pub const fn item_limits(&self) -> Resolved<bool> {
        self.item_limits
    }

    /// Whose rules decide a loan (Koha: `CircControl`, the Item's branch).
    #[must_use]
    pub const fn loan_rules_of(&self) -> Resolved<LoanRules> {
        self.loan_rules_of
    }

    /// Whose rules decide a hold (Koha: `ReservesControlBranch`, the patron's branch).
    #[must_use]
    pub const fn hold_rules_of(&self) -> Resolved<HoldRules> {
        self.hold_rules_of
    }

    /// Whose rules say where a returned Item goes (Koha: `CircControlReturnsBranch`, the
    /// branch the Item belongs to).
    #[must_use]
    pub const fn return_rules_of(&self) -> Resolved<ReturnRules> {
        self.return_rules_of
    }

    /// At which branches a loan may be returned (Koha: `AllowReturnToBranch`, any).
    #[must_use]
    pub const fn return_at(&self) -> Resolved<ReturnAt> {
        self.return_at
    }

    /// Whether a return sends the Item to its branch at once (Koha: `AutomaticItemReturn`,
    /// yes), or the desk says when.
    #[must_use]
    pub const fn send_back_at_once(&self) -> Resolved<bool> {
        self.send_back_at_once
    }

    /// Whose rules charge a lost Item (Koha: `LostChargesControl`, the Item's branch).
    #[must_use]
    pub const fn loss_rules_of(&self) -> Resolved<LoanRules> {
        self.loss_rules_of
    }

    /// Whose rules say what a found Item gives back (Koha: `RefundLostOnReturnControl`, the
    /// branch of the desk).
    #[must_use]
    pub const fn refund_rules_of(&self) -> Resolved<ReturnRules> {
        self.refund_rules_of
    }

    /// The branch whose rules charge an Item lost at `at`, and the one of the charge
    /// ([`LoanRules::of_loss`]).
    #[must_use]
    pub const fn loss_branch(&self, at: &Places) -> Option<BranchId> {
        self.loss_rules_of.value.of_loss(self.item_branch.value, at)
    }

    /// The branch a renewal in the OPAC is counted for (Koha: `OpacRenewalBranch`, the one
    /// that lent the Item).
    #[must_use]
    pub const fn opac_renewals_for(&self) -> Resolved<RenewalCounted> {
        self.opac_renewals_for
    }

    /// The branch a renewal through the API is counted for (Koha: `RESTAPIRenewalBranch`, the
    /// one of the account that asks).
    #[must_use]
    pub const fn api_renewals_for(&self) -> Resolved<RenewalCounted> {
        self.api_renewals_for
    }

    /// Whether holds go between branches that are kept apart (Koha:
    /// `canreservefromotherbranches`, yes); it decides nothing when they are not.
    #[must_use]
    pub const fn hold_other_branches(&self) -> Resolved<bool> {
        self.hold_other_branches
    }
}
