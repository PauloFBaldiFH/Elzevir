// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's defaults as the policy resolution reads them from the registry of choices
//! ([`super`]; ADR 0021, item 5). Each getter asks for its choice's own type, and answers
//! the safest value for another type, which a test of every choice's default rules out.

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};

use super::MoneyLimit;
use crate::barcode_filter::BarcodeFilter;
use crate::category_move::OnCategoryChange;
use crate::checkout::{LostItemCheckout, OverduesBlockCheckout};
use crate::due_date::ConsiderLibraryHours;
use crate::expired_patron::ExpiredPatronBlocks;
use crate::fine::FinesCalendar;
use crate::high_holds::{HighHoldsControl, IgnoredStatuses};
use crate::hold::HoldPickup;
use crate::hold_days::RequiredHoldDays;
use crate::hold_end::HoldEndUnit;
use crate::hold_fee::{HoldFeeMoment, TitleHoldFee};
use crate::hold_pickup::MovableStatuses;
use crate::kept_for::KeptFor;
use crate::loan_counts::LoanCountFields;
use crate::notice::OverdueRestrictionEnd;
use crate::patron_activity::Activities;
use crate::receipt_number::{NumberedCredits, ReceiptNumbering};
use crate::renewal::OverduesBlockRenewing;
use crate::service_idle::ServiceIdle;
use crate::suspension::SuspensionsCalendar;
use crate::withdrawal::WithdrawalBlocks;

