// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices about what stops a loan, a renewal or a return at the desk, and about what a
//! desk exception goes past.

use super::{CirculationPolicy, MoneyLimit, Resolved};
use crate::audience::YoungerThanAudience;
use crate::checkout::{LostItemCheckout, OverduesBlockCheckout};
use crate::previous_loan::AskPreviousLoan;
use crate::renewal::OverduesBlockRenewing;

impl CirculationPolicy {
    /// Above what debt a patron may not borrow (Koha: `noissuescharge`, 5.00).
    #[must_use]
    pub const fn checkout_debt_limit(&self) -> Resolved<MoneyLimit> {
        self.checkout_debt_limit
    }

    /// Above what balance a patron may not renew (Koha: `FineNoRenewals`, 100.00).
    #[must_use]
    pub const fn renewal_debt_limit(&self) -> Resolved<MoneyLimit> {
        self.renewal_debt_limit
    }

    /// Above what the debt of a patron who places a hold in the OPAC or the API refuses it
    /// (Koha: `maxoutstanding`, 5.00).
    #[must_use]
    pub const fn hold_debt_limit(&self) -> Resolved<MoneyLimit> {
        self.hold_debt_limit
    }

    /// The most a patron owes in overdue fines at one time (Koha: `MaxFine`, no limit).
    #[must_use]
    pub const fn overdue_fine_cap(&self) -> Resolved<MoneyLimit> {
        self.overdue_fine_cap
    }

    /// Whether a debt above the checkout limit needs a desk exception instead of blocking
    /// (Koha: `AllowFineOverride`, off: it blocks).
    #[must_use]
    pub const fn allow_fine_override(&self) -> Resolved<bool> {
        self.allow_fine_override
    }

    /// Whether any debt below the checkout limit asks the desk to confirm instead of only
    /// warning (Koha: `AllFinesNeedOverride`, on).
    #[must_use]
    pub const fn all_fines_need_override(&self) -> Resolved<bool> {
        self.all_fines_need_override
    }

    /// Whether the desk may lend past the loan limit through an exception (Koha:
    /// `AllowTooManyOverride`, on).
    #[must_use]
    pub const fn allow_too_many_override(&self) -> Resolved<bool> {
        self.allow_too_many_override
    }

    /// Whether the staff may place, through an exception, a hold the rules refuse (Koha:
    /// `AllowHoldPolicyOverride`, off).
    #[must_use]
    pub const fn allow_hold_policy_override(&self) -> Resolved<bool> {
        self.allow_hold_policy_override
    }

    /// Whether a desk exception renews past the count, the earliest date and a restriction
    /// (Koha: `AllowRenewalLimitOverride`, off).
    #[must_use]
    pub const fn allow_renewal_limit_override(&self) -> Resolved<bool> {
        self.allow_renewal_limit_override
    }

    /// Whether a desk exception renews for a patron who owes more than the renewal limit
    /// (Koha: `AllowFineOverrideRenewing`, off).
    #[must_use]
    pub const fn allow_renewal_debt_override(&self) -> Resolved<bool> {
        self.allow_renewal_debt_override
    }

    /// Whether a desk exception renews an Item a hold waits for (Koha:
    /// `AllowRenewalOnHoldOverride`, off).
    #[must_use]
    pub const fn allow_renewal_on_hold_override(&self) -> Resolved<bool> {
        self.allow_renewal_on_hold_override
    }

    /// Whether a desk exception that passes one reason against a renewal passes the others
    /// behind it in silence, as Koha always does (off here; DEV-0051).
    #[must_use]
    pub const fn renewal_exception_passes_rest(&self) -> Resolved<bool> {
        self.renewal_exception_passes_rest
    }

    /// Whether the desk may lend an Item not for loan through an exception (Koha:
    /// `AllowNotForLoanOverride`, off).
    #[must_use]
    pub const fn allow_not_for_loan_override(&self) -> Resolved<bool> {
        self.allow_not_for_loan_override
    }

    /// What a lost Item does to a checkout (Koha: `IssueLostItem`, `alert`).
    #[must_use]
    pub const fn lost_item_checkout(&self) -> Resolved<LostItemCheckout> {
        self.lost_item_checkout
    }

    /// Whether an Item on loan to another patron is returned and lent without asking (Koha:
    /// `AutoReturnCheckedOutItems`, off).
    #[must_use]
    pub const fn auto_return_checked_out(&self) -> Resolved<bool> {
        self.auto_return_checked_out
    }

    /// What an overdue loan does to a checkout (Koha: `OverduesBlockCirc`, `noblock`).
    #[must_use]
    pub const fn overdues_block_checkout(&self) -> Resolved<OverduesBlockCheckout> {
        self.overdues_block_checkout
    }

    /// Whether the desk is asked about a title the patron had before (Koha:
    /// `CheckPrevCheckout`, `hardno`).
    #[must_use]
    pub const fn ask_previous_loan(&self) -> Resolved<AskPreviousLoan> {
        self.ask_previous_loan
    }

    /// How many days ago a title may have come back to be asked about; 0 is any time
    /// (Koha: `CheckPrevCheckoutDelay`, 0).
    #[must_use]
    pub const fn previous_loan_days(&self) -> Resolved<u32> {
        self.previous_loan_days
    }

    /// What the desk does when the patron is younger than the Work's audience (Koha:
    /// `AgeRestrictionMarker`, empty, and `AgeRestrictionOverride`).
    #[must_use]
    pub const fn younger_than_audience(&self) -> Resolved<YoungerThanAudience> {
        self.younger_than_audience
    }

    /// Whether a suspended or restricted patron renews nothing (Koha:
    /// `RestrictionBlockRenewing`, off).
    #[must_use]
    pub const fn restriction_blocks_renewing(&self) -> Resolved<bool> {
        self.restriction_blocks_renewing
    }

    /// Whether the check-in of a withdrawn Item is refused (Koha:
    /// `BlockReturnOfWithdrawnItems`, on).
    #[must_use]
    pub const fn block_withdrawn_returns(&self) -> Resolved<bool> {
        self.block_withdrawn_returns
    }

    /// Whether the check-in of a lost Item leaves it lost and on loan (Koha:
    /// `BlockReturnOfLostItems`, off).
    #[must_use]
    pub const fn block_lost_returns(&self) -> Resolved<bool> {
        self.block_lost_returns
    }

    /// Which overdue loans refuse a renewal (Koha: `OverduesBlockRenewing`, `allow`).
    #[must_use]
    pub const fn overdues_block_renewing(&self) -> Resolved<OverduesBlockRenewing> {
        self.overdues_block_renewing
    }
}
