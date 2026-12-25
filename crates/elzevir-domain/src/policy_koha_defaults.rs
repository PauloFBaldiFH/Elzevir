// SPDX-License-Identifier: GPL-3.0-or-later
//! What a new Koha installation has for some of the choices kept as one name or as a set of
//! names, read from the registry of choices as the types of the domain
//! (docs/specs/operations/policy-choices.md).

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};

use crate::barcode_filter::BarcodeFilter;
use crate::expired_patron::ExpiredPatronBlocks;
use crate::high_holds::IgnoredStatuses;
use crate::hold::HoldPickup;
use crate::hold_days::RequiredHoldDays;
use crate::hold_end::HoldEndUnit;
use crate::hold_pickup::MovableStatuses;
use crate::loan_counts::LoanCountFields;
use crate::withdrawal::WithdrawalBlocks;

/// The value a new Koha installation has for `DefaultHoldPickupLocation`, from the registry.
pub(super) const fn koha_default_pickup() -> HoldPickup {
    match ChoiceKey::DefaultPickup.info().value {
        ChoiceType::Options { koha_default, .. } => match HoldPickup::from_koha(koha_default) {
            Some(value) => value,
            None => HoldPickup::Desk,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => HoldPickup::Desk,
    }
}

/// The value a new Koha installation has for `DefaultHoldExpirationdateUnitOfTime`, from the
/// registry.
pub(super) const fn koha_hold_end_unit() -> HoldEndUnit {
    match ChoiceKey::DefaultEndUnit.info().value {
        ChoiceType::Options { koha_default, .. } => match HoldEndUnit::from_koha(koha_default) {
            Some(value) => value,
            None => HoldEndUnit::Days,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => HoldEndUnit::Days,
    }
}

/// The value a new Koha installation has for `OPACMandatoryHoldDates`, from the registry.
pub(super) const fn koha_required_hold_days() -> RequiredHoldDays {
    match ChoiceKey::RequiredDays.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match RequiredHoldDays::from_name(koha_default) {
                Some(value) => value,
                None => RequiredHoldDays::None,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => RequiredHoldDays::None,
    }
}

/// The value a new Koha installation has for `itemBarcodeInputFilter`, from the registry.
pub(super) const fn koha_barcode_filter() -> BarcodeFilter {
    match ChoiceKey::BarcodeFilter.info().value {
        ChoiceType::Options { koha_default, .. } => match BarcodeFilter::from_koha(koha_default) {
            Some(value) => value,
            None => BarcodeFilter::Off,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => BarcodeFilter::Off,
    }
}

/// The value a new Koha installation has for `PreventWithdrawingItemsStatus`, from the
/// registry.
pub(super) const fn koha_withdrawal_blocks() -> WithdrawalBlocks {
    match ChoiceKey::BlockWithdrawingWhen.info().value {
        ChoiceType::OptionSet { koha_default, .. } => WithdrawalBlocks::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => WithdrawalBlocks::NONE,
    }
}

/// The value a new Koha installation has for `BlockExpiredPatronOpacActions`, from the
/// registry.
pub(super) const fn koha_expired_patron_blocks() -> ExpiredPatronBlocks {
    match ChoiceKey::ExpiredPatronMayNot.info().value {
        ChoiceType::OptionSet { koha_default, .. } => ExpiredPatronBlocks::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => ExpiredPatronBlocks::NONE,
    }
}

/// The value a new Koha installation has for `decreaseLoanHighHoldsIgnoreStatuses`, from
/// the registry.
pub(super) const fn koha_ignored_statuses() -> IgnoredStatuses {
    match ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses.info().value {
        ChoiceType::OptionSet { koha_default, .. } => IgnoredStatuses::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => IgnoredStatuses::NONE,
    }
}

/// The value a new Koha installation has for `OPACAllowUserToChangeBranch`, from the
/// registry.
pub(super) const fn koha_movable_statuses() -> MovableStatuses {
    match ChoiceKey::PatronChangesPickup.info().value {
        ChoiceType::OptionSet { koha_default, .. } => MovableStatuses::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => MovableStatuses::NONE,
    }
}

/// The value a new Koha installation has for `StatisticsFields`, from the registry.
pub(super) const fn koha_loan_count_fields() -> LoanCountFields {
    match ChoiceKey::LoanCountFields.info().value {
        ChoiceType::OptionSet { koha_default, .. } => LoanCountFields::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => LoanCountFields::NONE,
    }
}
