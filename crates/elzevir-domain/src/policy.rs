// SPDX-License-Identifier: GPL-3.0-or-later
//! The single policy resolution (ADR 0021, item 1; docs/specs/operations/policy-choices.md).
//!
//! Every operation that applies circulation policy takes its option structures from one
//! [`CirculationPolicy`], and builds none of them itself: the structures cannot be built
//! outside this crate (`#[non_exhaustive]`), and outside tests they have no `Default`. So
//! the desk, the OPAC, the API, SIP2 and the periodic run cannot drift apart by building
//! their own.
//!
//! Each choice is resolved here with its source, the first that is set of: the institution
//! row (`circulation_settings`, saved on a staff screen or by the switch from Koha), the
//! `elzevir.toml` key, and Koha's default (ADR 0021, items 2 and 5). The other values are
//! Koha's defaults, which Elzevir applies today.

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use jiff::civil::Date;

use crate::account::DebtSettings;
use crate::barcode_filter::BarcodeFilter;
use crate::calendar::Calendar;
use crate::catalog::Money;
use crate::category_move::{CategoryMove, OnCategoryChange};
use crate::checkin::CheckinSettings;
use crate::checkout::{CheckoutSettings, LostItemCheckout, OverduesBlockCheckout};
use crate::circulation::RenewalBase;
use crate::due_date::{ConsiderLibraryHours, DueDateContext, LibraryHours, LoanRule};
use crate::expired_patron::{ExpiredPatronBlocks, OwnAction};
use crate::fine::{FineSettings, FinesCalendar};
use crate::guarantor::SharedFields;
use crate::high_holds::{HighHoldsControl, HighHoldsSettings, IgnoredStatuses};
use crate::hold::{HoldPickup, HoldSettings};
use crate::hold_days::{HoldDaysRules, RequiredHoldDays, counted_until};
use crate::hold_end::{DefaultHoldEnd, HoldEndUnit};
use crate::hold_fee::{HoldFeeMoment, TitleHoldFee};
use crate::hold_pickup::MovableStatuses;
use crate::loan_counts::LoanCountFields;
use crate::lost_item::LostSettings;
use crate::notice::{NoticeSettings, OverdueRestrictionEnd};
use crate::notice_email::NoticeEmail;
use crate::patron::{AgeLimit, CardLength, EnrolmentRenewalBase};
use crate::patron_form::{FormFields, PatronForm};
use crate::policy_consent::PolicyConsent;
use crate::renewal::{NoRenewalBeforePrecision, OverduesBlockRenewing, RenewalSettings};
use crate::return_claim::ClaimCharge;
use crate::service_idle::ServiceIdle;
use crate::suspension::{SuspensionSettings, SuspensionsCalendar};
use crate::withdrawal::WithdrawalBlocks;

/// Who places a hold, which decides whether the patron's debt is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldPlacer {
    /// The staff desk, for a patron.
    Staff,
    /// The patron, in the OPAC or through the API.
    Patron,
}

/// Where a value in force comes from (ADR 0021, item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The value a new Koha installation has: nothing else set it.
    KohaDefault,
    /// The `elzevir.toml` key that set it, such as `[circulation] renewal_base`.
    File(&'static str),
    /// The row of the institution, at the version that holds the value; who saved it and
    /// when are in its History.
    Institution {
        /// The version of the row.
        row_version: i64,
    },
}

/// A value in force, with where it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Resolved<T> {
    /// The value.
    pub value: T,
    /// Its source.
    pub source: Source,
}

impl<T> Resolved<T> {
    /// `value` as Koha's default, which nothing else set.
    #[must_use]
    pub const fn koha_default(value: T) -> Self {
        Self {
            value,
            source: Source::KohaDefault,
        }
    }
}

/// The first value that is set, in the order of precedence: the file, then Koha's default.
const fn resolve<T: Copy>(file: Option<T>, key: &'static str, koha_default: T) -> Resolved<T> {
    match file {
        Some(value) => Resolved {
            value,
            source: Source::File(key),
        },
        None => Resolved {
            value: koha_default,
            source: Source::KohaDefault,
        },
    }
}

/// The first value that is set of a choice that `elzevir.toml` sets too: the institution
/// row, the file, then Koha's default (ADR 0021, item 4).
pub(crate) const fn saved_or_file<T: Copy>(
    saved: Option<Resolved<T>>,
    file: Option<T>,
    key: &'static str,
    koha_default: T,
) -> Resolved<T> {
    match saved {
        Some(resolved) => resolved,
        None => resolve(file, key, koha_default),
    }
}

/// An amount above which something stops, or no limit: the value of a money choice
/// (Koha's amount preferences, where empty and zero both mean no limit).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoneyLimit {
    /// Nothing stops, whatever the amount.
    NoLimit,
    /// Above this amount, zero or more: a limit of zero stops at any debt, or charges no
    /// fine at all (Koha's `0.00`).
    Above(Money),
}

impl MoneyLimit {
    /// The limit as the operations read it: `None` when there is none.
    #[must_use]
    pub const fn amount(self) -> Option<Money> {
        match self {
            Self::NoLimit => None,
            Self::Above(amount) => Some(amount),
        }
    }

    /// The limit from an amount in cents (`None` is no limit; a negative amount, which no
    /// Koha preference holds, is read as no limit too).
    #[must_use]
    pub const fn from_cents(cents: Option<i64>) -> Self {
        match cents {
            Some(cents) if cents >= 0 => Self::Above(Money(cents)),
            _ => Self::NoLimit,
        }
    }
}