/// The value a new Koha installation has for a yes-or-no choice of the registry. Each
/// getter asks for its choice's own type, which a test of every choice's default checks.
pub(crate) const fn koha_boolean(choice: ChoiceKey) -> bool {
    match choice.info().value {
        ChoiceType::Boolean { koha_default } => koha_default,
        ChoiceType::MoneyLimit { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => false,
    }
}

/// The value a new Koha installation has for `IssueLostItem`, from the registry.
pub(super) const fn koha_lost_item() -> LostItemCheckout {
    match ChoiceKey::LostItemCheckout.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match LostItemCheckout::from_koha(koha_default) {
                Some(value) => value,
                None => LostItemCheckout::Alert,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => LostItemCheckout::Alert,
    }
}

/// Koha's default for `OverduesBlockCirc`, as the registry declares it.
pub(super) const fn koha_overdues_at_checkout() -> OverduesBlockCheckout {
    match ChoiceKey::OverduesBlockCheckout.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OverduesBlockCheckout::from_koha(koha_default) {
                Some(value) => value,
                None => OverduesBlockCheckout::Allow,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OverduesBlockCheckout::Allow,
    }
}

/// The value a new Koha installation has for `OverduesBlockRenewing`, from the registry.
pub(super) const fn koha_overdues() -> OverduesBlockRenewing {
    match ChoiceKey::OverduesBlockRenewing.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OverduesBlockRenewing::from_koha(koha_default) {
                Some(value) => value,
                None => OverduesBlockRenewing::Allow,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OverduesBlockRenewing::Allow,
    }
}

/// The registry's own default for the time a service in progress lasts without activity.
pub(super) const fn default_service_idle() -> ServiceIdle {
    match ChoiceKey::ServiceIdle.info().value {
        ChoiceType::Options { koha_default, .. } => match ServiceIdle::from_name(koha_default) {
            Some(value) => value,
            None => ServiceIdle::Minutes15,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => ServiceIdle::Minutes15,
    }
}

/// The registry's own default for how long the result of a report is kept.
pub(super) const fn default_kept(choice: ChoiceKey) -> KeptFor {
    match choice.info().value {
        ChoiceType::Options { koha_default, .. } => match KeptFor::from_name(koha_default) {
            Some(value) => value,
            None => KeptFor::Days30,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => KeptFor::Days30,
    }
}

/// The value a new Koha installation has for one of the two choices of a change of
/// category, from the registry.
pub(super) const fn koha_on_category_change(choice: ChoiceKey) -> OnCategoryChange {
    match choice.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OnCategoryChange::from_koha(koha_default) {
                Some(value) => value,
                None => OnCategoryChange::AskYes,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OnCategoryChange::AskYes,
    }
}

/// The value a new Koha installation has for `AutoRemoveOverduesRestrictions`, from the
/// registry.
pub(super) const fn koha_overdue_restriction_end() -> OverdueRestrictionEnd {
    match ChoiceKey::OverdueRestrictionEnd.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OverdueRestrictionEnd::from_koha(koha_default) {
                Some(value) => value,
                None => OverdueRestrictionEnd::Staff,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OverdueRestrictionEnd::Staff,
    }
}

/// The value a new Koha installation has for `finesCalendar`, from the registry.
pub(super) const fn koha_fines_calendar() -> FinesCalendar {
    match ChoiceKey::FinesCalendar.info().value {
        ChoiceType::Options { koha_default, .. } => match FinesCalendar::from_koha(koha_default) {
            Some(value) => value,
            None => FinesCalendar::NoFinesWhenClosed,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => FinesCalendar::NoFinesWhenClosed,
    }
}

/// The value a new Koha installation has for `SuspensionsCalendar`, from the registry.
pub(super) const fn koha_suspensions_calendar() -> SuspensionsCalendar {
    match ChoiceKey::SuspensionsCalendar.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match SuspensionsCalendar::from_koha(koha_default) {
                Some(value) => value,
                None => SuspensionsCalendar::NoSuspensionsWhenClosed,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => SuspensionsCalendar::NoSuspensionsWhenClosed,
    }
}

/// The value a new Koha installation has for `HoldFeeMode`, from the registry.
pub(super) const fn koha_hold_fee_mode() -> HoldFeeMoment {
    match ChoiceKey::HoldFeeMode.info().value {
        ChoiceType::Options { koha_default, .. } => match HoldFeeMoment::from_koha(koha_default) {
            Some(value) => value,
            None => HoldFeeMoment::Queue,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => HoldFeeMoment::Queue,
    }
}

/// The value a new Koha installation has for `TitleHoldFeeStrategy`, from the registry.
pub(super) const fn koha_title_hold_fee() -> TitleHoldFee {
    match ChoiceKey::TitleHoldFee.info().value {
        ChoiceType::Options { koha_default, .. } => match TitleHoldFee::from_koha(koha_default) {
            Some(value) => value,
            None => TitleHoldFee::Highest,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => TitleHoldFee::Highest,
    }
}

/// The value a new Koha installation has for `decreaseLoanHighHoldsControl`, from the
/// registry.
pub(super) const fn koha_high_holds_control() -> HighHoldsControl {
    match ChoiceKey::DecreaseLoanHighHoldsControl.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match HighHoldsControl::from_koha(koha_default) {
                Some(value) => value,
                None => HighHoldsControl::Static,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => HighHoldsControl::Static,
    }
}

/// The value a new Koha installation has for a whole-number choice of the registry.
pub(crate) const fn koha_whole_number(choice: ChoiceKey) -> u32 {
    match choice.info().value {
        ChoiceType::WholeNumber { koha_default } => koha_default,
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::OptionSet { .. } => 0,
    }
}

/// The value a new Koha installation has for `ConsiderLibraryHoursInCirculation`, from the
/// registry.
pub(super) const fn koha_opening_hours() -> ConsiderLibraryHours {
    match ChoiceKey::OpeningHours.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match ConsiderLibraryHours::from_koha(koha_default) {
                Some(value) => value,
                None => ConsiderLibraryHours::Close,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => ConsiderLibraryHours::Close,
    }
}

/// The value a new Koha installation has for `DefaultHoldPickupLocation`, from the registry.
pub(super) const fn koha_default_pickup() -> HoldPickup {
    match ChoiceKey::DefaultPickup.info().value {
        ChoiceType::Options { koha_default, .. } => match HoldPickup::from_koha(koha_default) {
            Some(value) => value,
            None => HoldPickup::Desk,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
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
        | ChoiceType::Text { .. }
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
        | ChoiceType::Text { .. }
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
        | ChoiceType::Text { .. }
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
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => WithdrawalBlocks::NONE,
    }
}

/// The way a new Koha installation numbers credits (`AutoCreditNumber`), from the registry.
pub(super) const fn koha_receipt_numbering() -> ReceiptNumbering {
    match ChoiceKey::ReceiptNumbering.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match ReceiptNumbering::from_koha(koha_default) {
                Some(value) => value,
                None => ReceiptNumbering::Line,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => ReceiptNumbering::Line,
    }
}

/// The types of credit numbered until the library chooses, from the registry.
pub(super) const fn koha_numbered_credits() -> NumberedCredits {
    match ChoiceKey::NumberedCredits.info().value {
        ChoiceType::OptionSet { koha_default, .. } => NumberedCredits::from_codes(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => NumberedCredits::NONE,
    }
}

/// The value a new Koha installation has for `BlockExpiredPatronOpacActions`, from the
/// registry.
pub(super) const fn koha_expired_patron_blocks() -> ExpiredPatronBlocks {
    match ChoiceKey::ExpiredPatronMayNot.info().value {
        ChoiceType::OptionSet { koha_default, .. } => ExpiredPatronBlocks::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => ExpiredPatronBlocks::NONE,
    }
}

/// The value a new Koha installation has for `TrackLastPatronActivityTriggers`, from the
/// registry.
pub(super) const fn koha_patron_activity() -> Activities {
    match ChoiceKey::PatronActivity.info().value {
        ChoiceType::OptionSet { koha_default, .. } => Activities::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => Activities::NONE,
    }
}

/// The value a new Koha installation has for `decreaseLoanHighHoldsIgnoreStatuses`, from
/// the registry.
pub(super) const fn koha_ignored_statuses() -> IgnoredStatuses {
    match ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses.info().value {
        ChoiceType::OptionSet { koha_default, .. } => IgnoredStatuses::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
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
        | ChoiceType::Text { .. }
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
        | ChoiceType::Text { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => LoanCountFields::NONE,
    }
}

/// The value a new Koha installation has for a money choice of the registry.
pub(super) const fn koha_money(choice: ChoiceKey) -> MoneyLimit {
    match choice.info().value {
        ChoiceType::MoneyLimit { koha_default_cents } => MoneyLimit::from_cents(koha_default_cents),
        ChoiceType::Boolean { .. }
        | ChoiceType::Text { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => MoneyLimit::NoLimit,
    }
}
