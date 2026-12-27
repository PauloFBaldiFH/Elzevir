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

use elzevir_data::policy_choice::ChoiceKey;
use jiff::civil::Date;

use self::groups::{
    AccountMessageChoices, EventNoticeChoices, HighHoldsChoices, LostItemChoices, PullLossChoices,
    ReturnClaimChoices, SettledLossChoices,
};
use crate::account::DebtSettings;
use crate::audience::YoungerThanAudience;
use crate::barcode_filter::BarcodeFilter;
use crate::calendar::Calendar;
use crate::catalog::Money;
use crate::category_move::{CategoryMove, OnCategoryChange};
use crate::checkin::CheckinSettings;
use crate::checkout::{
    CheckoutSettings, LostItemCheckout, OverduesBlockCheckout, TerminalHeldItems,
};
use crate::circulation::RenewalBase;
use crate::due_date::{ConsiderLibraryHours, DueDateContext, LibraryHours, LoanRule};
use crate::expired_patron::{ExpiredPatronBlocks, OwnAction};
use crate::fine::{FineSettings, FinesCalendar};
use crate::guarantor::SharedFields;
use crate::high_holds::{HighHoldsControl, HighHoldsSettings, IgnoredStatuses};
use crate::hold::{HoldPickup, HoldSettings, TerminalCancellation};
use crate::hold_days::{HoldDaysRules, RequiredHoldDays, counted_until};
use crate::hold_end::{DefaultHoldEnd, HoldEndUnit};
use crate::hold_fee::{HoldFeeMoment, TitleHoldFee};
use crate::hold_pickup::MovableStatuses;
use crate::hold_queue::HoldsPerItem;
use crate::holds_to_pull::{PullBy, PullLoss};
use crate::kept_for::KeptFor;
use crate::loan_counts::LoanCountFields;
use crate::lost_item::LostSettings;
use crate::notice::{OverdueNoticeOf, OverdueRestrictionEnd};
use crate::notice_email::NoticeEmail;
use crate::patron::{AgeLimit, CardLength, EnrolmentRenewalBase};
use crate::patron_activity::Activities;
use crate::patron_form::{FormFields, PatronForm};
use crate::policy_consent::PolicyConsent;
use crate::previous_loan::AskPreviousLoan;
use crate::receipt_number::{NumberedCredits, ReceiptNumbering};
use crate::renewal::{
    NoRenewalBeforePrecision, OverduesBlockRenewing, ReasonsBehind, RenewalExceptions,
    RenewalSettings,
};
use crate::return_claim::ClaimCharge;
use crate::rule_branch::{
    HoldRules, ItemBranch, LoanBranches, LoanRules, RenewalCounted, ReturnAt, ReturnRules,
};
use crate::service_idle::ServiceIdle;
use crate::suspension::{SuspensionSettings, SuspensionsCalendar};
use crate::withdrawal::WithdrawalBlocks;