/// The circulation choices saved in the institution row, `circulation_settings`: `None`
/// where the column is empty, so the file or Koha's default applies (ADR 0021, item 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CirculationRow {
    /// `circulation.due_date.return_before_expiry` (Koha: `ReturnBeforeExpiry`).
    pub return_before_expiry: Option<bool>,
    /// `circulation.debt.checkout_debt_limit` (Koha: `noissuescharge`).
    pub checkout_debt_limit: Option<MoneyLimit>,
    /// `circulation.debt.renewal_debt_limit` (Koha: `FineNoRenewals`).
    pub renewal_debt_limit: Option<MoneyLimit>,
    /// `circulation.debt.hold_debt_limit` (Koha: `maxoutstanding`).
    pub hold_debt_limit: Option<MoneyLimit>,
    /// `circulation.debt.overdue_fine_cap` (Koha: `MaxFine`).
    pub overdue_fine_cap: Option<MoneyLimit>,
    /// `circulation.debt.require_payment_method` (Koha: `RequirePaymentType`).
    pub require_payment_method: Option<bool>,
    /// `circulation.desk_blocks.allow_fine_override` (Koha: `AllowFineOverride`).
    pub allow_fine_override: Option<bool>,
    /// `circulation.desk_blocks.all_fines_need_override` (Koha: `AllFinesNeedOverride`).
    pub all_fines_need_override: Option<bool>,
    /// `circulation.desk_blocks.allow_too_many_override` (Koha: `AllowTooManyOverride`).
    pub allow_too_many_override: Option<bool>,
    /// `circulation.desk_blocks.allow_hold_policy_override` (Koha:
    /// `AllowHoldPolicyOverride`).
    pub allow_hold_policy_override: Option<bool>,
    /// `circulation.desk_blocks.allow_not_for_loan_override` (Koha:
    /// `AllowNotForLoanOverride`).
    pub allow_not_for_loan_override: Option<bool>,
    /// `circulation.desk_blocks.lost_item_checkout` (Koha: `IssueLostItem`).
    pub lost_item_checkout: Option<LostItemCheckout>,
    /// `circulation.desk_blocks.auto_return_checked_out` (Koha:
    /// `AutoReturnCheckedOutItems`).
    pub auto_return_checked_out: Option<bool>,
    /// `circulation.debt.charge_lost_items` (Koha:
    /// `WhenLostChargeReplacementFee`).
    pub charge_lost_items: Option<bool>,
    /// `circulation.debt.forgive_lost_item_fine` (Koha:
    /// `WhenLostForgiveFine`).
    pub forgive_lost_item_fine: Option<bool>,
    /// `circulation.debt.lost_refund_days` (Koha:
    /// `NoRefundOnLostReturnedItemsAge`).
    pub lost_refund_days: Option<u32>,
    /// `circulation.debt.paid_lost_refund_days` (Koha:
    /// `NoRefundOnLostFinesPaidAge`).
    pub paid_lost_refund_days: Option<u32>,
    /// `circulation.desk_blocks.allow_several_copies` (Koha:
    /// `AllowMultipleIssuesOnABiblio`).
    pub allow_several_copies: Option<bool>,
    /// `circulation.holds.fill_holds_at_checkin` (Koha: `HoldsAutoFill`).
    pub fill_holds_at_checkin: Option<bool>,
    /// `circulation.holds.holds_on_damaged_items` (Koha: `AllowHoldsOnDamagedItems`).
    pub holds_on_damaged_items: Option<bool>,
    /// `circulation.holds.holds_on_own_loans` (Koha: `AllowHoldsOnPatronsPossessions`).
    pub holds_on_own_loans: Option<bool>,
    /// `circulation.holds.pickup_where_on_shelf` (Koha: `OPACHoldsIfAvailableAtPickup`).
    pub pickup_where_on_shelf: Option<bool>,
    /// `circulation.closed_days.pickup_skips_closed_days` (Koha: `ExcludeHolidaysFromMaxPickUpDelay`).
    pub pickup_skips_closed_days: Option<bool>,
    /// `circulation.closed_days.expire_holds_on_closed_days` (Koha: `ExpireReservesOnHolidays`).
    pub expire_holds_on_closed_days: Option<bool>,
    /// `circulation.debt.debt_blocks_automatic_renewal` (Koha: `FineNoRenewalsBlockAutoRenew`).
    pub debt_blocks_automatic_renewal: Option<bool>,
    /// `circulation.holds.renew_when_copies_fill_holds` (Koha: `AllowRenewalIfOtherItemsAvailable`).
    pub renew_when_copies_fill_holds: Option<bool>,
    /// `circulation.desk_blocks.allow_held_item_checkout` (Koha: `AllowHoldCheckoutOverride`).
    pub allow_held_item_checkout: Option<bool>,
    /// `circulation.loans.barcode_filter` (Koha: `itemBarcodeInputFilter`).
    pub barcode_filter: Option<BarcodeFilter>,
    /// `circulation.holds.default_pickup` (Koha: `DefaultHoldPickupLocation`).
    pub default_pickup: Option<HoldPickup>,
    /// `circulation.holds.default_end` (Koha: `DefaultHoldExpirationdate`).
    pub default_hold_end: Option<bool>,
    /// `circulation.holds.default_end_after` (Koha: `DefaultHoldExpirationdatePeriod`).
    pub default_hold_end_after: Option<u32>,
    /// `circulation.holds.default_end_unit` (Koha: `DefaultHoldExpirationdateUnitOfTime`).
    pub default_hold_end_unit: Option<HoldEndUnit>,
    /// `circulation.holds.later_day` (Koha: `AllowHoldDateInFuture`).
    pub holds_for_later_day: Option<bool>,
    /// `circulation.holds.patron_notes` (Koha: `OpacHoldNotes`).
    pub patron_hold_notes: Option<bool>,
    /// `circulation.holds.terminal_holds_wait` (Koha: `HoldsNeedProcessingSIP`).
    pub terminal_holds_wait: Option<bool>,
    /// `circulation.holds.pass_expired_hold_on` (Koha: `ExpireReservesAutoFill`).
    pub pass_expired_hold_on: Option<bool>,
    /// `circulation.holds.print_slip_when_set_aside` (Koha: `HoldsAutoFillPrintSlip`).
    pub print_slip_when_set_aside: Option<bool>,
    /// `circulation.holds.several_titles` (Koha: `DisplayMultiPlaceHold`).
    pub several_titles: Option<bool>,
    /// `circulation.holds.hold_fee_mode` (Koha: `HoldFeeMode`).
    pub hold_fee_mode: Option<HoldFeeMoment>,
    /// `circulation.holds.title_hold_fee` (Koha: `TitleHoldFeeStrategy`).
    pub title_hold_fee: Option<TitleHoldFee>,
    /// `circulation.holds.several_items` (Koha: `DisplayMultiItemHolds`).
    pub several_items: Option<bool>,
    /// `circulation.holds.patrons_choose_later_day` (Koha: `OPACAllowHoldDateInFuture`).
    pub patrons_choose_later_day: Option<bool>,
    /// `circulation.holds.required_days` (Koha: `OPACMandatoryHoldDates`).
    pub required_hold_days: Option<RequiredHoldDays>,
    /// `circulation.holds.count_days_ahead` (Koha: `ConfirmFutureHolds`).
    pub count_holds_days_ahead: Option<u32>,
    /// `circulation.holds.later_day_blocks_renewal` (Koha: `FutureHoldsBlockRenewals`).
    pub later_day_blocks_renewal: Option<bool>,
    /// `circulation.enrolment.expired_patron_may_not` (Koha:
    /// `BlockExpiredPatronOpacActions`).
    pub expired_patron_may_not: Option<ExpiredPatronBlocks>,
    /// `circulation.debt.credits_lower_renewal_debt` (Koha:
    /// `FineNoRenewalsIncludeCredits`).
    pub credits_lower_renewal_debt: Option<bool>,
    /// `circulation.loans.staff_set_automatic_renewal` (Koha: `AllowSetAutomaticRenewal`).
    pub staff_set_automatic_renewal: Option<bool>,
    /// `circulation.loans.renew_when_fine_is_paid` (Koha: `RenewAccruingItemWhenPaid`).
    pub renew_when_fine_is_paid: Option<bool>,
    /// `circulation.desk_blocks.block_withdrawing_when` (Koha:
    /// `PreventWithdrawingItemsStatus`).
    pub block_withdrawing_when: Option<WithdrawalBlocks>,
    /// `circulation.desk_blocks.overdue_restriction_end` (Koha: `AutoRemoveOverduesRestrictions`).
    pub overdue_restriction_end: Option<OverdueRestrictionEnd>,
    /// `circulation.debt.auto_use_credits` (Koha: `AccountAutoReconcile`).
    pub auto_use_credits: Option<bool>,
    /// `circulation.desk_blocks.overdues_block_checkout` (Koha: `OverduesBlockCirc`).
    pub overdues_block_checkout: Option<OverduesBlockCheckout>,
    /// `circulation.desk_blocks.restriction_blocks_renewing` (Koha:
    /// `RestrictionBlockRenewing`).
    pub restriction_blocks_renewing: Option<bool>,
    /// `circulation.desk_blocks.block_withdrawn_returns` (Koha:
    /// `BlockReturnOfWithdrawnItems`).
    pub block_withdrawn_returns: Option<bool>,
    /// `circulation.desk_blocks.block_lost_returns` (Koha: `BlockReturnOfLostItems`).
    pub block_lost_returns: Option<bool>,
    /// `circulation.desk_blocks.overdues_block_renewing` (Koha: `OverduesBlockRenewing`).
    pub overdues_block_renewing: Option<OverduesBlockRenewing>,
    /// `circulation.closed_days.fines_calendar` (Koha: `finesCalendar`).
    pub fines_calendar: Option<FinesCalendar>,
    /// `circulation.closed_days.fines_include_grace_period` (Koha: `FinesIncludeGracePeriod`).
    pub fines_include_grace_period: Option<bool>,
    /// `circulation.closed_days.charge_fines_on_closed_days` (Koha: `ChargeFinesOnClosedDays`).
    pub charge_fines_on_closed_days: Option<bool>,
    /// `circulation.closed_days.suspensions_calendar` (Koha: `SuspensionsCalendar`).
    pub suspensions_calendar: Option<SuspensionsCalendar>,
    /// `circulation.closed_days.cumulative_restriction_periods` (Koha:
    /// `CumulativeRestrictionPeriods`).
    pub cumulative_restriction_periods: Option<bool>,
    /// `circulation.closed_days.overdue_notice_calendar` (Koha: `OverdueNoticeCalendar`).
    pub overdue_notice_calendar: Option<bool>,
    /// `circulation.high_holds.decrease_loan_high_holds` (Koha: `decreaseLoanHighHolds`).
    pub decrease_loan_high_holds: Option<bool>,
    /// `circulation.high_holds.decrease_loan_high_holds_control` (Koha:
    /// `decreaseLoanHighHoldsControl`).
    pub decrease_loan_high_holds_control: Option<HighHoldsControl>,
    /// `circulation.high_holds.decrease_loan_high_holds_value` (Koha:
    /// `decreaseLoanHighHoldsValue`).
    pub decrease_loan_high_holds_value: Option<u32>,
    /// `circulation.high_holds.decrease_loan_high_holds_duration` (Koha:
    /// `decreaseLoanHighHoldsDuration`).
    pub decrease_loan_high_holds_duration: Option<u32>,
    /// `circulation.high_holds.decrease_loan_high_holds_ignore_statuses` (Koha:
    /// `decreaseLoanHighHoldsIgnoreStatuses`).
    pub decrease_loan_high_holds_ignore_statuses: Option<IgnoredStatuses>,
    /// `circulation.enrolment.membership_expiry_days_notice` (Koha:
    /// `MembershipExpiryDaysNotice`).
    pub membership_expiry_days_notice: Option<u32>,
    /// `circulation.hold_notices.hold_reminder_days`, which Koha keeps in a crontab.
    pub hold_reminder_days: Option<u32>,
    /// `circulation.holds.hold_for_suggester` (Koha: `PlaceHoldsOnOrdersFromSuggestions`).
    pub hold_for_suggester: Option<bool>,
    /// `circulation.account_messages.welcome_email` (Koha: `AutoEmailNewUser`).
    pub welcome_email: Option<bool>,
    /// `circulation.account_messages.password_change_email` (Koha:
    /// `NotifyPasswordChange`).
    pub password_change_email: Option<bool>,
    /// `circulation.account_messages.payment_receipt_email` (Koha:
    /// `AutomaticEmailReceipts`).
    pub payment_receipt_email: Option<bool>,
    /// `circulation.enrolment.notify_borrower_departure` (Koha:
    /// `NotifyBorrowerDeparture`).
    pub notify_borrower_departure: Option<u32>,
    /// `circulation.enrolment.cardnumber_shortest` (Koha: `CardnumberLength`).
    pub cardnumber_shortest: Option<u32>,
    /// `circulation.enrolment.cardnumber_longest` (Koha: `CardnumberLength`).
    pub cardnumber_longest: Option<u32>,
    /// `circulation.enrolment.patron_required_fields` (Koha: `BorrowerMandatoryField`).
    pub patron_required_fields: Option<FormFields>,
    /// `circulation.enrolment.patron_hidden_fields` (Koha: `BorrowerUnwantedField`).
    pub patron_hidden_fields: Option<FormFields>,
    /// `circulation.service.service_idle`.
    pub service_idle: Option<ServiceIdle>,
    /// `circulation.renewal_notices.renewal_notice` (Koha: `RenewalSendNotice`).
    pub renewal_notice: Option<bool>,
    /// `circulation.hold_notices.hold_placed_patron_email` (Koha:
    /// `EmailPatronWhenHoldIsPlaced`).
    pub hold_placed_patron_email: Option<bool>,
    /// `circulation.hold_notices.hold_placed_library_email` (Koha:
    /// `emailLibrarianWhenHoldIsPlaced`).
    pub hold_placed_library_email: Option<bool>,
    /// `circulation.printed_notices.print_notices_max_lines` (Koha:
    /// `PrintNoticesMaxLines`).
    pub print_notices_max_lines: Option<u32>,
    /// `circulation.printed_notices.email_overdues_no_email` (Koha:
    /// `EmailOverduesNoEmail`).
    pub email_overdues_no_email: Option<bool>,
    /// `circulation.desk_search.item_barcode_fallback_search` (Koha:
    /// `itemBarcodeFallbackSearch`).
    pub item_barcode_fallback_search: Option<bool>,
    /// `circulation.enrolment.patron_folded_fields` (Koha: `CollapseFieldsPatronAddForm` and
    /// `PatronQuickAddFields`).
    pub patron_folded_fields: Option<FormFields>,
    /// `circulation.enrolment.dependent_prefill_fields` (Koha: `PrefillGuaranteeField`).
    pub dependent_prefill_fields: Option<SharedFields>,
    /// `circulation.enrolment.update_expiry_date_on_category_change` (Koha:
    /// `UpdateExpiryDateOnCategoryChange`).
    pub update_expiry_date_on_category_change: Option<OnCategoryChange>,
    /// `circulation.enrolment.update_messaging_prefs_on_category_change` (Koha:
    /// `UpdateMessagingPrefsOnCategoryChange`).
    pub update_messaging_prefs_on_category_change: Option<OnCategoryChange>,
    /// `circulation.desk_blocks.restrict_failed_notices` (Koha:
    /// `RestrictPatronsWithFailedNotices`).
    pub restrict_failed_notices: Option<bool>,
    /// `circulation.holds.patron_changes_pickup` (Koha: `OPACAllowUserToChangeBranch`).
    pub patron_changes_pickup: Option<MovableStatuses>,
    /// `circulation.loans.patron_loan_notes` (Koha: `AllowCheckoutNotes`).
    pub patron_loan_notes: Option<bool>,
    /// `circulation.enrolment.patron_age_restriction` (Koha: `PatronAgeRestriction`).
    pub patron_age_restriction: Option<u32>,
    /// `circulation.enrolment.patron_self_registration_age_restriction` (Koha:
    /// `PatronSelfRegistrationAgeRestriction`).
    pub patron_self_registration_age_restriction: Option<u32>,
    /// `circulation.enrolment.show_patron_first_name` (Koha:
    /// `ShowPatronFirstnameIfDifferentThanPreferredname`).
    pub show_patron_first_name: Option<bool>,
    /// `circulation.enrolment.notice_email` (Koha: `EmailFieldPrimary`,
    /// `EmailFieldPrecedence` and `EmailFieldSelection`).
    pub notice_email: Option<NoticeEmail>,
    /// `circulation.enrolment.category_change_by_age` (Koha: the job
    /// `misc/cronjobs/update_patrons_category.pl`).
    pub category_change_by_age: Option<bool>,
    /// `circulation.privacy.policy_consent` (Koha: `PrivacyPolicyConsent`).
    pub policy_consent: Option<PolicyConsent>,
    /// `circulation.privacy.unsubscribe_reflection_days` (Koha:
    /// `UnsubscribeReflectionDelay`).
    pub unsubscribe_reflection_days: Option<u32>,
    /// `circulation.enrolment.change_staff_password` (Koha:
    /// `ForcePasswordResetWhenSetByStaff`).
    pub change_staff_password: Option<bool>,
    /// `circulation.loans.loan_count_fields` (Koha: `StatisticsFields`).
    pub loan_count_fields: Option<LoanCountFields>,
    /// `circulation.loans.renewal_base` (Koha:
    /// `ManualRenewalPeriodBase`).
    pub renewal_base: Option<RenewalBase>,
    /// `circulation.loans.automatic_renewal_base` (Koha:
    /// `AutomaticRenewalPeriodBase`).
    pub automatic_renewal_base: Option<RenewalBase>,
    /// `circulation.loans.automatic_renewal_notices` (Koha:
    /// `AutoRenewalNotices`).
    pub automatic_renewal_notices: Option<bool>,
    /// `circulation.loans.patrons_control_automatic_renewal` (Koha:
    /// `AllowPatronToControlAutorenewal`).
    pub patrons_control_automatic_renewal: Option<bool>,
    /// `circulation.loans.on_site_checkouts` (Koha:
    /// `OnSiteCheckouts`).
    pub on_site_checkouts: Option<bool>,
    /// `circulation.loans.record_local_use` (Koha:
    /// `RecordLocalUseOnReturn`).
    pub record_local_use: Option<bool>,
    /// `circulation.enrolment.enrolment_renewal_base` (Koha:
    /// `BorrowerRenewalPeriodBase`).
    pub enrolment_renewal_base: Option<EnrolmentRenewalBase>,
    /// `circulation.holds.patrons_suspend_holds` (Koha: `SuspendHoldsOpac`).
    pub patrons_suspend_holds: Option<bool>,
    /// `circulation.holds.expire_waiting_holds` (Koha: `ExpireReservesMaxPickUpDelay`).
    pub expire_waiting_holds: Option<bool>,
    /// `circulation.holds.total_holds_limit` (Koha: `maxreserves`).
    pub total_holds_limit: Option<u32>,
    /// `circulation.return_claims.claim_returned_charge_fee` (Koha:
    /// `ClaimReturnedChargeFee`).
    pub claim_returned_charge_fee: Option<ClaimCharge>,
    /// `circulation.return_claims.claim_returned_lost_value` (Koha:
    /// `ClaimReturnedLostValue`).
    pub claim_returned_lost_value: Option<u32>,
    /// The version of the row, which an edit must name.
    pub row_version: i64,
}

impl CirculationRow {
    /// A row with every column empty.
    pub const EMPTY: Self = Self {
        return_before_expiry: None,
        checkout_debt_limit: None,
        renewal_debt_limit: None,
        hold_debt_limit: None,
        overdue_fine_cap: None,
        require_payment_method: None,
        allow_fine_override: None,
        all_fines_need_override: None,
        allow_too_many_override: None,
        allow_hold_policy_override: None,
        allow_not_for_loan_override: None,
        lost_item_checkout: None,
        auto_return_checked_out: None,
        charge_lost_items: None,
        forgive_lost_item_fine: None,
        lost_refund_days: None,
        paid_lost_refund_days: None,
        allow_several_copies: None,
        fill_holds_at_checkin: None,
        holds_on_damaged_items: None,
        holds_on_own_loans: None,
        pickup_where_on_shelf: None,
        pickup_skips_closed_days: None,
        expire_holds_on_closed_days: None,
        debt_blocks_automatic_renewal: None,
        renew_when_copies_fill_holds: None,
        allow_held_item_checkout: None,
        barcode_filter: None,
        default_pickup: None,
        default_hold_end: None,
        default_hold_end_after: None,
        default_hold_end_unit: None,
        holds_for_later_day: None,
        patron_hold_notes: None,
        terminal_holds_wait: None,
        pass_expired_hold_on: None,
        print_slip_when_set_aside: None,
        several_titles: None,
        hold_fee_mode: None,
        title_hold_fee: None,
        several_items: None,
        patrons_choose_later_day: None,
        required_hold_days: None,
        count_holds_days_ahead: None,
        later_day_blocks_renewal: None,
        expired_patron_may_not: None,
        credits_lower_renewal_debt: None,
        staff_set_automatic_renewal: None,
        renew_when_fine_is_paid: None,
        block_withdrawing_when: None,
        overdue_restriction_end: None,
        auto_use_credits: None,
        overdues_block_checkout: None,
        restriction_blocks_renewing: None,
        block_withdrawn_returns: None,
        block_lost_returns: None,
        overdues_block_renewing: None,
        fines_calendar: None,
        fines_include_grace_period: None,
        charge_fines_on_closed_days: None,
        suspensions_calendar: None,
        cumulative_restriction_periods: None,
        overdue_notice_calendar: None,
        decrease_loan_high_holds: None,
        decrease_loan_high_holds_control: None,
        decrease_loan_high_holds_value: None,
        decrease_loan_high_holds_duration: None,
        decrease_loan_high_holds_ignore_statuses: None,
        membership_expiry_days_notice: None,
        hold_reminder_days: None,
        hold_for_suggester: None,
        welcome_email: None,
        password_change_email: None,
        payment_receipt_email: None,
        notify_borrower_departure: None,
        cardnumber_shortest: None,
        cardnumber_longest: None,
        patron_required_fields: None,
        patron_hidden_fields: None,
        service_idle: None,
        renewal_notice: None,
        hold_placed_patron_email: None,
        hold_placed_library_email: None,
        print_notices_max_lines: None,
        email_overdues_no_email: None,
        item_barcode_fallback_search: None,
        patron_folded_fields: None,
        dependent_prefill_fields: None,
        update_expiry_date_on_category_change: None,
        update_messaging_prefs_on_category_change: None,
        restrict_failed_notices: None,
        patron_changes_pickup: None,
        patron_loan_notes: None,
        patron_age_restriction: None,
        patron_self_registration_age_restriction: None,
        show_patron_first_name: None,
        notice_email: None,
        category_change_by_age: None,
        policy_consent: None,
        unsubscribe_reflection_days: None,
        change_staff_password: None,
        loan_count_fields: None,
        renewal_base: None,
        automatic_renewal_base: None,
        automatic_renewal_notices: None,
        patrons_control_automatic_renewal: None,
        on_site_checkouts: None,
        record_local_use: None,
        enrolment_renewal_base: None,
        patrons_suspend_holds: None,
        expire_waiting_holds: None,
        total_holds_limit: None,
        claim_returned_charge_fee: None,
        claim_returned_lost_value: None,
        row_version: 0,
    };

