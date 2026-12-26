// SPDX-License-Identifier: GPL-3.0-or-later
//! Small groups of circulation choices, each resolved whole: a value the library saved, else
//! Koha's.

use super::{
    ChoiceKey, CirculationRow, ClaimCharge, HighHoldsControl, IgnoredStatuses, PullLoss, Resolved,
    koha_boolean, koha_high_holds_control, koha_ignored_statuses, koha_whole_number, saved_or_koha,
};

/// The group "Holds and loan period", resolved: the institution row's values, else Koha's
/// (`elzevir.toml` has no key for them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct HighHoldsChoices {
    pub(super) enabled: Resolved<bool>,
    pub(super) control: Resolved<HighHoldsControl>,
    pub(super) threshold: Resolved<u32>,
    pub(super) duration: Resolved<u32>,
    pub(super) ignored: Resolved<IgnoredStatuses>,
}

impl HighHoldsChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            enabled: saved_or_koha(
                row.saved(row.decrease_loan_high_holds),
                koha_boolean(ChoiceKey::DecreaseLoanHighHolds),
            ),
            control: saved_or_koha(
                row.saved(row.decrease_loan_high_holds_control),
                koha_high_holds_control(),
            ),
            threshold: saved_or_koha(
                row.saved(row.decrease_loan_high_holds_value),
                koha_whole_number(ChoiceKey::DecreaseLoanHighHoldsValue),
            ),
            duration: saved_or_koha(
                row.saved(row.decrease_loan_high_holds_duration),
                koha_whole_number(ChoiceKey::DecreaseLoanHighHoldsDuration),
            ),
            ignored: saved_or_koha(
                row.saved(row.decrease_loan_high_holds_ignore_statuses),
                koha_ignored_statuses(),
            ),
        }
    }
}

/// What a claim that an Item was returned does, by the library's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ReturnClaimChoices {
    pub(super) charge: Resolved<ClaimCharge>,
    pub(super) lost_value: Resolved<u32>,
    pub(super) term_days: Resolved<u32>,
    pub(super) warning_threshold: Resolved<u32>,
    pub(super) clean_up_days: Resolved<u32>,
}

impl ReturnClaimChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            charge: saved_or_koha(row.saved(row.claim_returned_charge_fee), ClaimCharge::Ask),
            lost_value: saved_or_koha(
                row.saved(row.claim_returned_lost_value),
                koha_whole_number(ChoiceKey::ClaimReturnedLostValue),
            ),
            term_days: saved_or_koha(
                row.saved(row.claim_returned_term_days),
                koha_whole_number(ChoiceKey::ClaimReturnedTermDays),
            ),
            warning_threshold: saved_or_koha(
                row.saved(row.claim_returned_warning_threshold),
                koha_whole_number(ChoiceKey::ClaimReturnedWarningThreshold),
            ),
            clean_up_days: saved_or_koha(
                row.saved(row.clean_up_return_claims_days),
                koha_whole_number(ChoiceKey::CleanUpReturnClaimsDays),
            ),
        }
    }
}

/// The lost status an Item gets once its loss is settled, by the library's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SettledLossChoices {
    pub(super) paid: Resolved<u32>,
    pub(super) written_off: Resolved<u32>,
}

impl SettledLossChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            paid: saved_or_koha(
                row.saved(row.update_item_lost_status_when_paid),
                koha_whole_number(ChoiceKey::UpdateItemLostStatusWhenPaid),
            ),
            written_off: saved_or_koha(
                row.saved(row.update_item_lost_status_when_writeoff),
                koha_whole_number(ChoiceKey::UpdateItemLostStatusWhenWriteoff),
            ),
        }
    }
}

/// What the staff may say of an Item not found on the shelf, by the library's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PullLossChoices {
    pub(super) allowed: Resolved<PullLoss>,
    pub(super) status: Resolved<u32>,
}

impl PullLossChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            allowed: saved_or_koha(
                row.saved(row.can_mark_holds_to_pull_as_lost),
                PullLoss::DoNotAllow,
            ),
            status: saved_or_koha(
                row.saved(row.update_item_when_lost_from_hold_list),
                koha_whole_number(ChoiceKey::UpdateItemWhenLostFromHoldList),
            ),
        }
    }
}

/// The choices about the money of a lost Item, resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct LostItemChoices {
    pub(super) charge_lost_items: Resolved<bool>,
    pub(super) forgive_lost_item_fine: Resolved<bool>,
    pub(super) lost_refund_days: Resolved<u32>,
    pub(super) paid_lost_refund_days: Resolved<u32>,
}

impl LostItemChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            charge_lost_items: saved_or_koha(
                row.saved(row.charge_lost_items),
                koha_boolean(ChoiceKey::ChargeLostItems),
            ),
            forgive_lost_item_fine: saved_or_koha(
                row.saved(row.forgive_lost_item_fine),
                koha_boolean(ChoiceKey::ForgiveLostItemFine),
            ),
            lost_refund_days: saved_or_koha(
                row.saved(row.lost_refund_days),
                koha_whole_number(ChoiceKey::LostRefundDays),
            ),
            paid_lost_refund_days: saved_or_koha(
                row.saved(row.paid_lost_refund_days),
                koha_whole_number(ChoiceKey::PaidLostRefundDays),
            ),
        }
    }
}

/// The group "Messages about the account", resolved: the institution row's values, else
/// Koha's (docs/specs/circulation/account-messages.md, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct AccountMessageChoices {
    pub(super) welcome: Resolved<bool>,
    pub(super) password_change: Resolved<bool>,
    pub(super) payment_receipt: Resolved<bool>,
}

impl AccountMessageChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            welcome: saved_or_koha(
                row.saved(row.welcome_email),
                koha_boolean(ChoiceKey::WelcomeEmail),
            ),
            password_change: saved_or_koha(
                row.saved(row.password_change_email),
                koha_boolean(ChoiceKey::PasswordChangeEmail),
            ),
            payment_receipt: saved_or_koha(
                row.saved(row.payment_receipt_email),
                koha_boolean(ChoiceKey::PaymentReceiptEmail),
            ),
        }
    }
}

/// The notices of a renewal and of a hold placed, resolved: the institution row's values,
/// else Koha's (docs/specs/circulation/renewal-and-hold-placed-notices.md, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct EventNoticeChoices {
    pub(super) renewal: Resolved<bool>,
    pub(super) hold_placed_patron: Resolved<bool>,
    pub(super) hold_placed_library: Resolved<bool>,
}

impl EventNoticeChoices {
    pub(super) const fn resolve(row: &CirculationRow) -> Self {
        Self {
            renewal: saved_or_koha(
                row.saved(row.renewal_notice),
                koha_boolean(ChoiceKey::RenewalNotice),
            ),
            hold_placed_patron: saved_or_koha(
                row.saved(row.hold_placed_patron_email),
                koha_boolean(ChoiceKey::HoldPlacedPatronEmail),
            ),
            hold_placed_library: saved_or_koha(
                row.saved(row.hold_placed_library_email),
                koha_boolean(ChoiceKey::HoldPlacedLibraryEmail),
            ),
        }
    }
}