#[path = "policy_exceptions.rs"]
mod exceptions;
#[path = "policy_koha_defaults.rs"]
mod koha_defaults;
#[path = "policy_pull.rs"]
mod pull;
pub use exceptions::{LevelException, LevelValue, PolicyLevel};
use koha_defaults::{
    default_kept, default_service_idle, koha_barcode_filter, koha_default_pickup,
    koha_expired_patron_blocks, koha_fines_calendar, koha_high_holds_control, koha_hold_end_unit,
    koha_hold_fee_mode, koha_ignored_statuses, koha_loan_count_fields, koha_lost_item, koha_money,
    koha_movable_statuses, koha_numbered_credits, koha_on_category_change,
    koha_overdue_restriction_end, koha_overdues, koha_overdues_at_checkout, koha_patron_activity,
    koha_receipt_numbering, koha_required_hold_days, koha_suspensions_calendar,
    koha_title_hold_fee, koha_withdrawal_blocks,
};
pub(crate) use koha_defaults::{koha_boolean, koha_whole_number};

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
    /// The institution's exception for a branch or a patron category.
    Exception {
        /// The branch or the category it is for.
        level: PolicyLevel,
        /// The version of the row that saved it.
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
    /// `circulation.desk_blocks.allow_renewal_limit_override` (Koha:
    /// `AllowRenewalLimitOverride`).
    pub allow_renewal_limit_override: Option<bool>,
    /// `circulation.desk_blocks.allow_renewal_debt_override` (Koha:
    /// `AllowFineOverrideRenewing`).
    pub allow_renewal_debt_override: Option<bool>,
    /// `circulation.desk_blocks.allow_renewal_on_hold_override` (Koha:
    /// `AllowRenewalOnHoldOverride`).
    pub allow_renewal_on_hold_override: Option<bool>,
    /// `circulation.desk_blocks.renewal_exception_passes_rest`; Koha has no such preference.
    pub renewal_exception_passes_rest: Option<bool>,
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
    /// `circulation.holds.patrons_choose_pickup` (Koha: `OPACAllowUserToChooseBranch`).
    pub patrons_choose_pickup: Option<bool>,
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
    /// `circulation.closed_days.rental_skips_closed_days` (Koha: no Koha preference: `itemtypes.rentalcharge_daily_calendar` and `rentalcharge_hourly_calendar`).
    pub rental_skips_closed_days: Option<bool>,
    /// `circulation.debt.confirm_rental_fee` (Koha: `RentalFeesCheckoutConfirmation`).
    pub confirm_rental_fee: Option<bool>,
    /// `circulation.debt.list_asks_debt_once` (Koha: `IssuingInProcess`).
    pub list_asks_debt_once: Option<bool>,
    /// `circulation.holds.title_hold_fee` (Koha: `TitleHoldFeeStrategy`).
    pub title_hold_fee: Option<TitleHoldFee>,
    /// `circulation.loans.on_site_counts_in_limit` (Koha: `ConsiderOnSiteCheckoutsAsNormalCheckouts`).
    pub on_site_counts_in_limit: Option<bool>,
    /// `circulation.loans.switch_on_site` (Koha: `SwitchOnSiteCheckouts`).
    pub switch_on_site: Option<bool>,
    /// `circulation.loans.on_site_when_blocked` (Koha: `OnSiteCheckoutsForce`).
    pub on_site_when_blocked: Option<bool>,
    /// `circulation.loans.keep_on_site` (Koha: `OnSiteCheckoutAutoCheck`).
    pub keep_on_site: Option<bool>,
    /// `circulation.branches.loan_rules_of` (Koha: `CircControl`).
    pub loan_rules_of: Option<LoanRules>,
    /// `circulation.branches.item_branch` (Koha: `HomeOrHoldingBranch`).
    pub item_branch: Option<ItemBranch>,
    /// `circulation.branches.hold_rules_of` (Koha: `ReservesControlBranch`).
    pub hold_rules_of: Option<HoldRules>,
    /// `circulation.branches.hold_other_branches` (Koha: `canreservefromotherbranches`).
    pub hold_other_branches: Option<bool>,
    /// `circulation.holds.pull_by`.
    pub pull_by: Option<PullBy>,
    /// `circulation.branches.overdue_notice_of` (Koha: `OverdueNoticeFrom`).
    pub overdue_notice_of: Option<OverdueNoticeOf>,
    /// `circulation.transfers.late_after_days` (Koha: `TransfersMaxDaysWarning`).
    pub transfer_late_after_days: Option<u32>,
    /// `circulation.holds.pull_shuffled` (Koha: `RandomizeHoldsQueueWeight`).
    pub pull_shuffled: Option<bool>,
    /// `circulation.holds.pull_skips_closed` (Koha: `HoldsQueueSkipClosed`).
    pub pull_skips_closed: Option<bool>,
    /// `circulation.branches.return_rules_of` (Koha: `CircControlReturnsBranch`).
    pub return_rules_of: Option<ReturnRules>,
    /// `circulation.branches.return_at` (Koha: `AllowReturnToBranch`).
    pub return_at: Option<ReturnAt>,
    /// `circulation.branches.send_back_at_once` (Koha: `AutomaticItemReturn`).
    pub send_back_at_once: Option<bool>,
    /// `circulation.branches.loss_rules_of` (Koha: `LostChargesControl`).
    pub loss_rules_of: Option<LoanRules>,
    /// `circulation.branches.refund_rules_of` (Koha: `RefundLostOnReturnControl`).
    pub refund_rules_of: Option<ReturnRules>,
    /// `circulation.branches.opac_renewals_for` (Koha: `OpacRenewalBranch`).
    pub opac_renewals_for: Option<RenewalCounted>,
    /// `circulation.branches.api_renewals_for` (Koha: `RESTAPIRenewalBranch`).
    pub api_renewals_for: Option<RenewalCounted>,
    /// `circulation.holds.several_items` (Koha: `DisplayMultiItemHolds`).
    pub several_items: Option<bool>,
    /// `circulation.holds.holds_per_item` (Koha: `HoldRatioDefault`).
    pub holds_per_item: Option<u32>,
    /// `circulation.offline.offline_oldest_days`, which Koha does not have.
    pub offline_oldest_days: Option<u32>,
    /// `circulation.courses.course_end_notice_days`, which Koha does not have.
    pub course_end_notice_days: Option<u32>,
    /// `circulation.offline.offline_payments`, which Koha does not have.
    pub offline_payments: Option<bool>,
    /// `circulation.cash.difference_closed_alone`, which Koha does not have.
    pub difference_closed_alone: Option<MoneyLimit>,
    /// `circulation.cash.require_cash_session` (Koha: `RequireCashRegister`).
    pub require_cash_session: Option<bool>,
    /// `circulation.debt.receipt_numbering` (Koha: `AutoCreditNumber`).
    pub receipt_numbering: Option<ReceiptNumbering>,
    /// `circulation.debt.numbered_credits` (Koha: a mark on each credit type).
    pub numbered_credits: Option<NumberedCredits>,
    /// `circulation.debt.open_receipt_after_payment` (Koha: `FinePaymentAutoPopup`).
    pub open_receipt_after_payment: Option<bool>,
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
    /// `circulation.desk_blocks.ask_previous_loan` (Koha: `CheckPrevCheckout`).
    pub ask_previous_loan: Option<AskPreviousLoan>,
    /// `circulation.desk_blocks.previous_loan_days` (Koha: `CheckPrevCheckoutDelay`).
    pub previous_loan_days: Option<u32>,
    /// `circulation.desk_blocks.younger_than_audience` (Koha: `AgeRestrictionMarker` and
    /// `AgeRestrictionOverride`).
    pub younger_than_audience: Option<YoungerThanAudience>,
    /// `circulation.terminals.terminal_lends_held_items` (Koha: `AllowItemsOnHoldCheckoutSIP`).
    pub terminal_lends_held_items: Option<TerminalHeldItems>,
    /// `circulation.terminals.terminal_lends_lent_items` (Koha: `AllowItemsOnLoanCheckoutSIP`).
    pub terminal_lends_lent_items: Option<bool>,
    /// `circulation.terminals.terminal_asks_to_cancel` (Koha: `HoldCancellationRequestSIP`).
    pub terminal_asks_to_cancel: Option<TerminalCancellation>,
    /// `circulation.terminals.terminal_tells_messages` (Koha: `SIP2AddOpacMessagesToScreenMessage`).
    pub terminal_tells_messages: Option<bool>,
    /// `circulation.terminals.terminal_tells_location` (Koha: `UseLocationAsAQInSIP`).
    pub terminal_tells_location: Option<bool>,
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
    /// `circulation.holds.any_edition` (none in Koha).
    pub any_edition: Option<bool>,
    /// `circulation.holds.any_edition_fee_each` (none in Koha).
    pub any_edition_fee_each: Option<bool>,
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
    /// `circulation.enrolment.copy_to_guarantors` (Koha: `RedirectGuaranteeEmail`).
    pub copy_to_guarantors: Option<bool>,
    /// `circulation.holds.tell_waiting_holds_at_checkin` (Koha: `WaitingNotifyAtCheckin`).
    pub tell_waiting_holds_at_checkin: Option<bool>,
    /// `circulation.loans.tell_debt_at_checkin` (Koha: `FineNotifyAtCheckin`).
    pub tell_debt_at_checkin: Option<bool>,
    /// `circulation.loans.confirm_parts` (Koha: `CircConfirmItemParts`).
    pub confirm_parts: Option<bool>,
    /// `circulation.enrolment.fee_on_category_change` (Koha: `FeeOnChangePatronCategory`).
    pub fee_on_category_change: Option<bool>,
    /// `circulation.enrolment.category_change_by_age` (Koha: the job
    /// `misc/cronjobs/update_patrons_category.pl`).
    pub category_change_by_age: Option<bool>,
    /// `circulation.privacy.policy_consent` (Koha: `PrivacyPolicyConsent`).
    pub policy_consent: Option<PolicyConsent>,
    /// `circulation.privacy.kept_patron_reports`.
    pub kept_patron_reports: Option<KeptFor>,
    /// `circulation.privacy.kept_reports` (Koha: `cleanup_database.pl --reports`).
    pub kept_reports: Option<KeptFor>,
    /// `circulation.privacy.unsubscribe_reflection_days` (Koha:
    /// `UnsubscribeReflectionDelay`).
    pub unsubscribe_reflection_days: Option<u32>,
    /// `circulation.privacy.last_borrowers` (Koha: `StoreLastBorrower`).
    pub last_borrowers: Option<u32>,
    /// `circulation.privacy.last_borrowers_days` (Koha: `AnonymizeLastBorrower`,
    /// `AnonymizeLastBorrowerDays`).
    pub last_borrowers_days: Option<u32>,
    /// `circulation.privacy.patron_activity` (Koha: `TrackLastPatronActivityTriggers`).
    pub patron_activity: Option<Activities>,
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
    /// `circulation.return_claims.claim_returned_term_days`, which Koha does not have.
    pub claim_returned_term_days: Option<u32>,
    /// `circulation.return_claims.claim_returned_warning_threshold` (Koha:
    /// `ClaimReturnedWarningThreshold`).
    pub claim_returned_warning_threshold: Option<u32>,
    /// `circulation.return_claims.clean_up_return_claims_days` (Koha:
    /// `CleanUpDatabaseReturnClaims`).
    pub clean_up_return_claims_days: Option<u32>,
    /// `circulation.lost_items.update_item_lost_status_when_paid` (Koha:
    /// `UpdateItemLostStatusWhenPaid`).
    pub update_item_lost_status_when_paid: Option<u32>,
    /// `circulation.lost_items.update_item_lost_status_when_writeoff` (Koha:
    /// `UpdateItemLostStatusWhenWriteoff`).
    pub update_item_lost_status_when_writeoff: Option<u32>,
    /// `circulation.holds.can_mark_holds_to_pull_as_lost` (Koha:
    /// `CanMarkHoldsToPullAsLost`).
    pub can_mark_holds_to_pull_as_lost: Option<PullLoss>,
    /// `circulation.holds.update_item_when_lost_from_hold_list` (Koha: `itemlost` in
    /// `UpdateItemWhenLostFromHoldList`).
    pub update_item_when_lost_from_hold_list: Option<u32>,
    /// `circulation.discharges.use_discharge` (Koha: `useDischarge`).
    pub use_discharge: Option<bool>,
    /// `circulation.discharges.discharge_on_date_at_once`.
    pub discharge_on_date_at_once: Option<bool>,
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
        allow_renewal_limit_override: None,
        allow_renewal_debt_override: None,
        allow_renewal_on_hold_override: None,
        renewal_exception_passes_rest: None,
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
        patrons_choose_pickup: None,
        terminal_holds_wait: None,
        pass_expired_hold_on: None,
        print_slip_when_set_aside: None,
        several_titles: None,
        hold_fee_mode: None,
        rental_skips_closed_days: None,
        confirm_rental_fee: None,
        list_asks_debt_once: None,
        title_hold_fee: None,
        on_site_counts_in_limit: None,
        switch_on_site: None,
        on_site_when_blocked: None,
        keep_on_site: None,
        loan_rules_of: None,
        item_branch: None,
        hold_rules_of: None,
        hold_other_branches: None,
        pull_by: None,
        overdue_notice_of: None,
        transfer_late_after_days: None,
        pull_shuffled: None,
        pull_skips_closed: None,
        return_rules_of: None,
        return_at: None,
        send_back_at_once: None,
        loss_rules_of: None,
        refund_rules_of: None,
        opac_renewals_for: None,
        api_renewals_for: None,
        several_items: None,
        holds_per_item: None,
        offline_oldest_days: None,
        course_end_notice_days: None,
        offline_payments: None,
        difference_closed_alone: None,
        require_cash_session: None,
        receipt_numbering: None,
        numbered_credits: None,
        open_receipt_after_payment: None,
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
        younger_than_audience: None,
        ask_previous_loan: None,
        previous_loan_days: None,
        terminal_lends_held_items: None,
        terminal_lends_lent_items: None,
        terminal_asks_to_cancel: None,
        terminal_tells_messages: None,
        terminal_tells_location: None,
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
        any_edition: None,
        any_edition_fee_each: None,
        patron_age_restriction: None,
        patron_self_registration_age_restriction: None,
        show_patron_first_name: None,
        notice_email: None,
        copy_to_guarantors: None,
        tell_waiting_holds_at_checkin: None,
        tell_debt_at_checkin: None,
        confirm_parts: None,
        fee_on_category_change: None,
        category_change_by_age: None,
        policy_consent: None,
        kept_patron_reports: None,
        kept_reports: None,
        unsubscribe_reflection_days: None,
        last_borrowers: None,
        last_borrowers_days: None,
        patron_activity: None,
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
        claim_returned_term_days: None,
        claim_returned_warning_threshold: None,
        clean_up_return_claims_days: None,
        update_item_lost_status_when_paid: None,
        update_item_lost_status_when_writeoff: None,
        can_mark_holds_to_pull_as_lost: None,
        update_item_when_lost_from_hold_list: None,
        use_discharge: None,
        discharge_on_date_at_once: None,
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
    allow_renewal_limit_override: Resolved<bool>,
    allow_renewal_debt_override: Resolved<bool>,
    allow_renewal_on_hold_override: Resolved<bool>,
    renewal_exception_passes_rest: Resolved<bool>,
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
    patrons_choose_pickup: Resolved<bool>,
    terminal_holds_wait: Resolved<bool>,
    pass_expired_hold_on: Resolved<bool>,
    print_slip_when_set_aside: Resolved<bool>,
    several_titles: Resolved<bool>,
    hold_fee_mode: Resolved<HoldFeeMoment>,
    rental_skips_closed_days: Resolved<bool>,
    confirm_rental_fee: Resolved<bool>,
    list_asks_debt_once: Resolved<bool>,
    title_hold_fee: Resolved<TitleHoldFee>,
    on_site_counts_in_limit: Resolved<bool>,
    switch_on_site: Resolved<bool>,
    on_site_when_blocked: Resolved<bool>,
    keep_on_site: Resolved<bool>,
    loan_rules_of: Resolved<LoanRules>,
    item_branch: Resolved<ItemBranch>,
    hold_rules_of: Resolved<HoldRules>,
    hold_other_branches: Resolved<bool>,
    pull_by: Resolved<PullBy>,
    overdue_notice_of: Resolved<OverdueNoticeOf>,
    transfer_late_after_days: Resolved<u32>,
    pull_shuffled: Resolved<bool>,
    pull_skips_closed: Resolved<bool>,
    return_rules_of: Resolved<ReturnRules>,
    return_at: Resolved<ReturnAt>,
    send_back_at_once: Resolved<bool>,
    loss_rules_of: Resolved<LoanRules>,
    refund_rules_of: Resolved<ReturnRules>,
    opac_renewals_for: Resolved<RenewalCounted>,
    api_renewals_for: Resolved<RenewalCounted>,
    several_items: Resolved<bool>,
    holds_per_item: Resolved<u32>,
    offline_oldest_days: Resolved<u32>,
    course_end_notice_days: Resolved<u32>,
    offline_payments: Resolved<bool>,
    difference_closed_alone: Resolved<MoneyLimit>,
    require_cash_session: Resolved<bool>,
    pub(crate) receipt_numbering: Resolved<ReceiptNumbering>,
    pub(crate) numbered_credits: Resolved<NumberedCredits>,
    pub(crate) open_receipt_after_payment: Resolved<bool>,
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
    younger_than_audience: Resolved<YoungerThanAudience>,
    ask_previous_loan: Resolved<AskPreviousLoan>,
    previous_loan_days: Resolved<u32>,
    terminal_lends_held_items: Resolved<TerminalHeldItems>,
    terminal_lends_lent_items: Resolved<bool>,
    terminal_asks_to_cancel: Resolved<TerminalCancellation>,
    terminal_tells_messages: Resolved<bool>,
    terminal_tells_location: Resolved<bool>,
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
    any_edition: Resolved<bool>,
    any_edition_fee_each: Resolved<bool>,
    patron_age_restriction: Resolved<u32>,
    patron_self_registration_age_restriction: Resolved<u32>,
    show_patron_first_name: Resolved<bool>,
    notice_email: Resolved<NoticeEmail>,
    copy_to_guarantors: Resolved<bool>,
    tell_waiting_holds_at_checkin: Resolved<bool>,
    tell_debt_at_checkin: Resolved<bool>,
    confirm_parts: Resolved<bool>,
    fee_on_category_change: Resolved<bool>,
    category_change_by_age: Resolved<bool>,
    policy_consent: Resolved<PolicyConsent>,
    kept_patron_reports: Resolved<KeptFor>,
    kept_reports: Resolved<KeptFor>,
    unsubscribe_reflection_days: Resolved<u32>,
    last_borrowers: Resolved<u32>,
    last_borrowers_days: Resolved<u32>,
    patron_activity: Resolved<Activities>,
    change_staff_password: Resolved<bool>,
    loan_count_fields: Resolved<LoanCountFields>,
    return_claims: ReturnClaimChoices,
    settled_loss: SettledLossChoices,
    pull_loss: PullLossChoices,
    use_discharge: Resolved<bool>,
    discharge_on_date_at_once: Resolved<bool>,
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
            allow_renewal_limit_override: saved_or_koha(
                row.saved(row.allow_renewal_limit_override),
                koha_boolean(ChoiceKey::AllowRenewalLimitOverride),
            ),
            allow_renewal_debt_override: saved_or_koha(
                row.saved(row.allow_renewal_debt_override),
                koha_boolean(ChoiceKey::AllowRenewalDebtOverride),
            ),
            allow_renewal_on_hold_override: saved_or_koha(
                row.saved(row.allow_renewal_on_hold_override),
                koha_boolean(ChoiceKey::AllowRenewalOnHoldOverride),
            ),
            renewal_exception_passes_rest: saved_or_koha(
                row.saved(row.renewal_exception_passes_rest),
                koha_boolean(ChoiceKey::RenewalExceptionPassesRest),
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
            younger_than_audience: saved_or_koha(
                row.saved(row.younger_than_audience),
                YoungerThanAudience::koha_default(),
            ),
            ask_previous_loan: saved_or_koha(
                row.saved(row.ask_previous_loan),
                AskPreviousLoan::koha_default(),
            ),
            previous_loan_days: saved_or_koha(
                row.saved(row.previous_loan_days),
                koha_whole_number(ChoiceKey::PreviousLoanDays),
            ),
            terminal_lends_held_items: saved_or_koha(
                row.saved(row.terminal_lends_held_items),
                TerminalHeldItems::koha_default(),
            ),
            terminal_lends_lent_items: saved_or_koha(
                row.saved(row.terminal_lends_lent_items),
                koha_boolean(ChoiceKey::TerminalLendsLentItems),
            ),
            terminal_asks_to_cancel: saved_or_koha(
                row.saved(row.terminal_asks_to_cancel),
                TerminalCancellation::koha_default(),
            ),
            terminal_tells_messages: saved_or_koha(
                row.saved(row.terminal_tells_messages),
                koha_boolean(ChoiceKey::TerminalTellsMessages),
            ),
            terminal_tells_location: saved_or_koha(
                row.saved(row.terminal_tells_location),
                koha_boolean(ChoiceKey::TerminalTellsLocation),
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
            patrons_choose_pickup: saved_or_koha(
                row.saved(row.patrons_choose_pickup),
                koha_boolean(ChoiceKey::PatronsChoosePickup),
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
            rental_skips_closed_days: saved_or_koha(
                row.saved(row.rental_skips_closed_days),
                koha_boolean(ChoiceKey::RentalSkipsClosedDays),
            ),
            confirm_rental_fee: saved_or_koha(
                row.saved(row.confirm_rental_fee),
                koha_boolean(ChoiceKey::ConfirmRentalFee),
            ),
            list_asks_debt_once: saved_or_koha(
                row.saved(row.list_asks_debt_once),
                koha_boolean(ChoiceKey::ListAsksDebtOnce),
            ),
            title_hold_fee: saved_or_koha(row.saved(row.title_hold_fee), koha_title_hold_fee()),
            on_site_counts_in_limit: saved_or_koha(
                row.saved(row.on_site_counts_in_limit),
                koha_boolean(ChoiceKey::OnSiteCountsInLimit),
            ),
            switch_on_site: saved_or_koha(
                row.saved(row.switch_on_site),
                koha_boolean(ChoiceKey::SwitchOnSite),
            ),
            on_site_when_blocked: saved_or_koha(
                row.saved(row.on_site_when_blocked),
                koha_boolean(ChoiceKey::OnSiteWhenBlocked),
            ),
            keep_on_site: saved_or_koha(
                row.saved(row.keep_on_site),
                koha_boolean(ChoiceKey::KeepOnSite),
            ),
            loan_rules_of: saved_or_koha(row.saved(row.loan_rules_of), LoanRules::Item),
            item_branch: saved_or_koha(row.saved(row.item_branch), ItemBranch::Holding),
            hold_rules_of: saved_or_koha(row.saved(row.hold_rules_of), HoldRules::Patron),
            pull_by: saved_or_koha(row.saved(row.pull_by), PullBy::EveryBranch),
            overdue_notice_of: saved_or_koha(
                row.saved(row.overdue_notice_of),
                OverdueNoticeOf::Loan,
            ),
            transfer_late_after_days: saved_or_koha(
                row.saved(row.transfer_late_after_days),
                koha_whole_number(ChoiceKey::LateAfterDays),
            ),
            pull_shuffled: saved_or_koha(
                row.saved(row.pull_shuffled),
                koha_boolean(ChoiceKey::PullShuffled),
            ),
            pull_skips_closed: saved_or_koha(
                row.saved(row.pull_skips_closed),
                koha_boolean(ChoiceKey::PullSkipsClosed),
            ),
            hold_other_branches: saved_or_koha(
                row.saved(row.hold_other_branches),
                koha_boolean(ChoiceKey::HoldOtherBranches),
            ),
            return_rules_of: saved_or_koha(row.saved(row.return_rules_of), ReturnRules::ItemHome),
            return_at: saved_or_koha(row.saved(row.return_at), ReturnAt::Anywhere),
            send_back_at_once: saved_or_koha(
                row.saved(row.send_back_at_once),
                koha_boolean(ChoiceKey::SendBackAtOnce),
            ),
            loss_rules_of: saved_or_koha(row.saved(row.loss_rules_of), LoanRules::Item),
            refund_rules_of: saved_or_koha(row.saved(row.refund_rules_of), ReturnRules::Desk),
            opac_renewals_for: saved_or_koha(
                row.saved(row.opac_renewals_for),
                RenewalCounted::Loan,
            ),
            api_renewals_for: saved_or_koha(
                row.saved(row.api_renewals_for),
                RenewalCounted::Account,
            ),
            several_items: saved_or_koha(
                row.saved(row.several_items),
                koha_boolean(ChoiceKey::SeveralItems),
            ),
            holds_per_item: saved_or_koha(
                row.saved(row.holds_per_item),
                koha_whole_number(ChoiceKey::HoldsPerItem),
            ),
            course_end_notice_days: saved_or_koha(
                row.saved(row.course_end_notice_days),
                koha_whole_number(ChoiceKey::CourseEndNoticeDays),
            ),
            offline_oldest_days: saved_or_koha(
                row.saved(row.offline_oldest_days),
                koha_whole_number(ChoiceKey::OfflineOldestDays),
            ),
            offline_payments: saved_or_koha(
                row.saved(row.offline_payments),
                koha_boolean(ChoiceKey::OfflinePayments),
            ),
            difference_closed_alone: saved_or_koha(
                row.saved(row.difference_closed_alone),
                koha_money(ChoiceKey::DifferenceClosedAlone),
            ),
            require_cash_session: saved_or_koha(
                row.saved(row.require_cash_session),
                koha_boolean(ChoiceKey::RequireCashSession),
            ),
            receipt_numbering: saved_or_koha(
                row.saved(row.receipt_numbering),
                koha_receipt_numbering(),
            ),
            numbered_credits: saved_or_koha(
                row.saved(row.numbered_credits),
                koha_numbered_credits(),
            ),
            open_receipt_after_payment: saved_or_koha(
                row.saved(row.open_receipt_after_payment),
                koha_boolean(ChoiceKey::OpenReceiptAfterPayment),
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
            settled_loss: SettledLossChoices::resolve(row),
            pull_loss: PullLossChoices::resolve(row),
            use_discharge: saved_or_koha(
                row.saved(row.use_discharge),
                koha_boolean(ChoiceKey::UseDischarge),
            ),
            discharge_on_date_at_once: saved_or_koha(
                row.saved(row.discharge_on_date_at_once),
                koha_boolean(ChoiceKey::DischargeOnDateAtOnce),
            ),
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
            any_edition: saved_or_koha(
                row.saved(row.any_edition),
                koha_boolean(ChoiceKey::AnyEdition),
            ),
            any_edition_fee_each: saved_or_koha(
                row.saved(row.any_edition_fee_each),
                koha_boolean(ChoiceKey::AnyEditionFeeEach),
            ),
            // Koha installs the preference empty: disabled.
            policy_consent: saved_or_koha(row.saved(row.policy_consent), PolicyConsent::NotAsked),
            kept_patron_reports: saved_or_koha(
                row.saved(row.kept_patron_reports),
                default_kept(ChoiceKey::KeptPatronReports),
            ),
            kept_reports: saved_or_koha(
                row.saved(row.kept_reports),
                default_kept(ChoiceKey::KeptReports),
            ),
            unsubscribe_reflection_days: saved_or_koha(
                row.saved(row.unsubscribe_reflection_days),
                koha_whole_number(ChoiceKey::UnsubscribeReflectionDays),
            ),
            last_borrowers: saved_or_koha(
                row.saved(row.last_borrowers),
                koha_whole_number(ChoiceKey::LastBorrowers),
            ),
            last_borrowers_days: saved_or_koha(
                row.saved(row.last_borrowers_days),
                koha_whole_number(ChoiceKey::LastBorrowersDays),
            ),
            patron_activity: saved_or_koha(row.saved(row.patron_activity), koha_patron_activity()),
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
            copy_to_guarantors: saved_or_koha(
                row.saved(row.copy_to_guarantors),
                koha_boolean(ChoiceKey::CopyToGuarantors),
            ),
            tell_waiting_holds_at_checkin: saved_or_koha(
                row.saved(row.tell_waiting_holds_at_checkin),
                koha_boolean(ChoiceKey::TellWaitingHoldsAtCheckin),
            ),
            tell_debt_at_checkin: saved_or_koha(
                row.saved(row.tell_debt_at_checkin),
                koha_boolean(ChoiceKey::TellDebtAtCheckin),
            ),
            confirm_parts: saved_or_koha(
                row.saved(row.confirm_parts),
                koha_boolean(ChoiceKey::ConfirmParts),
            ),
            fee_on_category_change: saved_or_koha(
                row.saved(row.fee_on_category_change),
                koha_boolean(ChoiceKey::FeeOnCategoryChange),
            ),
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

    /// Whether the e-mail notices of a patron also go to their guarantors who are patrons
    /// (docs/specs/circulation/guarantors.md, item 21).
    #[must_use]
    pub const fn copy_to_guarantors(&self) -> Resolved<bool> {
        self.copy_to_guarantors
    }

    /// Whether a return tells the desk that the patron who had the Item has holds waiting there
    /// (docs/specs/circulation/check-in.md, item 33).
    #[must_use]
    pub const fn tell_waiting_holds_at_checkin(&self) -> Resolved<bool> {
        self.tell_waiting_holds_at_checkin
    }

    /// Whether a return tells the desk what the patron who had the Item owes
    /// (docs/specs/circulation/check-in.md, item 33).
    #[must_use]
    pub const fn tell_debt_at_checkin(&self) -> Resolved<bool> {
        self.tell_debt_at_checkin
    }

    /// Whether the desk says that every part of an Item is there before it goes out and when it
    /// comes back (docs/specs/circulation/check-in.md, item 34).
    #[must_use]
    pub const fn confirm_parts(&self) -> Resolved<bool> {
        self.confirm_parts
    }

    /// Whether a patron who changes category owes the enrolment fee of the new one (Koha:
    /// `FeeOnChangePatronCategory`).
    #[must_use]
    pub const fn fee_on_category_change(&self) -> Resolved<bool> {
        self.fee_on_category_change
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

    /// Whether a patron may hold any edition of a Work, with one request (off;
    /// docs/specs/circulation/any-edition.md, item 1).
    #[must_use]
    pub const fn any_edition(&self) -> Resolved<bool> {
        self.any_edition
    }

    /// Whether a request for any edition pays the hold fee of each edition, as a group of
    /// holds does in Koha, and not once (off; docs/specs/circulation/any-edition.md, item 5b).
    #[must_use]
    pub const fn any_edition_fee_each(&self) -> Resolved<bool> {
        self.any_edition_fee_each
    }

    /// Whether patrons are asked to accept the library's privacy policy (Koha:
    /// `PrivacyPolicyConsent`, disabled).
    #[must_use]
    pub const fn policy_consent(&self) -> Resolved<PolicyConsent> {
        self.policy_consent
    }

    /// For how long a result with something personal of a patron is kept.
    #[must_use]
    pub const fn kept_patron_reports(&self) -> Resolved<KeptFor> {
        self.kept_patron_reports
    }

    /// For how long any other result of a report is kept (Koha: `cleanup_database.pl
    /// --reports`, never deleted).
    #[must_use]
    pub const fn kept_reports(&self) -> Resolved<KeptFor> {
        self.kept_reports
    }

    /// How many days after refusing the policy, or asking for their data to be erased, a
    /// patron may change their mind before the account is closed; zero, the default, for
    /// never (Koha: `UnsubscribeReflectionDelay`, empty).
    #[must_use]
    pub const fn unsubscribe_reflection_days(&self) -> Resolved<u32> {
        self.unsubscribe_reflection_days
    }

    /// How many patrons who returned an Item last it keeps, whether or not they keep a
    /// reading history; zero for none (Koha: `StoreLastBorrower`, 0).
    #[must_use]
    pub const fn last_borrowers(&self) -> Resolved<u32> {
        self.last_borrowers
    }

    /// After how many days those names go, unless the Item is damaged, lost or withdrawn;
    /// zero to keep each until later returns take its place (Koha: `AnonymizeLastBorrower`,
    /// off, and `AnonymizeLastBorrowerDays`).
    #[must_use]
    pub const fn last_borrowers_days(&self) -> Resolved<u32> {
        self.last_borrowers_days
    }

    /// What counts as a patron being active, for the day the record keeps; with nothing
    /// chosen the day is not kept (Koha: `TrackLastPatronActivityTriggers`, empty).
    #[must_use]
    pub const fn patron_activity(&self) -> Resolved<Activities> {
        self.patron_activity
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

    /// Whether the library issues statements that a patron owes nothing (Koha:
    /// `useDischarge`, no).
    #[must_use]
    pub const fn use_discharge(&self) -> Resolved<bool> {
        self.use_discharge
    }

    /// Whether a request "on the date" is issued without waiting for a person (discharge.md,
    /// item 22).
    #[must_use]
    pub const fn discharge_on_date_at_once(&self) -> Resolved<bool> {
        self.discharge_on_date_at_once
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

    /// Whether the patrons say where they pick a hold up, in the OPAC and through the API
    /// (Koha: `OPACAllowUserToChooseBranch`, on). Off, [`crate::hold::fixed_pickup`] says it.
    /// The staff always may.
    #[must_use]
    pub const fn patrons_choose_pickup(&self) -> Resolved<bool> {
        self.patrons_choose_pickup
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

    /// Whether the closed days of a loan take nothing in its fee by day or hour (Koha: on, for
    /// each item type).
    #[must_use]
    pub const fn rental_skips_closed_days(&self) -> Resolved<bool> {
        self.rental_skips_closed_days
    }

    /// Whether a loan with a fee asks to be confirmed (Koha: `RentalFeesCheckoutConfirmation`,
    /// off).
    #[must_use]
    pub const fn confirm_rental_fee(&self) -> Resolved<bool> {
        self.confirm_rental_fee
    }

    /// Whether the patron's debt is asked only until the first loan of a list (Koha:
    /// `IssuingInProcess`, off).
    #[must_use]
    pub const fn list_asks_debt_once(&self) -> Resolved<bool> {
        self.list_asks_debt_once
    }

    /// Which fee a hold on the title has when its Items differ (Koha:
    /// `TitleHoldFeeStrategy`, `highest`).
    #[must_use]
    pub const fn title_hold_fee(&self) -> Resolved<TitleHoldFee> {
        self.title_hold_fee
    }

    /// Whether an on-site loan counts toward the loan limit too (Koha:
    /// `ConsiderOnSiteCheckoutsAsNormalCheckouts`, on).
    #[must_use]
    pub const fn on_site_counts_in_limit(&self) -> Resolved<bool> {
        self.on_site_counts_in_limit
    }

    /// Whether an on-site loan becomes a regular one when the same patron borrows the Item
    /// (Koha: `SwitchOnSiteCheckouts`, off).
    #[must_use]
    pub const fn switch_on_site(&self) -> Resolved<bool> {
        self.switch_on_site
    }

    /// Whether an on-site loan goes ahead whatever would refuse a regular one (Koha:
    /// `OnSiteCheckoutsForce`, off).
    #[must_use]
    pub const fn on_site_when_blocked(&self) -> Resolved<bool> {
        self.on_site_when_blocked
    }

    /// Whether the desk keeps an on-site loan chosen for the next Item (Koha:
    /// `OnSiteCheckoutAutoCheck`, off).
    #[must_use]
    pub const fn keep_on_site(&self) -> Resolved<bool> {
        self.keep_on_site
    }

    /// Which branch stands for an Item (Koha: `HomeOrHoldingBranch`, where it is).
    #[must_use]
    pub const fn item_branch(&self) -> Resolved<ItemBranch> {
        self.item_branch
    }

    /// The two choices of a loan, as the loans ask them.
    #[must_use]
    pub const fn loan_branches(&self) -> LoanBranches {
        LoanBranches {
            rules: self.loan_rules_of.value,
            item: self.item_branch.value,
        }
    }

    /// Whether holds are placed on several Items of a title in one step (Koha:
    /// `DisplayMultiItemHolds`, off).
    #[must_use]
    pub const fn several_items(&self) -> Resolved<bool> {
        self.several_items
    }

    /// How many holds for each Item in circulation a queue has before it is long, as saved
    /// (Koha: `HoldRatioDefault`, 3).
    #[must_use]
    pub const fn holds_per_item(&self) -> Resolved<u32> {
        self.holds_per_item
    }

    /// The same, as the queues of the titles read it: zero stands for one.
    #[must_use]
    pub const fn long_queue(&self) -> HoldsPerItem {
        HoldsPerItem::chosen(self.holds_per_item.value)
    }

    /// How many days old a line of an offline desk may be before it waits for a person
    /// (docs/specs/circulation/offline.md, item 36).
    #[must_use]
    pub const fn offline_oldest_days(&self) -> Resolved<u32> {
        self.offline_oldest_days
    }

    /// How many days before its last one a period of a course is said to end, 0 for never
    /// (docs/specs/circulation/course-reserves.md, item 26a).
    #[must_use]
    pub const fn course_end_notice_days(&self) -> Resolved<u32> {
        self.course_end_notice_days
    }

    /// The largest difference between the count and what was expected that who counted a cash
    /// session closes alone (docs/specs/circulation/cash-register.md, item 33).
    #[must_use]
    pub const fn difference_closed_alone(&self) -> Resolved<MoneyLimit> {
        self.difference_closed_alone
    }

    /// Whether every payment, and not only one in cash, needs an open cash session (item 34
    /// there).
    #[must_use]
    pub const fn require_cash_session(&self) -> Resolved<bool> {
        self.require_cash_session
    }

    /// Whether the file of an offline desk may bring payments (item 36 there).
    #[must_use]
    pub const fn offline_payments(&self) -> Resolved<bool> {
        self.offline_payments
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

    /// Which Items held for someone else a self-service terminal lends
    /// (Koha: `AllowItemsOnHoldCheckoutSIP`).
    #[must_use]
    pub const fn terminal_lends_held_items(&self) -> Resolved<TerminalHeldItems> {
        self.terminal_lends_held_items
    }

    /// Whether a self-service terminal lends an Item still on loan to someone else, whose loan ends
    /// (Koha: `AllowItemsOnLoanCheckoutSIP`).
    #[must_use]
    pub const fn terminal_lends_lent_items(&self) -> Resolved<bool> {
        self.terminal_lends_lent_items
    }

    /// Which holds cancelled at a terminal wait for the staff to cancel them
    /// (Koha: `HoldCancellationRequestSIP`).
    #[must_use]
    pub const fn terminal_asks_to_cancel(&self) -> Resolved<TerminalCancellation> {
        self.terminal_asks_to_cancel
    }

    /// Whether a terminal shows the patron the open messages of the library
    /// (Koha: `SIP2AddOpacMessagesToScreenMessage`).
    #[must_use]
    pub const fn terminal_tells_messages(&self) -> Resolved<bool> {
        self.terminal_tells_messages
    }

    /// Whether a terminal says the Item's location in the place of its home branch
    /// (Koha: `UseLocationAsAQInSIP`).
    #[must_use]
    pub const fn terminal_tells_location(&self) -> Resolved<bool> {
        self.terminal_tells_location
    }

    /// The policy of a checkout at a self-service terminal: the terminal's own choices say what
    /// happens with an Item held for or lent to someone else, so both ask to be confirmed,
    /// whatever the desk does (docs/specs/circulation/sip2.md, items 44 and 45).
    #[must_use]
    pub const fn at_terminal(mut self) -> Self {
        self.allow_held_item_checkout.value = true;
        self.auto_return_checked_out.value = false;
        self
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
            younger_than_audience: self.younger_than_audience,
            ask_previous_loan: self.ask_previous_loan,
            confirm_parts: self.confirm_parts,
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
            exceptions: RenewalExceptions {
                limit: self.allow_renewal_limit_override.value,
                debt: self.allow_renewal_debt_override.value,
                hold: self.allow_renewal_on_hold_override.value,
                behind: if self.renewal_exception_passes_rest.value {
                    ReasonsBehind::Passed
                } else {
                    ReasonsBehind::Told
                },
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
    /// `AllowReturnToBranch` and `AutomaticItemReturn` too.
    #[must_use]
    pub const fn checkin(&self) -> CheckinSettings {
        CheckinSettings {
            block_withdrawn: self.block_withdrawn_returns.value,
            block_lost: self.block_lost_returns.value,
            return_at: self.return_at.value,
            automatic_return: self.send_back_at_once.value,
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

#[path = "policy_branches.rs"]
mod branches;
#[path = "policy_claims.rs"]
mod claims;
#[path = "policy_groups.rs"]
mod groups;
#[path = "policy_notices.rs"]
mod notices;

#[cfg(test)]
#[path = "policy_tests.rs"]
mod tests;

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
#[path = "policy_audience_oracle.rs"]
mod audience_oracle;

#[cfg(test)]
#[path = "policy_on_site_oracle.rs"]
mod on_site_oracle;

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
#[path = "policy_renewal_exceptions_oracle.rs"]
mod renewal_exceptions_oracle;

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