    /// The value saved in `column`, with the row's version as its source.
    const fn saved<T: Copy>(&self, column: Option<T>) -> Option<Resolved<T>> {
        match column {
            Some(value) => Some(Resolved {
                value,
                source: Source::Institution {
                    row_version: self.row_version,
                },
            }),
            None => None,
        }
    }
}

/// The value of a choice that only the institution row and Koha set: `elzevir.toml` has no
/// key for it.
const fn saved_or_koha<T: Copy>(saved: Option<Resolved<T>>, koha_default: T) -> Resolved<T> {
    match saved {
        Some(resolved) => resolved,
        None => Resolved {
            value: koha_default,
            source: Source::KohaDefault,
        },
    }
}

/// The circulation values of `elzevir.toml`, as the file gives them: `None` where the key is
/// absent. The server reads the file once and hands these to the store when it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CirculationFile {
    /// `[circulation] renewal_base` (Koha: `ManualRenewalPeriodBase`).
    pub renewal_base: Option<RenewalBase>,
    /// `[circulation] automatic_renewal_base` (Koha: `AutomaticRenewalPeriodBase`).
    pub automatic_renewal_base: Option<RenewalBase>,
    /// `[circulation] automatic_renewal_notices` (Koha: `AutoRenewalNotices`).
    pub automatic_renewal_notices: Option<bool>,
    /// `[circulation] patrons_control_automatic_renewal` (Koha:
    /// `AllowPatronToControlAutorenewal`).
    pub patrons_control_automatic_renewal: Option<bool>,
    /// `[circulation] on_site_checkouts` (Koha: `OnSiteCheckouts`).
    pub on_site_checkouts: Option<bool>,
    /// `[circulation] record_local_use` (Koha: `RecordLocalUseOnReturn`).
    pub record_local_use: Option<bool>,
    /// `[circulation] enrolment_renewal_base` (Koha: `BorrowerRenewalPeriodBase`).
    pub enrolment_renewal_base: Option<EnrolmentRenewalBase>,
    /// `[circulation.holds] expire_waiting` (Koha: `ExpireReservesMaxPickUpDelay`).
    pub expire_waiting_holds: Option<bool>,
    /// `[circulation.holds] patrons_suspend` (Koha: `SuspendHoldsOpac`).
    pub patrons_suspend_holds: Option<bool>,
}

/// The circulation policy in force for one operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CirculationPolicy {
    return_before_expiry: Resolved<bool>,
    checkout_debt_limit: Resolved<MoneyLimit>,
    renewal_debt_limit: Resolved<MoneyLimit>,
    hold_debt_limit: Resolved<MoneyLimit>,
    overdue_fine_cap: Resolved<MoneyLimit>,
    require_payment_method: Resolved<bool>,
    allow_fine_override: Resolved<bool>,
    all_fines_need_override: Resolved<bool>,
    allow_too_many_override: Resolved<bool>,
    allow_hold_policy_override: Resolved<bool>,
    allow_not_for_loan_override: Resolved<bool>,
    lost_item_checkout: Resolved<LostItemCheckout>,
    auto_return_checked_out: Resolved<bool>,
    lost_items: LostItemChoices,
    auto_use_credits: Resolved<bool>,
    allow_several_copies: Resolved<bool>,
    fill_holds_at_checkin: Resolved<bool>,
    holds_on_damaged_items: Resolved<bool>,
    holds_on_own_loans: Resolved<bool>,
    pickup_where_on_shelf: Resolved<bool>,
    pickup_skips_closed_days: Resolved<bool>,
    expire_holds_on_closed_days: Resolved<bool>,
    debt_blocks_automatic_renewal: Resolved<bool>,
    renew_when_copies_fill_holds: Resolved<bool>,
    allow_held_item_checkout: Resolved<bool>,
    barcode_filter: Resolved<BarcodeFilter>,
    default_pickup: Resolved<HoldPickup>,
    default_hold_end: Resolved<bool>,
    default_hold_end_after: Resolved<u32>,
    default_hold_end_unit: Resolved<HoldEndUnit>,
    holds_for_later_day: Resolved<bool>,
    patron_hold_notes: Resolved<bool>,
    terminal_holds_wait: Resolved<bool>,
    pass_expired_hold_on: Resolved<bool>,
    print_slip_when_set_aside: Resolved<bool>,
    several_titles: Resolved<bool>,
    hold_fee_mode: Resolved<HoldFeeMoment>,
    title_hold_fee: Resolved<TitleHoldFee>,
    several_items: Resolved<bool>,
    patrons_choose_later_day: Resolved<bool>,
    required_hold_days: Resolved<RequiredHoldDays>,
    count_holds_days_ahead: Resolved<u32>,
    later_day_blocks_renewal: Resolved<bool>,
    expired_patron_may_not: Resolved<ExpiredPatronBlocks>,
    credits_lower_renewal_debt: Resolved<bool>,
    staff_set_automatic_renewal: Resolved<bool>,
    renew_when_fine_is_paid: Resolved<bool>,
    block_withdrawing_when: Resolved<WithdrawalBlocks>,
    overdue_restriction_end: Resolved<OverdueRestrictionEnd>,
    overdues_block_checkout: Resolved<OverduesBlockCheckout>,
    restriction_blocks_renewing: Resolved<bool>,
    block_withdrawn_returns: Resolved<bool>,
    block_lost_returns: Resolved<bool>,
    overdues_block_renewing: Resolved<OverduesBlockRenewing>,
    fines_calendar: Resolved<FinesCalendar>,
    fines_include_grace_period: Resolved<bool>,
    charge_fines_on_closed_days: Resolved<bool>,
    suspensions_calendar: Resolved<SuspensionsCalendar>,
    cumulative_restriction_periods: Resolved<bool>,
    overdue_notice_calendar: Resolved<bool>,
    high_holds: HighHoldsChoices,
    membership_expiry_days_notice: Resolved<u32>,
    hold_reminder_days: Resolved<u32>,
    hold_for_suggester: Resolved<bool>,
    account_messages: AccountMessageChoices,
    notify_borrower_departure: Resolved<u32>,
    cardnumber_shortest: Resolved<u32>,
    cardnumber_longest: Resolved<u32>,
    patron_required_fields: Resolved<FormFields>,
    patron_hidden_fields: Resolved<FormFields>,
    service_idle: Resolved<ServiceIdle>,
    event_notices: EventNoticeChoices,
    print_notices_max_lines: Resolved<u32>,
    email_overdues_no_email: Resolved<bool>,
    item_barcode_fallback_search: Resolved<bool>,
    patron_folded_fields: Resolved<FormFields>,
    dependent_prefill_fields: Resolved<SharedFields>,
    update_expiry_date_on_category_change: Resolved<OnCategoryChange>,
    update_messaging_prefs_on_category_change: Resolved<OnCategoryChange>,
    restrict_failed_notices: Resolved<bool>,
    patron_changes_pickup: Resolved<MovableStatuses>,
    patron_loan_notes: Resolved<bool>,
    patron_age_restriction: Resolved<u32>,
    patron_self_registration_age_restriction: Resolved<u32>,
    show_patron_first_name: Resolved<bool>,
    notice_email: Resolved<NoticeEmail>,
    category_change_by_age: Resolved<bool>,
    policy_consent: Resolved<PolicyConsent>,
    unsubscribe_reflection_days: Resolved<u32>,
    change_staff_password: Resolved<bool>,
    loan_count_fields: Resolved<LoanCountFields>,
    return_claims: ReturnClaimChoices,
    renewal_base: Resolved<RenewalBase>,
    automatic_renewal_base: Resolved<RenewalBase>,
    automatic_renewal_notices: Resolved<bool>,
    patrons_control_automatic_renewal: Resolved<bool>,
    on_site_checkouts: Resolved<bool>,
    record_local_use: Resolved<bool>,
    enrolment_renewal_base: Resolved<EnrolmentRenewalBase>,
    expire_waiting_holds: Resolved<bool>,
    patrons_suspend_holds: Resolved<bool>,
    total_holds_limit: Resolved<u32>,
}

/// The value a new Koha installation has for a yes-or-no choice of the registry. Each
/// getter asks for its choice's own type, which a test of every choice's default checks.
pub(crate) const fn koha_boolean(choice: ChoiceKey) -> bool {
    match choice.info().value {
        ChoiceType::Boolean { koha_default } => koha_default,
        ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => false,
    }
}

/// The value a new Koha installation has for `IssueLostItem`, from the registry.
const fn koha_lost_item() -> LostItemCheckout {
    match ChoiceKey::LostItemCheckout.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match LostItemCheckout::from_koha(koha_default) {
                Some(value) => value,
                None => LostItemCheckout::Alert,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => LostItemCheckout::Alert,
    }
}

/// Koha's default for `OverduesBlockCirc`, as the registry declares it.
const fn koha_overdues_at_checkout() -> OverduesBlockCheckout {
    match ChoiceKey::OverduesBlockCheckout.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OverduesBlockCheckout::from_koha(koha_default) {
                Some(value) => value,
                None => OverduesBlockCheckout::Allow,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OverduesBlockCheckout::Allow,
    }
}

/// The value a new Koha installation has for `OverduesBlockRenewing`, from the registry.
const fn koha_overdues() -> OverduesBlockRenewing {
    match ChoiceKey::OverduesBlockRenewing.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OverduesBlockRenewing::from_koha(koha_default) {
                Some(value) => value,
                None => OverduesBlockRenewing::Allow,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OverduesBlockRenewing::Allow,
    }
}

/// The registry's own default for the time a service in progress lasts without activity.
const fn default_service_idle() -> ServiceIdle {
    match ChoiceKey::ServiceIdle.info().value {
        ChoiceType::Options { koha_default, .. } => match ServiceIdle::from_name(koha_default) {
            Some(value) => value,
            None => ServiceIdle::Minutes15,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => ServiceIdle::Minutes15,
    }
}

/// The value a new Koha installation has for one of the two choices of a change of
/// category, from the registry.
const fn koha_on_category_change(choice: ChoiceKey) -> OnCategoryChange {
    match choice.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OnCategoryChange::from_koha(koha_default) {
                Some(value) => value,
                None => OnCategoryChange::AskYes,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OnCategoryChange::AskYes,
    }
}

/// The value a new Koha installation has for `AutoRemoveOverduesRestrictions`, from the
/// registry.
const fn koha_overdue_restriction_end() -> OverdueRestrictionEnd {
    match ChoiceKey::OverdueRestrictionEnd.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match OverdueRestrictionEnd::from_koha(koha_default) {
                Some(value) => value,
                None => OverdueRestrictionEnd::Staff,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => OverdueRestrictionEnd::Staff,
    }
}

/// The value a new Koha installation has for `finesCalendar`, from the registry.
const fn koha_fines_calendar() -> FinesCalendar {
    match ChoiceKey::FinesCalendar.info().value {
        ChoiceType::Options { koha_default, .. } => match FinesCalendar::from_koha(koha_default) {
            Some(value) => value,
            None => FinesCalendar::NoFinesWhenClosed,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => FinesCalendar::NoFinesWhenClosed,
    }
}

/// The value a new Koha installation has for `SuspensionsCalendar`, from the registry.
const fn koha_suspensions_calendar() -> SuspensionsCalendar {
    match ChoiceKey::SuspensionsCalendar.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match SuspensionsCalendar::from_koha(koha_default) {
                Some(value) => value,
                None => SuspensionsCalendar::NoSuspensionsWhenClosed,
            }
        }
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => SuspensionsCalendar::NoSuspensionsWhenClosed,
    }
}

/// The group "Messages about the account", resolved: the institution row's values, else
/// Koha's (docs/specs/circulation/account-messages.md, item 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AccountMessageChoices {
    welcome: Resolved<bool>,
    password_change: Resolved<bool>,
    payment_receipt: Resolved<bool>,
}

impl AccountMessageChoices {
    const fn resolve(row: &CirculationRow) -> Self {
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
struct EventNoticeChoices {
    renewal: Resolved<bool>,
    hold_placed_patron: Resolved<bool>,
    hold_placed_library: Resolved<bool>,
}

impl EventNoticeChoices {
    const fn resolve(row: &CirculationRow) -> Self {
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

/// The group "Holds and loan period", resolved: the institution row's values, else Koha's
/// (`elzevir.toml` has no key for them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HighHoldsChoices {
    enabled: Resolved<bool>,
    control: Resolved<HighHoldsControl>,
    threshold: Resolved<u32>,
    duration: Resolved<u32>,
    ignored: Resolved<IgnoredStatuses>,
}

impl HighHoldsChoices {
    const fn resolve(row: &CirculationRow) -> Self {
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
struct ReturnClaimChoices {
    charge: Resolved<ClaimCharge>,
    lost_value: Resolved<u32>,
}

impl ReturnClaimChoices {
    const fn resolve(row: &CirculationRow) -> Self {
        Self {
            charge: saved_or_koha(row.saved(row.claim_returned_charge_fee), ClaimCharge::Ask),
            lost_value: saved_or_koha(
                row.saved(row.claim_returned_lost_value),
                koha_whole_number(ChoiceKey::ClaimReturnedLostValue),
            ),
        }
    }
}

/// The choices about the money of a lost Item, resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LostItemChoices {
    charge_lost_items: Resolved<bool>,
    forgive_lost_item_fine: Resolved<bool>,
    lost_refund_days: Resolved<u32>,
    paid_lost_refund_days: Resolved<u32>,
}

impl LostItemChoices {
    const fn resolve(row: &CirculationRow) -> Self {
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

/// The value a new Koha installation has for `HoldFeeMode`, from the registry.
const fn koha_hold_fee_mode() -> HoldFeeMoment {
    match ChoiceKey::HoldFeeMode.info().value {
        ChoiceType::Options { koha_default, .. } => match HoldFeeMoment::from_koha(koha_default) {
            Some(value) => value,
            None => HoldFeeMoment::Queue,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => HoldFeeMoment::Queue,
    }
}

/// The value a new Koha installation has for `TitleHoldFeeStrategy`, from the registry.
const fn koha_title_hold_fee() -> TitleHoldFee {
    match ChoiceKey::TitleHoldFee.info().value {
        ChoiceType::Options { koha_default, .. } => match TitleHoldFee::from_koha(koha_default) {
            Some(value) => value,
            None => TitleHoldFee::Highest,
        },
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => TitleHoldFee::Highest,
    }
}

/// The value a new Koha installation has for `decreaseLoanHighHoldsControl`, from the
/// registry.
const fn koha_high_holds_control() -> HighHoldsControl {
    match ChoiceKey::DecreaseLoanHighHoldsControl.info().value {
        ChoiceType::Options { koha_default, .. } => {
            match HighHoldsControl::from_koha(koha_default) {
                Some(value) => value,
                None => HighHoldsControl::Static,
            }
        }
        ChoiceType::Boolean { .. }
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
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::OptionSet { .. } => 0,
    }
}

/// The value a new Koha installation has for `DefaultHoldPickupLocation`, from the registry.
const fn koha_default_pickup() -> HoldPickup {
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
const fn koha_hold_end_unit() -> HoldEndUnit {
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
const fn koha_required_hold_days() -> RequiredHoldDays {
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
const fn koha_barcode_filter() -> BarcodeFilter {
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
const fn koha_withdrawal_blocks() -> WithdrawalBlocks {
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
const fn koha_expired_patron_blocks() -> ExpiredPatronBlocks {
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
const fn koha_ignored_statuses() -> IgnoredStatuses {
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
const fn koha_movable_statuses() -> MovableStatuses {
    match ChoiceKey::PatronChangesPickup.info().value {
        ChoiceType::OptionSet { koha_default, .. } => MovableStatuses::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => MovableStatuses::NONE,
    }
}

/// The value a new Koha installation has for `StatisticsFields`, from the registry.
const fn koha_loan_count_fields() -> LoanCountFields {
    match ChoiceKey::LoanCountFields.info().value {
        ChoiceType::OptionSet { koha_default, .. } => LoanCountFields::from_names(koha_default),
        ChoiceType::Boolean { .. }
        | ChoiceType::MoneyLimit { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. } => LoanCountFields::NONE,
    }
}

/// The value a new Koha installation has for a money choice of the registry.
const fn koha_money(choice: ChoiceKey) -> MoneyLimit {
    match choice.info().value {
        ChoiceType::MoneyLimit { koha_default_cents } => MoneyLimit::from_cents(koha_default_cents),
        ChoiceType::Boolean { .. }
        | ChoiceType::Options { .. }
        | ChoiceType::WholeNumber { .. }
        | ChoiceType::OptionSet { .. } => MoneyLimit::NoLimit,
    }
}

/// A money choice as the operations read it: the amount, or `None` for no limit, with its
/// source.
const fn amount(limit: Resolved<MoneyLimit>) -> Resolved<Option<Money>> {
    Resolved {
        value: limit.value.amount(),
        source: limit.source,
    }
}

impl CirculationPolicy {
    /// The policy of a new Koha installation: every value at Koha's default.
    #[must_use]
    pub const fn koha_defaults() -> Self {
        Self::resolve(
            &CirculationFile {
                renewal_base: None,
                automatic_renewal_base: None,
                automatic_renewal_notices: None,
                patrons_control_automatic_renewal: None,
                on_site_checkouts: None,
                record_local_use: None,
                enrolment_renewal_base: None,
                expire_waiting_holds: None,
                patrons_suspend_holds: None,
            },
            &CirculationRow::EMPTY,
        )
    }

    /// The policy in force: for each choice, the institution row's value, else the
    /// file's, else Koha's default.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one field per choice, each reading its own column and default"
    )]
    pub const fn resolve(file: &CirculationFile, row: &CirculationRow) -> Self {
        Self {
            return_before_expiry: saved_or_koha(
                row.saved(row.return_before_expiry),
                koha_boolean(ChoiceKey::ReturnBeforeExpiry),
            ),
            checkout_debt_limit: saved_or_koha(
                row.saved(row.checkout_debt_limit),
                koha_money(ChoiceKey::CheckoutDebtLimit),
            ),
            renewal_debt_limit: saved_or_koha(
                row.saved(row.renewal_debt_limit),
                koha_money(ChoiceKey::RenewalDebtLimit),
            ),
            hold_debt_limit: saved_or_koha(
                row.saved(row.hold_debt_limit),
                koha_money(ChoiceKey::HoldDebtLimit),
            ),
            overdue_fine_cap: saved_or_koha(
                row.saved(row.overdue_fine_cap),
                koha_money(ChoiceKey::OverdueFineCap),
            ),
            require_payment_method: saved_or_koha(
                row.saved(row.require_payment_method),
                koha_boolean(ChoiceKey::RequirePaymentMethod),
            ),
            allow_fine_override: saved_or_koha(
                row.saved(row.allow_fine_override),
                koha_boolean(ChoiceKey::AllowFineOverride),
            ),
            all_fines_need_override: saved_or_koha(
                row.saved(row.all_fines_need_override),
                koha_boolean(ChoiceKey::AllFinesNeedOverride),
            ),
            allow_too_many_override: saved_or_koha(
                row.saved(row.allow_too_many_override),
                koha_boolean(ChoiceKey::AllowTooManyOverride),
            ),
            allow_hold_policy_override: saved_or_koha(
                row.saved(row.allow_hold_policy_override),
                koha_boolean(ChoiceKey::AllowHoldPolicyOverride),
            ),
            allow_not_for_loan_override: saved_or_koha(
                row.saved(row.allow_not_for_loan_override),
                koha_boolean(ChoiceKey::AllowNotForLoanOverride),
            ),
            lost_item_checkout: saved_or_koha(row.saved(row.lost_item_checkout), koha_lost_item()),
            auto_return_checked_out: saved_or_koha(
                row.saved(row.auto_return_checked_out),
                koha_boolean(ChoiceKey::AutoReturnCheckedOut),
            ),
            overdues_block_checkout: saved_or_koha(
                row.saved(row.overdues_block_checkout),
                koha_overdues_at_checkout(),
            ),
            restriction_blocks_renewing: saved_or_koha(
                row.saved(row.restriction_blocks_renewing),
                koha_boolean(ChoiceKey::RestrictionBlocksRenewing),
            ),
            block_withdrawn_returns: saved_or_koha(
                row.saved(row.block_withdrawn_returns),
                koha_boolean(ChoiceKey::BlockWithdrawnReturns),
            ),
            block_lost_returns: saved_or_koha(
                row.saved(row.block_lost_returns),
                koha_boolean(ChoiceKey::BlockLostReturns),
            ),
            overdues_block_renewing: saved_or_koha(
                row.saved(row.overdues_block_renewing),
                koha_overdues(),
            ),
            fines_calendar: saved_or_koha(row.saved(row.fines_calendar), koha_fines_calendar()),
            fines_include_grace_period: saved_or_koha(
                row.saved(row.fines_include_grace_period),
                koha_boolean(ChoiceKey::FinesIncludeGracePeriod),
            ),
            charge_fines_on_closed_days: saved_or_koha(
                row.saved(row.charge_fines_on_closed_days),
                koha_boolean(ChoiceKey::ChargeFinesOnClosedDays),
            ),
            suspensions_calendar: saved_or_koha(
                row.saved(row.suspensions_calendar),
                koha_suspensions_calendar(),
            ),
            cumulative_restriction_periods: saved_or_koha(
                row.saved(row.cumulative_restriction_periods),
                koha_boolean(ChoiceKey::CumulativeRestrictionPeriods),
            ),
            overdue_notice_calendar: saved_or_koha(
                row.saved(row.overdue_notice_calendar),
                koha_boolean(ChoiceKey::OverdueNoticeCalendar),
            ),
            high_holds: HighHoldsChoices::resolve(row),
            lost_items: LostItemChoices::resolve(row),
            allow_several_copies: saved_or_koha(
                row.saved(row.allow_several_copies),
                koha_boolean(ChoiceKey::AllowSeveralCopies),
            ),
            fill_holds_at_checkin: saved_or_koha(
                row.saved(row.fill_holds_at_checkin),
                koha_boolean(ChoiceKey::FillHoldsAtCheckin),
            ),
            holds_on_damaged_items: saved_or_koha(
                row.saved(row.holds_on_damaged_items),
                koha_boolean(ChoiceKey::HoldsOnDamagedItems),
            ),
            holds_on_own_loans: saved_or_koha(
                row.saved(row.holds_on_own_loans),
                koha_boolean(ChoiceKey::HoldsOnOwnLoans),
            ),
            pickup_where_on_shelf: saved_or_koha(
                row.saved(row.pickup_where_on_shelf),
                koha_boolean(ChoiceKey::PickupWhereOnShelf),
            ),
            pickup_skips_closed_days: saved_or_koha(
                row.saved(row.pickup_skips_closed_days),
                koha_boolean(ChoiceKey::PickupSkipsClosedDays),
            ),
            expire_holds_on_closed_days: saved_or_koha(
                row.saved(row.expire_holds_on_closed_days),
                koha_boolean(ChoiceKey::ExpireHoldsOnClosedDays),
            ),
            debt_blocks_automatic_renewal: saved_or_koha(
                row.saved(row.debt_blocks_automatic_renewal),
                koha_boolean(ChoiceKey::DebtBlocksAutomaticRenewal),
            ),
            renew_when_copies_fill_holds: saved_or_koha(
                row.saved(row.renew_when_copies_fill_holds),
                koha_boolean(ChoiceKey::RenewWhenCopiesFillHolds),
            ),
            barcode_filter: saved_or_koha(row.saved(row.barcode_filter), koha_barcode_filter()),
            default_pickup: saved_or_koha(row.saved(row.default_pickup), koha_default_pickup()),
            default_hold_end: saved_or_koha(
                row.saved(row.default_hold_end),
                koha_boolean(ChoiceKey::DefaultEnd),
            ),
            default_hold_end_after: saved_or_koha(
                row.saved(row.default_hold_end_after),
                koha_whole_number(ChoiceKey::DefaultEndAfter),
            ),
            default_hold_end_unit: saved_or_koha(
                row.saved(row.default_hold_end_unit),
                koha_hold_end_unit(),
            ),
            holds_for_later_day: saved_or_koha(
                row.saved(row.holds_for_later_day),
                koha_boolean(ChoiceKey::LaterDay),
            ),
            patron_hold_notes: saved_or_koha(
                row.saved(row.patron_hold_notes),
                koha_boolean(ChoiceKey::PatronNotes),
            ),
            terminal_holds_wait: saved_or_koha(
                row.saved(row.terminal_holds_wait),
                koha_boolean(ChoiceKey::TerminalHoldsWait),
            ),
            pass_expired_hold_on: saved_or_koha(
                row.saved(row.pass_expired_hold_on),
                koha_boolean(ChoiceKey::PassExpiredHoldOn),
            ),
            print_slip_when_set_aside: saved_or_koha(
                row.saved(row.print_slip_when_set_aside),
                koha_boolean(ChoiceKey::PrintSlipWhenSetAside),
            ),
            several_titles: saved_or_koha(
                row.saved(row.several_titles),
                koha_boolean(ChoiceKey::SeveralTitles),
            ),
            hold_fee_mode: saved_or_koha(row.saved(row.hold_fee_mode), koha_hold_fee_mode()),
            title_hold_fee: saved_or_koha(row.saved(row.title_hold_fee), koha_title_hold_fee()),
            several_items: saved_or_koha(
                row.saved(row.several_items),
                koha_boolean(ChoiceKey::SeveralItems),
            ),
            patrons_choose_later_day: saved_or_koha(
                row.saved(row.patrons_choose_later_day),
                koha_boolean(ChoiceKey::PatronsChooseLaterDay),
            ),
            required_hold_days: saved_or_koha(
                row.saved(row.required_hold_days),
                koha_required_hold_days(),
            ),
            count_holds_days_ahead: saved_or_koha(
                row.saved(row.count_holds_days_ahead),
                koha_whole_number(ChoiceKey::CountDaysAhead),
            ),
            later_day_blocks_renewal: saved_or_koha(
                row.saved(row.later_day_blocks_renewal),
                koha_boolean(ChoiceKey::LaterDayBlocksRenewal),
            ),
            expired_patron_may_not: saved_or_koha(
                row.saved(row.expired_patron_may_not),
                koha_expired_patron_blocks(),
            ),
            credits_lower_renewal_debt: saved_or_koha(
                row.saved(row.credits_lower_renewal_debt),
                koha_boolean(ChoiceKey::CreditsLowerRenewalDebt),
            ),
            staff_set_automatic_renewal: saved_or_koha(
                row.saved(row.staff_set_automatic_renewal),
                koha_boolean(ChoiceKey::StaffSetAutomaticRenewal),
            ),
            renew_when_fine_is_paid: saved_or_koha(
                row.saved(row.renew_when_fine_is_paid),
                koha_boolean(ChoiceKey::RenewWhenFineIsPaid),
            ),
            allow_held_item_checkout: saved_or_koha(
                row.saved(row.allow_held_item_checkout),
                koha_boolean(ChoiceKey::AllowHeldItemCheckout),
            ),
            block_withdrawing_when: saved_or_koha(
                row.saved(row.block_withdrawing_when),
                koha_withdrawal_blocks(),
            ),
            overdue_restriction_end: saved_or_koha(
                row.saved(row.overdue_restriction_end),
                koha_overdue_restriction_end(),
            ),
            auto_use_credits: saved_or_koha(
                row.saved(row.auto_use_credits),
                koha_boolean(ChoiceKey::AutoUseCredits),
            ),
            membership_expiry_days_notice: saved_or_koha(
                row.saved(row.membership_expiry_days_notice),
                koha_whole_number(ChoiceKey::MembershipExpiryDaysNotice),
            ),
            hold_reminder_days: saved_or_koha(
                row.saved(row.hold_reminder_days),
                koha_whole_number(ChoiceKey::HoldReminderDays),
            ),
            hold_for_suggester: saved_or_koha(
                row.saved(row.hold_for_suggester),
                koha_boolean(ChoiceKey::HoldForSuggester),
            ),
            account_messages: AccountMessageChoices::resolve(row),
            notify_borrower_departure: saved_or_koha(
                row.saved(row.notify_borrower_departure),
                koha_whole_number(ChoiceKey::NotifyBorrowerDeparture),
            ),
            cardnumber_shortest: saved_or_koha(
                row.saved(row.cardnumber_shortest),
                koha_whole_number(ChoiceKey::CardnumberShortest),
            ),
            cardnumber_longest: saved_or_koha(
                row.saved(row.cardnumber_longest),
                koha_whole_number(ChoiceKey::CardnumberLongest),
            ),
            // Koha requires the card number and the surname, which every patron has.
            patron_required_fields: saved_or_koha(
                row.saved(row.patron_required_fields),
                FormFields::NONE,
            ),
            patron_hidden_fields: saved_or_koha(
                row.saved(row.patron_hidden_fields),
                FormFields::NONE,
            ),
            service_idle: saved_or_koha(row.saved(row.service_idle), default_service_idle()),
            event_notices: EventNoticeChoices::resolve(row),
            return_claims: ReturnClaimChoices::resolve(row),
            print_notices_max_lines: saved_or_koha(
                row.saved(row.print_notices_max_lines),
                koha_whole_number(ChoiceKey::PrintNoticesMaxLines),
            ),
            email_overdues_no_email: saved_or_koha(
                row.saved(row.email_overdues_no_email),
                koha_boolean(ChoiceKey::EmailOverduesNoEmail),
            ),
            item_barcode_fallback_search: saved_or_koha(
                row.saved(row.item_barcode_fallback_search),
                koha_boolean(ChoiceKey::ItemBarcodeFallbackSearch),
            ),
            patron_folded_fields: saved_or_koha(
                row.saved(row.patron_folded_fields),
                FormFields::NONE,
            ),
            dependent_prefill_fields: saved_or_koha(
                row.saved(row.dependent_prefill_fields),
                SharedFields::KOHA_DEFAULT,
            ),
            update_expiry_date_on_category_change: saved_or_koha(
                row.saved(row.update_expiry_date_on_category_change),
                koha_on_category_change(ChoiceKey::UpdateExpiryDateOnCategoryChange),
            ),
            update_messaging_prefs_on_category_change: saved_or_koha(
                row.saved(row.update_messaging_prefs_on_category_change),
                koha_on_category_change(ChoiceKey::UpdateMessagingPrefsOnCategoryChange),
            ),
            restrict_failed_notices: saved_or_koha(
                row.saved(row.restrict_failed_notices),
                koha_boolean(ChoiceKey::RestrictFailedNotices),
            ),
            patron_loan_notes: saved_or_koha(
                row.saved(row.patron_loan_notes),
                koha_boolean(ChoiceKey::PatronLoanNotes),
            ),
            // Koha installs the preference empty: disabled.
            policy_consent: saved_or_koha(row.saved(row.policy_consent), PolicyConsent::NotAsked),
            unsubscribe_reflection_days: saved_or_koha(
                row.saved(row.unsubscribe_reflection_days),
                koha_whole_number(ChoiceKey::UnsubscribeReflectionDays),
            ),
            change_staff_password: saved_or_koha(
                row.saved(row.change_staff_password),
                koha_boolean(ChoiceKey::ChangeStaffPassword),
            ),
            loan_count_fields: saved_or_koha(
                row.saved(row.loan_count_fields),
                koha_loan_count_fields(),
            ),
            patron_changes_pickup: saved_or_koha(
                row.saved(row.patron_changes_pickup),
                koha_movable_statuses(),
            ),
            patron_age_restriction: saved_or_koha(
                row.saved(row.patron_age_restriction),
                koha_whole_number(ChoiceKey::PatronAgeRestriction),
            ),
            patron_self_registration_age_restriction: saved_or_koha(
                row.saved(row.patron_self_registration_age_restriction),
                koha_whole_number(ChoiceKey::PatronSelfRegistrationAgeRestriction),
            ),
            show_patron_first_name: saved_or_koha(
                row.saved(row.show_patron_first_name),
                koha_boolean(ChoiceKey::ShowPatronFirstName),
            ),
            notice_email: saved_or_koha(row.saved(row.notice_email), NoticeEmail::FirstThenSecond),
            category_change_by_age: saved_or_koha(
                row.saved(row.category_change_by_age),
                koha_boolean(ChoiceKey::CategoryChangeByAge),
            ),
            renewal_base: saved_or_file(
                row.saved(row.renewal_base),
                file.renewal_base,
                "[circulation] renewal_base",
                RenewalBase::DueDate,
            ),
            automatic_renewal_base: saved_or_file(
                row.saved(row.automatic_renewal_base),
                file.automatic_renewal_base,
                "[circulation] automatic_renewal_base",
                RenewalBase::DueDate,
            ),
            automatic_renewal_notices: saved_or_file(
                row.saved(row.automatic_renewal_notices),
                file.automatic_renewal_notices,
                "[circulation] automatic_renewal_notices",
                true,
            ),
            patrons_control_automatic_renewal: saved_or_file(
                row.saved(row.patrons_control_automatic_renewal),
                file.patrons_control_automatic_renewal,
                "[circulation] patrons_control_automatic_renewal",
                false,
            ),
            on_site_checkouts: saved_or_file(
                row.saved(row.on_site_checkouts),
                file.on_site_checkouts,
                "[circulation] on_site_checkouts",
                false,
            ),
            record_local_use: saved_or_file(
                row.saved(row.record_local_use),
                file.record_local_use,
                "[circulation] record_local_use",
                false,
            ),
            enrolment_renewal_base: saved_or_file(
                row.saved(row.enrolment_renewal_base),
                file.enrolment_renewal_base,
                "[circulation] enrolment_renewal_base",
                EnrolmentRenewalBase::Now,
            ),
            expire_waiting_holds: saved_or_file(
                row.saved(row.expire_waiting_holds),
                file.expire_waiting_holds,
                "[circulation.holds] expire_waiting",
                false,
            ),
            patrons_suspend_holds: saved_or_file(
                row.saved(row.patrons_suspend_holds),
                file.patrons_suspend_holds,
                "[circulation.holds] patrons_suspend",
                true,
            ),
            total_holds_limit: saved_or_koha(
                row.saved(row.total_holds_limit),
                koha_whole_number(ChoiceKey::TotalHoldsLimit),
            ),
        }
    }

    /// Whether a due date stops at the end of the patron's enrolment (Koha:
    /// `ReturnBeforeExpiry`, off).
    #[must_use]
    pub const fn return_before_expiry(&self) -> Resolved<bool> {
        self.return_before_expiry
    }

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

    /// `circulation.closed_days.fines_calendar` (Koha: `finesCalendar`).
    #[must_use]
    pub const fn fines_calendar(&self) -> Resolved<FinesCalendar> {
        self.fines_calendar
    }

    /// `circulation.closed_days.fines_include_grace_period` (Koha: `FinesIncludeGracePeriod`).
    #[must_use]
    pub const fn fines_include_grace_period(&self) -> Resolved<bool> {
        self.fines_include_grace_period
    }

    /// `circulation.closed_days.charge_fines_on_closed_days` (Koha: `ChargeFinesOnClosedDays`).
    #[must_use]
    pub const fn charge_fines_on_closed_days(&self) -> Resolved<bool> {
        self.charge_fines_on_closed_days
    }

    /// `circulation.closed_days.suspensions_calendar` (Koha: `SuspensionsCalendar`).
    #[must_use]
    pub const fn suspensions_calendar(&self) -> Resolved<SuspensionsCalendar> {
        self.suspensions_calendar
    }

    /// `circulation.closed_days.cumulative_restriction_periods` (Koha:
    /// `CumulativeRestrictionPeriods`).
    #[must_use]
    pub const fn cumulative_restriction_periods(&self) -> Resolved<bool> {
        self.cumulative_restriction_periods
    }

    /// `circulation.closed_days.overdue_notice_calendar` (Koha: `OverdueNoticeCalendar`).
    #[must_use]
    pub const fn overdue_notice_calendar(&self) -> Resolved<bool> {
        self.overdue_notice_calendar
    }

    /// Whether a loan is shorter when many patrons wait (Koha: `decreaseLoanHighHolds`,
    /// off).
    #[must_use]
    pub const fn decrease_loan_high_holds(&self) -> Resolved<bool> {
        self.high_holds.enabled
    }

    /// How the waiting holds are counted (Koha: `decreaseLoanHighHoldsControl`, `static`).
    #[must_use]
    pub const fn decrease_loan_high_holds_control(&self) -> Resolved<HighHoldsControl> {
        self.high_holds.control
    }

    /// The holds allowed before a loan is shorter (Koha: `decreaseLoanHighHoldsValue`,
    /// empty, read as 0).
    #[must_use]
    pub const fn decrease_loan_high_holds_value(&self) -> Resolved<u32> {
        self.high_holds.threshold
    }

    /// The shorter loan in days where no rule sets it (Koha:
    /// `decreaseLoanHighHoldsDuration`, empty, read as 0).
    #[must_use]
    pub const fn decrease_loan_high_holds_duration(&self) -> Resolved<u32> {
        self.high_holds.duration
    }

    /// The Item statuses left out of the dynamic count (Koha:
    /// `decreaseLoanHighHoldsIgnoreStatuses`, none).
    #[must_use]
    pub const fn decrease_loan_high_holds_ignore_statuses(&self) -> Resolved<IgnoredStatuses> {
        self.high_holds.ignored
    }

    /// Whether a payment states the method it was received in (Koha: `RequirePaymentType`,
    /// off).
    #[must_use]
    pub const fn require_payment_method(&self) -> Resolved<bool> {
        self.require_payment_method
    }

    /// How many days before an enrolment ends its notice goes; zero for no notice (Koha:
    /// `MembershipExpiryDaysNotice`, empty, read as 0).
    #[must_use]
    pub const fn membership_expiry_days_notice(&self) -> Resolved<u32> {
        self.membership_expiry_days_notice
    }

    /// How many days before the last day for pickup the reminder of a waiting hold goes;
    /// zero, the default, for none (docs/specs/circulation/hold-reminder.md, item 1).
    #[must_use]
    pub const fn hold_reminder_days(&self) -> Resolved<u32> {
        self.hold_reminder_days
    }

    /// Whether the reader who suggested a purchase gets a hold on the title once it is
    /// ordered (Koha: `PlaceHoldsOnOrdersFromSuggestions`, off).
    #[must_use]
    pub const fn hold_for_suggester(&self) -> Resolved<bool> {
        self.hold_for_suggester
    }

    /// Whether a new patron gets the welcome e-mail (Koha: `AutoEmailNewUser`, off).
    #[must_use]
    pub const fn welcome_email(&self) -> Resolved<bool> {
        self.account_messages.welcome
    }

    /// Whether a patron whose password changed is told by e-mail (Koha:
    /// `NotifyPasswordChange`, on).
    #[must_use]
    pub const fn password_change_email(&self) -> Resolved<bool> {
        self.account_messages.password_change
    }

    /// Whether a payment or a write-off sends its receipt by e-mail (Koha:
    /// `AutomaticEmailReceipts`, off).
    #[must_use]
    pub const fn payment_receipt_email(&self) -> Resolved<bool> {
        self.account_messages.payment_receipt
    }

    /// How many days before an enrolment ends the desk, the portal and the terminal say
    /// so; zero never (Koha: `NotifyBorrowerDeparture`).
    #[must_use]
    pub const fn notify_borrower_departure(&self) -> Resolved<u32> {
        self.notify_borrower_departure
    }

    /// The fewest characters of a card number; zero for no limit (Koha:
    /// `CardnumberLength`).
    #[must_use]
    pub const fn cardnumber_shortest(&self) -> Resolved<u32> {
        self.cardnumber_shortest
    }

    /// The most characters of a card number; zero for no limit (Koha:
    /// `CardnumberLength`).
    #[must_use]
    pub const fn cardnumber_longest(&self) -> Resolved<u32> {
        self.cardnumber_longest
    }

    /// The length of the library's card numbers, from the two choices.
    #[must_use]
    pub const fn card_length(&self) -> CardLength {
        CardLength::new(
            self.cardnumber_shortest.value,
            self.cardnumber_longest.value,
        )
    }

    /// The patron fields the library requires (Koha: `BorrowerMandatoryField`).
    #[must_use]
    pub const fn patron_required_fields(&self) -> Resolved<FormFields> {
        self.patron_required_fields
    }

    /// The patron fields the library leaves out of the form (Koha:
    /// `BorrowerUnwantedField`).
    #[must_use]
    pub const fn patron_hidden_fields(&self) -> Resolved<FormFields> {
        self.patron_hidden_fields
    }

    /// The patron fields the desk form keeps folded (Koha: `CollapseFieldsPatronAddForm` and
    /// `PatronQuickAddFields`).
    #[must_use]
    pub const fn patron_folded_fields(&self) -> Resolved<FormFields> {
        self.patron_folded_fields
    }

    /// The guarantor's fields copied into a dependent's form (Koha:
    /// `PrefillGuaranteeField`).
    #[must_use]
    pub const fn dependent_prefill_fields(&self) -> Resolved<SharedFields> {
        self.dependent_prefill_fields
    }

    /// Whether a patron who changes category takes the end of enrolment it gives (Koha:
    /// `UpdateExpiryDateOnCategoryChange`).
    #[must_use]
    pub const fn update_expiry_date_on_category_change(&self) -> Resolved<OnCategoryChange> {
        self.update_expiry_date_on_category_change
    }

    /// Whether a patron who changes category takes its notices (Koha:
    /// `UpdateMessagingPrefsOnCategoryChange`).
    #[must_use]
    pub const fn update_messaging_prefs_on_category_change(&self) -> Resolved<OnCategoryChange> {
        self.update_messaging_prefs_on_category_change
    }

    /// What a change of category does, from the two choices.
    #[must_use]
    pub const fn category_move(&self) -> CategoryMove {
        CategoryMove {
            expiry: self.update_expiry_date_on_category_change.value,
            notices: self.update_messaging_prefs_on_category_change.value,
        }
    }

    /// The greatest age at which the library registers someone; zero for no limit (Koha:
    /// `PatronAgeRestriction`).
    #[must_use]
    pub const fn patron_age_restriction(&self) -> Resolved<u32> {
        self.patron_age_restriction
    }

    /// The greatest age at which someone registers on the portal; zero follows
    /// [`Self::patron_age_restriction`] (Koha: `PatronSelfRegistrationAgeRestriction`).
    #[must_use]
    pub const fn patron_self_registration_age_restriction(&self) -> Resolved<u32> {
        self.patron_self_registration_age_restriction
    }

    /// Whether a patron search also shows the first name of who uses a preferred name (Koha:
    /// `ShowPatronFirstnameIfDifferentThanPreferredname`).
    #[must_use]
    pub const fn show_patron_first_name(&self) -> Resolved<bool> {
        self.show_patron_first_name
    }

    /// Which of a patron's two e-mail addresses the notices go to (Koha:
    /// `EmailFieldPrimary`).
    #[must_use]
    pub const fn notice_email(&self) -> Resolved<NoticeEmail> {
        self.notice_email
    }

    /// Whether who grew past the ages of their category goes to the next one by itself
    /// (Koha: the job `misc/cronjobs/update_patrons_category.pl`).
    #[must_use]
    pub const fn category_change_by_age(&self) -> Resolved<bool> {
        self.category_change_by_age
    }

    /// The age limit of a registration at the desk.
    #[must_use]
    pub const fn age_limit(&self) -> AgeLimit {
        AgeLimit::new(self.patron_age_restriction.value)
    }

    /// The age limit of a registration on the portal: its own, else the desk's.
    #[must_use]
    pub const fn portal_age_limit(&self) -> AgeLimit {
        match self.patron_self_registration_age_restriction.value {
            0 => self.age_limit(),
            years => AgeLimit::new(years),
        }
    }

    /// The patron form its three choices make.
    #[must_use]
    pub const fn patron_form(&self) -> PatronForm {
        PatronForm {
            required: self.patron_required_fields.value,
            hidden: self.patron_hidden_fields.value,
            folded: self.patron_folded_fields.value,
        }
    }

    /// How long a service in progress lasts without a request of its session: 15 minutes,
    /// a default of Elzevir's own, since Koha keeps no service in progress.
    #[must_use]
    pub const fn service_idle(&self) -> Resolved<ServiceIdle> {
        self.service_idle
    }

    /// Whether a renewal tells a patron who wants the checkout message (Koha:
    /// `RenewalSendNotice`, off).
    #[must_use]
    pub const fn renewal_notice(&self) -> Resolved<bool> {
        self.event_notices.renewal
    }

    /// Whether a hold placed is confirmed to its patron by e-mail (Koha:
    /// `EmailPatronWhenHoldIsPlaced`, off).
    #[must_use]
    pub const fn hold_placed_patron_email(&self) -> Resolved<bool> {
        self.event_notices.hold_placed_patron
    }

    /// Whether a hold placed is told by e-mail to its patron's branch (Koha:
    /// `emailLibrarianWhenHoldIsPlaced`, off).
    #[must_use]
    pub const fn hold_placed_library_email(&self) -> Resolved<bool> {
        self.event_notices.hold_placed_library
    }

    /// The most Items a printed overdue notice lists; zero lists them all (Koha:
    /// `PrintNoticesMaxLines`, 0).
    #[must_use]
    pub const fn print_notices_max_lines(&self) -> Resolved<u32> {
        self.print_notices_max_lines
    }

    /// Whether the library gets an e-mail about the overdue notices of the day that wait on
    /// paper for want of an e-mail address (Koha: `EmailOverduesNoEmail`, on).
    #[must_use]
    pub const fn email_overdues_no_email(&self) -> Resolved<bool> {
        self.email_overdues_no_email
    }

    /// Whether a code no Item has is looked for in the catalog at the checkout (Koha:
    /// `itemBarcodeFallbackSearch`, no).
    #[must_use]
    pub const fn item_barcode_fallback_search(&self) -> Resolved<bool> {
        self.item_barcode_fallback_search
    }

    /// Whether a patron whose notice failed for want of a good address may not borrow until
    /// the staff lift it (Koha: `RestrictPatronsWithFailedNotices`, off).
    #[must_use]
    pub const fn restrict_failed_notices(&self) -> Resolved<bool> {
        self.restrict_failed_notices
    }

    /// In which states a patron may move their own hold to another pickup branch, on the
    /// OPAC and through the API (Koha: `OPACAllowUserToChangeBranch`, none).
    #[must_use]
    pub const fn patron_changes_pickup(&self) -> Resolved<MovableStatuses> {
        self.patron_changes_pickup
    }

    /// Whether patrons write notes about their loans for the staff to read (Koha:
    /// `AllowCheckoutNotes`, off).
    #[must_use]
    pub const fn patron_loan_notes(&self) -> Resolved<bool> {
        self.patron_loan_notes
    }

    /// Whether patrons are asked to accept the library's privacy policy (Koha:
    /// `PrivacyPolicyConsent`, disabled).
    #[must_use]
    pub const fn policy_consent(&self) -> Resolved<PolicyConsent> {
        self.policy_consent
    }

    /// How many days after refusing the policy, or asking for their data to be erased, a
    /// patron may change their mind before the account is closed; zero, the default, for
    /// never (Koha: `UnsubscribeReflectionDelay`, empty).
    #[must_use]
    pub const fn unsubscribe_reflection_days(&self) -> Resolved<u32> {
        self.unsubscribe_reflection_days
    }

    /// Whether a patron whose password the staff set has to choose another one before using
    /// their account (Koha: `ForcePasswordResetWhenSetByStaff`, off).
    #[must_use]
    pub const fn change_staff_password(&self) -> Resolved<bool> {
        self.change_staff_password
    }

    /// The fields of the Item that split the loan counts of the patron record (Koha:
    /// `StatisticsFields`, `location|itype|ccode`).
    #[must_use]
    pub const fn loan_count_fields(&self) -> Resolved<LoanCountFields> {
        self.loan_count_fields
    }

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

    /// The lost status a claimed Item gets: the number chosen, else 1. Koha offers no claims
    /// until a number is chosen.
    #[must_use]
    pub fn return_claim_status(&self) -> i64 {
        i64::from(self.return_claims.lost_value.value).max(1)
    }

    /// Where a renewal's new period starts (Koha: `ManualRenewalPeriodBase`, `date_due`).
    #[must_use]
    pub const fn renewal_base(&self) -> Resolved<RenewalBase> {
        self.renewal_base
    }

    /// Where an automatic renewal's new period starts (Koha: `AutomaticRenewalPeriodBase`,
    /// `date_due`).
    #[must_use]
    pub const fn automatic_renewal_base(&self) -> Resolved<RenewalBase> {
        self.automatic_renewal_base
    }

    /// Whether the automatic renewals send their result notices (Koha:
    /// `AutoRenewalNotices`, on).
    #[must_use]
    pub const fn automatic_renewal_notices(&self) -> Resolved<bool> {
        self.automatic_renewal_notices
    }

    /// Whether patrons turn automatic renewal on and off on the OPAC (Koha:
    /// `AllowPatronToControlAutorenewal`, off).
    #[must_use]
    pub const fn patrons_control_automatic_renewal(&self) -> Resolved<bool> {
        self.patrons_control_automatic_renewal
    }

    /// Whether the desk lends Items to be used inside the library (Koha: `OnSiteCheckouts`,
    /// off).
    #[must_use]
    pub const fn on_site_checkouts(&self) -> Resolved<bool> {
        self.on_site_checkouts
    }

    /// Whether a check-in of an Item not on loan records an in-house use (Koha:
    /// `RecordLocalUseOnReturn`, off).
    #[must_use]
    pub const fn record_local_use(&self) -> Resolved<bool> {
        self.record_local_use
    }

    /// Where a renewed enrolment's new period starts (Koha: `BorrowerRenewalPeriodBase`,
    /// `now`).
    #[must_use]
    pub const fn enrolment_renewal_base(&self) -> Resolved<EnrolmentRenewalBase> {
        self.enrolment_renewal_base
    }

    /// Whether holds waiting past their last day are cancelled (Koha:
    /// `ExpireReservesMaxPickUpDelay`, off).
    #[must_use]
    pub const fn expire_waiting_holds(&self) -> Resolved<bool> {
        self.expire_waiting_holds
    }

    /// Whether patrons suspend and resume their own holds (Koha: `SuspendHoldsOpac`, on).
    #[must_use]
    pub const fn patrons_suspend_holds(&self) -> Resolved<bool> {
        self.patrons_suspend_holds
    }

    /// Whether a patron is charged for the Item they lost (Koha:
    /// `WhenLostChargeReplacementFee`, on).
    #[must_use]
    pub const fn charge_lost_items(&self) -> Resolved<bool> {
        self.lost_items.charge_lost_items
    }

    /// Whether the overdue fine still owed is forgiven when the Item is lost (Koha:
    /// `WhenLostForgiveFine`, off).
    #[must_use]
    pub const fn forgive_lost_item_fine(&self) -> Resolved<bool> {
        self.lost_items.forgive_lost_item_fine
    }

    /// From how many days after the loss an Item gives nothing back, zero for no term
    /// (Koha: `NoRefundOnLostReturnedItemsAge`, none).
    #[must_use]
    pub const fn lost_refund_days(&self) -> Resolved<u32> {
        self.lost_items.lost_refund_days
    }

    /// After how many days a paid replacement charge is not given back, zero for no term
    /// (Koha: `NoRefundOnLostFinesPaidAge`, none).
    #[must_use]
    pub const fn paid_lost_refund_days(&self) -> Resolved<u32> {
        self.lost_items.paid_lost_refund_days
    }

    /// Whether a patron takes a second copy of a title already on loan to them without the
    /// desk being asked (Koha: `AllowMultipleIssuesOnABiblio`, on).
    #[must_use]
    pub const fn allow_several_copies(&self) -> Resolved<bool> {
        self.allow_several_copies
    }

    /// Whether the check-in desk sets the Item aside for the hold it answers without being
    /// asked (Koha: `HoldsAutoFill`, off).
    #[must_use]
    pub const fn fill_holds_at_checkin(&self) -> Resolved<bool> {
        self.fill_holds_at_checkin
    }

    /// Whether a damaged Item takes and fills holds (Koha: `AllowHoldsOnDamagedItems`, on).
    #[must_use]
    pub const fn holds_on_damaged_items(&self) -> Resolved<bool> {
        self.holds_on_damaged_items
    }

    /// Whether a patron may hold a title already on loan to them (Koha:
    /// `AllowHoldsOnPatronsPossessions`, on).
    #[must_use]
    pub const fn holds_on_own_loans(&self) -> Resolved<bool> {
        self.holds_on_own_loans
    }

    /// Whether a patron who places a hold may pick it up at a branch that has the title on
    /// the shelf (Koha: `OPACHoldsIfAvailableAtPickup`, on).
    #[must_use]
    pub const fn pickup_where_on_shelf(&self) -> Resolved<bool> {
        self.pickup_where_on_shelf
    }

    /// Whether the days the pickup branch is closed stay out of the days a hold waits (Koha:
    /// `ExcludeHolidaysFromMaxPickUpDelay`, off).
    #[must_use]
    pub const fn pickup_skips_closed_days(&self) -> Resolved<bool> {
        self.pickup_skips_closed_days
    }

    /// Whether a hold past its last day to pick up is cancelled on a day its branch is closed
    /// (Koha: `ExpireReservesOnHolidays`, on).
    #[must_use]
    pub const fn expire_holds_on_closed_days(&self) -> Resolved<bool> {
        self.expire_holds_on_closed_days
    }

    /// Whether the automatic renewal looks at the debt before anything else (Koha:
    /// `FineNoRenewalsBlockAutoRenew`, off).
    #[must_use]
    pub const fn debt_blocks_automatic_renewal(&self) -> Resolved<bool> {
        self.debt_blocks_automatic_renewal
    }

    /// Whether a loan is renewed when other copies on the shelf can fill every hold of the
    /// record (Koha: `AllowRenewalIfOtherItemsAvailable`, off).
    #[must_use]
    pub const fn renew_when_copies_fill_holds(&self) -> Resolved<bool> {
        self.renew_when_copies_fill_holds
    }

    /// Whether the desk may lend, once it confirms, an Item held for another patron (Koha:
    /// `AllowHoldCheckoutOverride`, on).
    #[must_use]
    pub const fn allow_held_item_checkout(&self) -> Resolved<bool> {
        self.allow_held_item_checkout
    }

    /// What is done to a scanned barcode before the Item is looked for (Koha:
    /// `itemBarcodeInputFilter`, nothing).
    #[must_use]
    pub const fn barcode_filter(&self) -> Resolved<BarcodeFilter> {
        self.barcode_filter
    }

    /// The pickup branch the hold form of the desk starts with (Koha:
    /// `DefaultHoldPickupLocation`, the desk's own).
    #[must_use]
    pub const fn default_pickup(&self) -> Resolved<HoldPickup> {
        self.default_pickup
    }

    /// Whether a hold nobody gave a last day to ends after a time in the queue (Koha:
    /// `DefaultHoldExpirationdate`, off).
    #[must_use]
    pub const fn default_hold_end(&self) -> Resolved<bool> {
        self.default_hold_end
    }

    /// After how many units of time it ends, with zero for never (Koha:
    /// `DefaultHoldExpirationdatePeriod`, 0).
    #[must_use]
    pub const fn default_hold_end_after(&self) -> Resolved<u32> {
        self.default_hold_end_after
    }

    /// The unit of that time (Koha: `DefaultHoldExpirationdateUnitOfTime`, days).
    #[must_use]
    pub const fn default_hold_end_unit(&self) -> Resolved<HoldEndUnit> {
        self.default_hold_end_unit
    }

    /// The three choices above as one rule: how long a hold nobody gave a last day to stays
    /// in the queue (docs/specs/circulation/holds.md, item 9a).
    #[must_use]
    pub const fn hold_end(&self) -> Option<DefaultHoldEnd> {
        if !self.default_hold_end.value || self.default_hold_end_after.value == 0 {
            return None;
        }
        Some(DefaultHoldEnd {
            after: self.default_hold_end_after.value,
            unit: self.default_hold_end_unit.value,
        })
    }

    /// Whether the staff may place a hold that enters the queue on a later day (Koha:
    /// `AllowHoldDateInFuture`, off).
    #[must_use]
    pub const fn holds_for_later_day(&self) -> Resolved<bool> {
        self.holds_for_later_day
    }

    /// Whether the patrons write a note on a hold and read the one it has, in the OPAC and
    /// through the API (Koha: `OpacHoldNotes`, off). The staff always may.
    #[must_use]
    pub const fn patron_hold_notes(&self) -> Resolved<bool> {
        self.patron_hold_notes
    }

    /// Whether an Item a hold is waiting for, returned at a self-service terminal, is set
    /// aside only when the staff read it in (Koha: `HoldsNeedProcessingSIP`, off).
    #[must_use]
    pub const fn terminal_holds_wait(&self) -> Resolved<bool> {
        self.terminal_holds_wait
    }

    /// Whether the Item of a waiting hold cancelled for being past its last day goes at once
    /// to the next hold in the queue (Koha: `ExpireReservesAutoFill`, off).
    #[must_use]
    pub const fn pass_expired_hold_on(&self) -> Resolved<bool> {
        self.pass_expired_hold_on
    }

    /// Whether the slip of a hold is printed at once when the check-in itself sets the Item
    /// aside (Koha: `HoldsAutoFillPrintSlip`, off).
    #[must_use]
    pub const fn print_slip_when_set_aside(&self) -> Resolved<bool> {
        self.print_slip_when_set_aside
    }

    /// Whether holds are placed on several titles in one step, from the results or a list
    /// (Koha: `DisplayMultiPlaceHold`, on).
    #[must_use]
    pub const fn several_titles(&self) -> Resolved<bool> {
        self.several_titles
    }

    /// When a hold is charged (Koha: `HoldFeeMode`, `not_always`).
    #[must_use]
    pub const fn hold_fee_mode(&self) -> Resolved<HoldFeeMoment> {
        self.hold_fee_mode
    }

    /// Which fee a hold on the title has when its Items differ (Koha:
    /// `TitleHoldFeeStrategy`, `highest`).
    #[must_use]
    pub const fn title_hold_fee(&self) -> Resolved<TitleHoldFee> {
        self.title_hold_fee
    }

    /// Whether holds are placed on several Items of a title in one step (Koha:
    /// `DisplayMultiItemHolds`, off).
    #[must_use]
    pub const fn several_items(&self) -> Resolved<bool> {
        self.several_items
    }

    /// Whether patrons may too, where the staff may (Koha: `OPACAllowHoldDateInFuture`, off).
    #[must_use]
    pub const fn patrons_choose_later_day(&self) -> Resolved<bool> {
        self.patrons_choose_later_day
    }

    /// The days a patron must give (Koha: `OPACMandatoryHoldDates`, none).
    #[must_use]
    pub const fn required_hold_days(&self) -> Resolved<RequiredHoldDays> {
        self.required_hold_days
    }

    /// How many days before its first day a hold already counts at check-in, at the checkout
    /// to its own patron and on the list of holds to pull (Koha: `ConfirmFutureHolds`, 0).
    #[must_use]
    pub const fn count_holds_days_ahead(&self) -> Resolved<u32> {
        self.count_holds_days_ahead
    }

    /// Whether a hold on the very Item also stops its renewal that many days ahead (Koha:
    /// `FutureHoldsBlockRenewals`, off).
    #[must_use]
    pub const fn later_day_blocks_renewal(&self) -> Resolved<bool> {
        self.later_day_blocks_renewal
    }

    /// What `placer` may and must say about the days of a hold
    /// (docs/specs/circulation/holds.md, items 3b and 9a).
    #[must_use]
    pub const fn hold_days(&self, placer: HoldPlacer) -> HoldDaysRules {
        let staff = self.holds_for_later_day.value;
        match placer {
            HoldPlacer::Staff => HoldDaysRules {
                may_start_later: staff,
                start_required: false,
                end_required: false,
            },
            HoldPlacer::Patron => {
                let may_start_later = staff && self.patrons_choose_later_day.value;
                let required = self.required_hold_days.value;
                HoldDaysRules {
                    may_start_later,
                    start_required: may_start_later
                        && matches!(required, RequiredHoldDays::Start | RequiredHoldDays::Both),
                    end_required: matches!(
                        required,
                        RequiredHoldDays::End | RequiredHoldDays::Both
                    ),
                }
            }
        }
    }

    /// The last first day a hold may have to count at the desk on `today`.
    #[must_use]
    pub fn holds_counted_until(&self, today: Date) -> Date {
        counted_until(today, self.count_holds_days_ahead.value)
    }

    /// The same for a hold on the very Item being renewed. A hold on any Item of the record
    /// counts from its first day on, whatever this choice, as in Koha.
    #[must_use]
    pub fn renewal_holds_until(&self, today: Date) -> Date {
        if self.later_day_blocks_renewal.value {
            self.holds_counted_until(today)
        } else {
            today
        }
    }

    /// What a patron whose enrolment ended no longer does alone (Koha:
    /// `BlockExpiredPatronOpacActions`, nothing).
    #[must_use]
    pub const fn expired_patron_may_not(&self) -> Resolved<ExpiredPatronBlocks> {
        self.expired_patron_may_not
    }

    /// Whether unused credits lower the debt that stops a renewal (Koha:
    /// `FineNoRenewalsIncludeCredits`, on).
    #[must_use]
    pub const fn credits_lower_renewal_debt(&self) -> Resolved<bool> {
        self.credits_lower_renewal_debt
    }

    /// Whether the desk may mark one loan to renew itself (Koha:
    /// `AllowSetAutomaticRenewal`, on).
    #[must_use]
    pub const fn staff_set_automatic_renewal(&self) -> Resolved<bool> {
        self.staff_set_automatic_renewal
    }

    /// Whether paying the whole fine of a late loan renews it (Koha:
    /// `RenewAccruingItemWhenPaid`, off).
    #[must_use]
    pub const fn renew_when_fine_is_paid(&self) -> Resolved<bool> {
        self.renew_when_fine_is_paid
    }

    /// What keeps an Item from being withdrawn (Koha: `PreventWithdrawingItemsStatus`,
    /// nothing).
    #[must_use]
    pub const fn block_withdrawing_when(&self) -> Resolved<WithdrawalBlocks> {
        self.block_withdrawing_when
    }

    /// When a returned Item ends the restriction an overdue notice made (Koha:
    /// `AutoRemoveOverduesRestrictions`, `no`).
    #[must_use]
    pub const fn overdue_restriction_end(&self) -> Resolved<OverdueRestrictionEnd> {
        self.overdue_restriction_end
    }

    /// Whether credits waiting pay what the patron owes by themselves (Koha:
    /// `AccountAutoReconcile`, off).
    #[must_use]
    pub const fn auto_use_credits(&self) -> Resolved<bool> {
        self.auto_use_credits
    }

    /// What the library chose about the money of a lost Item, for the operations.
    #[must_use]
    pub const fn lost_items(&self) -> LostSettings {
        LostSettings {
            charges: self.lost_items.charge_lost_items.value,
            forgives_fine: self.lost_items.forgive_lost_item_fine.value,
            refund_days: self.lost_items.lost_refund_days.value,
            paid_refund_days: self.lost_items.paid_lost_refund_days.value,
        }
    }

    /// The most holds a patron has at one time, zero for no limit (Koha: `maxreserves`,
    /// 50).
    #[must_use]
    pub const fn total_holds_limit(&self) -> Resolved<u32> {
        self.total_holds_limit
    }

    /// How a patron's debt limits checkouts and fines.
    ///
    /// Koha: `noissuescharge`, `AllowFineOverride`, `AllFinesNeedOverride` and `MaxFine`
    /// as resolved.
    #[must_use]
    pub const fn debt(&self) -> DebtSettings {
        DebtSettings {
            limit: amount(self.checkout_debt_limit),
            allow_override: self.allow_fine_override,
            all_need_override: self.all_fines_need_override,
            max_fine: self.overdue_fine_cap.value.amount(),
        }
    }

    /// What a checkout checks.
    ///
    /// Koha: `AllowTooManyOverride`, `AllowNotForLoanOverride` and `IssueLostItem` as
    /// resolved, `AutoReturnCheckedOutItems` off.
    #[must_use]
    pub const fn checkout(&self) -> CheckoutSettings {
        CheckoutSettings {
            allow_too_many_override: self.allow_too_many_override.value,
            allow_not_for_loan_override: self.allow_not_for_loan_override.value,
            lost_item: self.lost_item_checkout,
            overdues: self.overdues_block_checkout,
            auto_return_checked_out: self.auto_return_checked_out.value,
            several_copies: self.allow_several_copies,
            held_item: self.allow_held_item_checkout,
            debt: self.debt(),
        }
    }

    /// What a renewal checks.
    ///
    /// Koha: `NoRenewalBeforePrecision` `exact_time`; `OverduesBlockRenewing` and
    /// `FineNoRenewals` as resolved.
    #[must_use]
    pub const fn renewal(&self) -> RenewalSettings {
        RenewalSettings {
            overdues: self.overdues_block_renewing,
            precision: NoRenewalBeforePrecision::ExactTime,
            fine_limit: amount(self.renewal_debt_limit),
            restriction: self.restriction_blocks_renewing,
            debt_first_when_automatic: self.debt_blocks_automatic_renewal,
            credits_lower_debt: self.credits_lower_renewal_debt.value,
            expired_stops_automatic: Resolved {
                value: self.expired_patron_may_not.value.contains(OwnAction::Renew),
                source: self.expired_patron_may_not.source,
            },
        }
    }

    /// What placing a hold checks. Koha's staff desk (`reserve/placerequest.pl`) does not
    /// look at the debt; the OPAC and the REST API do (`Koha::Patron::can_place_holds`).
    ///
    /// Koha: `maxoutstanding` as resolved, `maxreserves` 50.
    #[must_use]
    pub const fn hold(&self, placer: HoldPlacer) -> HoldSettings {
        HoldSettings {
            max_outstanding: match placer {
                HoldPlacer::Staff => None,
                HoldPlacer::Patron => self.hold_debt_limit.value.amount(),
            },
            refuse_expired: matches!(placer, HoldPlacer::Patron)
                && self.expired_patron_may_not.value.contains(OwnAction::Hold),
            max_reserves: match self.total_holds_limit.value {
                0 => None,
                limit => Some(limit),
            },
        }
    }

    /// What a check-in checks.
    ///
    /// Koha: `BlockReturnOfWithdrawnItems` and `BlockReturnOfLostItems` as resolved,
    /// `AutomaticItemReturn` on.
    #[must_use]
    pub const fn checkin(&self) -> CheckinSettings {
        CheckinSettings {
            block_withdrawn: self.block_withdrawn_returns.value,
            block_lost: self.block_lost_returns.value,
            automatic_return: true,
        }
    }

    /// How overdue fines are counted.
    ///
    /// Koha: `CalculateFinesOnReturn` on (fixed, decision F-01); `finesCalendar`,
    /// `FinesIncludeGracePeriod` and `ChargeFinesOnClosedDays` as resolved.
    #[must_use]
    pub const fn fine(&self) -> FineSettings {
        FineSettings {
            on_return: true,
            calendar: self.fines_calendar.value,
            include_grace: self.fines_include_grace_period.value,
            charge_on_closed_days: self.charge_fines_on_closed_days.value,
        }
    }

    /// How suspensions for late returns are counted.
    ///
    /// Koha: `SuspensionsCalendar` `noSuspensionsWhenClosed`, `finesCalendar` as resolved,
    /// `CumulativeRestrictionPeriods` off.
    #[must_use]
    pub const fn suspension(&self) -> SuspensionSettings {
        SuspensionSettings {
            calendar: self.suspensions_calendar.value,
            fines_calendar: self.fines_calendar.value,
            cumulative: self.cumulative_restriction_periods.value,
        }
    }

    /// When a loan is shorter because many patrons wait
    /// ([high holds](../../../docs/specs/circulation/high-holds.md)).
    ///
    /// Koha: `decreaseLoanHighHolds`, `decreaseLoanHighHoldsControl`,
    /// `decreaseLoanHighHoldsValue`, `decreaseLoanHighHoldsDuration` and
    /// `decreaseLoanHighHoldsIgnoreStatuses` as resolved.
    #[must_use]
    pub const fn high_holds(&self) -> HighHoldsSettings {
        HighHoldsSettings {
            enabled: self.high_holds.enabled.value,
            control: Some(self.high_holds.control.value),
            threshold: self.high_holds.threshold.value,
            duration: self.high_holds.duration.value,
            ignored: self.high_holds.ignored.value,
        }
    }

    /// How overdue notices count days.
    ///
    /// Koha: `OverdueNoticeCalendar` off.
    #[must_use]
    pub const fn notice(&self) -> NoticeSettings {
        NoticeSettings {
            calendar: self.overdue_notice_calendar.value,
        }
    }

    /// What computing a due date reads besides the rule, the calendar and the patron.
    ///
    /// Koha: `ConsiderLibraryHoursInCirculation` is not applied yet (the calendar keeps the
    /// opening hours, and roadmap item `U-03` brings the choice), `ReturnBeforeExpiry` as
    /// resolved.
    #[must_use]
    pub const fn due_date<'a>(
        &self,
        rule: &'a LoanRule,
        calendar: &'a Calendar,
        patron_expiry: Option<Date>,
    ) -> DueDateContext<'a> {
        DueDateContext {
            rule,
            calendar,
            hours: &NO_HOURS,
            consider_hours: ConsiderLibraryHours::Ignore,
            return_before_expiry: self.return_before_expiry.value,
            patron_expiry,
        }
    }
}

/// No hours: loans by the hour, which read the calendar's, come with item `U-03`.
static NO_HOURS: LibraryHours = LibraryHours([None; 7]);

#[cfg(test)]
mod tests {
    use super::*;

    /// The values are those every structure had as its `Default` before the single
    /// resolution: moving the assembly changes no value (ADR 0021, item 1).
    #[test]
    fn the_koha_defaults_are_the_values_the_operations_used() {
        let policy = CirculationPolicy::koha_defaults();
        assert_eq!(policy.checkout().debt, policy.debt());
        assert_eq!(policy.debt().limit.value, Some(Money(500)));
        assert!(policy.debt().all_need_override.value);
        assert_eq!(policy.renewal().fine_limit.value, Some(Money(10_000)));
        assert_eq!(
            policy.hold(HoldPlacer::Patron).max_outstanding,
            Some(Money(500))
        );
        assert_eq!(policy.hold(HoldPlacer::Staff).max_outstanding, None);
        assert_eq!(policy.hold(HoldPlacer::Staff).max_reserves, Some(50));
        assert!(policy.checkin().block_withdrawn);
        assert!(policy.fine().on_return);
        assert!(!policy.suspension().cumulative);
        assert!(!policy.notice().calendar);
        // No row or file sets the values the refusals name yet: each says Koha's default.
        assert_eq!(policy.debt().limit.source, Source::KohaDefault);
        assert_eq!(policy.debt().all_need_override.source, Source::KohaDefault);
        assert_eq!(policy.checkout().lost_item.source, Source::KohaDefault);
        assert_eq!(policy.renewal().fine_limit.source, Source::KohaDefault);
        assert_eq!(policy.renewal().overdues.source, Source::KohaDefault);
    }

    /// A key in the file wins over Koha's default and says so; an absent key gives Koha's
    /// default (ADR 0021, item 5).
    #[test]
    fn a_file_value_wins_over_the_koha_default_and_carries_its_key() {
        let defaults = CirculationPolicy::koha_defaults();
        assert_eq!(
            defaults.renewal_base(),
            Resolved {
                value: RenewalBase::DueDate,
                source: Source::KohaDefault
            }
        );
        assert!(defaults.patrons_suspend_holds().value);
        assert!(defaults.automatic_renewal_notices().value);
        assert_eq!(
            defaults.enrolment_renewal_base().value,
            EnrolmentRenewalBase::Now
        );
        let file = CirculationFile {
            renewal_base: Some(RenewalBase::Now),
            patrons_suspend_holds: Some(false),
            ..CirculationFile::default()
        };
        let policy = CirculationPolicy::resolve(&file, &CirculationRow::EMPTY);
        assert_eq!(
            policy.renewal_base(),
            Resolved {
                value: RenewalBase::Now,
                source: Source::File("[circulation] renewal_base")
            }
        );
        assert_eq!(
            policy.patrons_suspend_holds().source,
            Source::File("[circulation.holds] patrons_suspend")
        );
        // A key set to Koha's own value still comes from the file.
        let same = CirculationPolicy::resolve(
            &CirculationFile {
                record_local_use: Some(false),
                ..CirculationFile::default()
            },
            &CirculationRow::EMPTY,
        );
        assert_eq!(
            same.record_local_use().source,
            Source::File("[circulation] record_local_use")
        );
        assert_eq!(policy.on_site_checkouts(), defaults.on_site_checkouts());
    }

    /// Koha: `Koha::Patron::can_place_holds`, where an empty or zero `maxreserves` is false.
    #[test]
    fn a_total_of_zero_holds_is_no_limit() {
        for (saved, limit) in [(None, Some(50)), (Some(0), None), (Some(3), Some(3))] {
            let row = CirculationRow {
                total_holds_limit: saved,
                ..CirculationRow::EMPTY
            };
            let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
            for placer in [HoldPlacer::Staff, HoldPlacer::Patron] {
                assert_eq!(policy.hold(placer).max_reserves, limit, "{saved:?}");
            }
        }
    }

    #[test]
    fn a_saved_value_wins_over_the_file() {
        let file = CirculationFile {
            renewal_base: Some(RenewalBase::Now),
            on_site_checkouts: Some(true),
            ..CirculationFile::default()
        };
        let row = CirculationRow {
            renewal_base: Some(RenewalBase::DueDate),
            enrolment_renewal_base: Some(EnrolmentRenewalBase::Combination),
            row_version: 7,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&file, &row);
        let saved = Source::Institution { row_version: 7 };
        assert_eq!(
            policy.renewal_base(),
            Resolved {
                value: RenewalBase::DueDate,
                source: saved
            }
        );
        assert_eq!(
            policy.enrolment_renewal_base(),
            Resolved {
                value: EnrolmentRenewalBase::Combination,
                source: saved
            }
        );
        // A column left empty still reads the file.
        assert_eq!(
            policy.on_site_checkouts().source,
            Source::File("[circulation] on_site_checkouts")
        );
    }

    #[test]
    fn the_due_date_takes_return_before_expiry_from_the_registry() {
        let rule = LoanRule {
            issue_length: 14,
            renewal_period: None,
            unit: crate::due_date::LengthUnit::Days,
            days_mode: crate::due_date::DaysMode::Days,
            hard_due_date: None,
        };
        let calendar = Calendar::always_open();
        let context = CirculationPolicy::koha_defaults().due_date(&rule, &calendar, None);
        assert!(!context.return_before_expiry);
        assert_eq!(context.consider_hours, ConsiderLibraryHours::Ignore);
        assert_eq!(*context.hours, LibraryHours::default());
    }

    #[test]
    fn the_institution_row_wins_and_names_its_version() {
        let row = CirculationRow {
            return_before_expiry: Some(true),
            row_version: 4,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        assert_eq!(
            policy.return_before_expiry(),
            Resolved {
                value: true,
                source: Source::Institution { row_version: 4 },
            }
        );
        // An empty column leaves Koha's default, and the other choices keep their sources.
        let empty = CirculationPolicy::resolve(
            &CirculationFile {
                record_local_use: Some(true),
                ..CirculationFile::default()
            },
            &CirculationRow {
                row_version: 4,
                ..CirculationRow::EMPTY
            },
        );
        assert_eq!(
            empty.return_before_expiry(),
            Resolved {
                value: false,
                source: Source::KohaDefault,
            }
        );
        assert_eq!(
            empty.record_local_use().source,
            Source::File("[circulation] record_local_use")
        );
    }

    /// The choice decides (ADR 0021, item 6): its two values give two due dates for a
    /// patron whose enrolment ends before the loan would.
    ///
    /// Koha: `C4::Circulation::CalcDateDue`, `ReturnBeforeExpiry`.
    #[test]
    fn return_before_expiry_stops_the_due_date_at_the_enrolment_end() {
        let rule = LoanRule {
            issue_length: 14,
            renewal_period: None,
            unit: crate::due_date::LengthUnit::Days,
            days_mode: crate::due_date::DaysMode::Days,
            hard_due_date: None,
        };
        let calendar = Calendar::always_open();
        let start: jiff::Zoned = "2026-03-02T10:00:00[America/Sao_Paulo]".parse().unwrap();
        let expiry = jiff::civil::date(2026, 3, 9);
        let due = |saved: Option<bool>| {
            let row = CirculationRow {
                return_before_expiry: saved,
                row_version: 2,
                ..CirculationRow::EMPTY
            };
            let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
            crate::due_date::calc_date_due(
                &start,
                false,
                &policy.due_date(&rule, &calendar, Some(expiry)),
            )
            .unwrap()
        };
        assert_eq!(due(None).date(), jiff::civil::date(2026, 3, 16));
        assert_eq!(due(Some(false)).date(), jiff::civil::date(2026, 3, 16));
        assert_eq!(due(Some(true)).date(), expiry);
    }

    /// The debt limit for holds placed by patrons and the fine cap decide (W1-8b): no
    /// limit, an amount, and Koha's default when nothing is saved. The staff desk never
    /// looks at the debt of a hold.
    #[test]
    fn the_debt_choices_reach_the_settings_the_operations_read() {
        let defaults = CirculationPolicy::koha_defaults();
        assert_eq!(
            defaults.hold_debt_limit(),
            Resolved {
                value: MoneyLimit::Above(Money(500)),
                source: Source::KohaDefault,
            }
        );
        assert_eq!(defaults.overdue_fine_cap().value, MoneyLimit::NoLimit);
        let row = CirculationRow {
            hold_debt_limit: Some(MoneyLimit::NoLimit),
            overdue_fine_cap: Some(MoneyLimit::Above(Money(2_000))),
            row_version: 7,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        assert_eq!(policy.hold(HoldPlacer::Patron).max_outstanding, None);
        assert_eq!(policy.hold(HoldPlacer::Staff).max_outstanding, None);
        assert_eq!(policy.debt().max_fine, Some(Money(2_000)));
        assert_eq!(policy.checkout().debt.max_fine, Some(Money(2_000)));
        assert_eq!(
            policy.overdue_fine_cap().source,
            Source::Institution { row_version: 7 }
        );
        let limited = CirculationPolicy::resolve(
            &CirculationFile::default(),
            &CirculationRow {
                hold_debt_limit: Some(MoneyLimit::Above(Money(1))),
                ..CirculationRow::EMPTY
            },
        );
        assert_eq!(
            limited.hold(HoldPlacer::Patron).max_outstanding,
            Some(Money(1))
        );
        assert_eq!(MoneyLimit::from_cents(Some(0)), MoneyLimit::Above(Money(0)));
        assert_eq!(MoneyLimit::from_cents(None), MoneyLimit::NoLimit);
    }

    #[test]
    fn the_checkout_and_renewal_limits_reach_their_checks_with_their_source() {
        let defaults = CirculationPolicy::koha_defaults();
        assert_eq!(
            defaults.checkout_debt_limit().value,
            MoneyLimit::Above(Money(500))
        );
        assert_eq!(
            defaults.renewal_debt_limit().value,
            MoneyLimit::Above(Money(10_000))
        );
        let row = CirculationRow {
            checkout_debt_limit: Some(MoneyLimit::Above(Money(0))),
            renewal_debt_limit: Some(MoneyLimit::NoLimit),
            row_version: 4,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let saved = Source::Institution { row_version: 4 };
        assert_eq!(
            policy.checkout().debt.limit,
            Resolved {
                value: Some(Money(0)),
                source: saved,
            }
        );
        assert_eq!(
            policy.renewal().fine_limit,
            Resolved {
                value: None,
                source: saved,
            }
        );
    }
}

#[cfg(test)]
#[path = "policy_oracle.rs"]
mod oracle;

#[cfg(test)]
#[path = "policy_debt_oracle.rs"]
mod debt_oracle;

#[cfg(test)]
#[path = "policy_holds_oracle.rs"]
mod holds_oracle;

#[cfg(test)]
#[path = "policy_checkout_blocks_oracle.rs"]
mod checkout_blocks_oracle;

#[cfg(test)]
#[path = "policy_checkin_blocks_oracle.rs"]
mod checkin_blocks_oracle;

#[cfg(test)]
#[path = "policy_auto_return_oracle.rs"]
mod auto_return_oracle;

#[cfg(test)]
#[path = "policy_several_copies_oracle.rs"]
mod several_copies_oracle;

#[cfg(test)]
#[path = "policy_hold_subjects_oracle.rs"]
mod hold_subjects_oracle;

#[cfg(test)]
#[path = "policy_shelf_pickup_oracle.rs"]
mod shelf_pickup_oracle;

#[cfg(test)]
#[path = "policy_hold_closed_days_oracle.rs"]
mod hold_closed_days_oracle;

#[cfg(test)]
#[path = "policy_patron_blocks_oracle.rs"]
mod patron_blocks_oracle;

#[cfg(test)]
#[path = "policy_desk_blocks_oracle.rs"]
mod desk_blocks_oracle;

#[cfg(test)]
#[path = "policy_overdue_oracle.rs"]
mod overdue_oracle;

#[cfg(test)]
#[path = "policy_fines_oracle.rs"]
mod fines_oracle;

#[cfg(test)]
#[path = "policy_suspensions_oracle.rs"]
mod suspensions_oracle;

#[cfg(test)]
#[path = "policy_notices_oracle.rs"]
mod notices_oracle;

#[cfg(test)]
#[path = "policy_automatic_by_hand_oracle.rs"]
mod automatic_by_hand_oracle;

#[cfg(test)]
#[path = "policy_expired_patron_oracle.rs"]
mod expired_patron_oracle;

#[cfg(test)]
#[path = "policy_overdue_ends_oracle.rs"]
mod overdue_ends_oracle;

#[cfg(test)]
#[path = "policy_other_copies_oracle.rs"]
mod other_copies_oracle;

#[cfg(test)]
#[path = "policy_withdrawal_oracle.rs"]
mod withdrawal_oracle;
