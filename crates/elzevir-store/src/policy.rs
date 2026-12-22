// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own. Both read the institution row in the operation's own transaction, so a choice
//! saved on screen applies to the next operation, with no cache to empty.

use std::borrow::Cow;

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::barcode_filter::BarcodeFilter;
use elzevir_domain::catalog::Money;
use elzevir_domain::checkout::{LostItemCheckout, OverduesBlockCheckout};
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::expired_patron::ExpiredPatronBlocks;
use elzevir_domain::fine::FinesCalendar;
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatuses};
use elzevir_domain::hold::HoldPickup;
use elzevir_domain::hold_days::RequiredHoldDays;
use elzevir_domain::hold_end::HoldEndUnit;
use elzevir_domain::notice::OverdueRestrictionEnd;
use elzevir_domain::opac_policy::OpacRow;
use elzevir_domain::patron::EnrolmentRenewalBase;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::staff_policy::StaffRow;
use elzevir_domain::suspension::SuspensionsCalendar;
use elzevir_domain::withdrawal::WithdrawalBlocks;
use rusqlite::{Connection, OptionalExtension, Row};

use crate::ElzevirStore;

/// The circulation policy in force: the institution row, then the file's values, given when
/// the store opened, then Koha's defaults.
pub(crate) fn circulation_policy(
    connection: &Connection,
    file: &CirculationFile,
) -> rusqlite::Result<CirculationPolicy> {
    Ok(CirculationPolicy::resolve(
        file,
        &circulation_row(connection)?,
    ))
}

/// A yes or no column of the row.
fn flag(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<bool>> {
    Ok(row.get::<_, Option<i64>>(index)?.map(|saved| saved != 0))
}

/// A money column of the row.
fn money(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<MoneyLimit>> {
    Ok(row.get::<_, Option<i64>>(index)?.map(money_limit))
}

/// A whole number column of the row, which its `CHECK` keeps within `u32`.
fn number(row: &Row<'_>, index: usize) -> rusqlite::Result<Option<u32>> {
    Ok(row
        .get::<_, Option<i64>>(index)?
        .and_then(|saved| u32::try_from(saved).ok()))
}

/// A column that holds one of Koha's names, read by `from_koha`; its `CHECK` keeps the
/// names, and another would read as nothing saved.
fn named<T>(
    row: &Row<'_>,
    index: usize,
    from_koha: fn(&str) -> Option<T>,
) -> rusqlite::Result<Option<T>> {
    Ok(row
        .get::<_, Option<String>>(index)?
        .as_deref()
        .and_then(from_koha))
}

/// The institution row of the `opac` domain, `opac_account_settings`; empty when a fixture rebuilt
/// a schema without it.
pub(crate) fn opac_row(connection: &Connection) -> rusqlite::Result<OpacRow> {
    Ok(connection
        .query_row(
            "SELECT patron_details, approve_details, password_change, row_version
               FROM opac_account_settings WHERE id = 1",
            [],
            |row| {
                Ok(OpacRow {
                    patron_details: flag(row, 0)?,
                    approve_details: flag(row, 1)?,
                    password_change: flag(row, 2)?,
                    row_version: row.get(3)?,
                })
            },
        )
        .optional()?
        .unwrap_or(OpacRow::EMPTY))
}

/// The institution row of the `staff` domain, `staff_settings`; empty when a fixture rebuilt
/// a schema without it.
pub(crate) fn staff_row(connection: &Connection) -> rusqlite::Result<StaffRow> {
    Ok(connection
        .query_row(
            "SELECT protect_system_accounts, record_sign_ins, row_version,
                    wrong_passwords_before_wait, session_minutes
               FROM staff_settings WHERE id = 1",
            [],
            |row| {
                Ok(StaffRow {
                    protect_system_accounts: flag(row, 0)?,
                    record_sign_ins: flag(row, 1)?,
                    row_version: row.get(2)?,
                    wrong_passwords_before_wait: row.get(3)?,
                    session_minutes: row.get(4)?,
                })
            },
        )
        .optional()?
        .unwrap_or(StaffRow::EMPTY))
}

/// The institution row, `circulation_settings`; empty when a fixture rebuilt a schema
/// without it.
#[expect(clippy::too_many_lines, reason = "one line for each column of the row")]
pub(crate) fn circulation_row(connection: &Connection) -> rusqlite::Result<CirculationRow> {
    Ok(connection
        .query_row(
            "SELECT return_before_expiry, checkout_debt_limit, renewal_debt_limit,
                    hold_debt_limit, overdue_fine_cap, row_version, allow_fine_override,
                    all_fines_need_override, overdues_block_renewing, fines_calendar,
                    fines_include_grace_period, charge_fines_on_closed_days,
                    suspensions_calendar, cumulative_restriction_periods,
                    overdue_notice_calendar, decrease_loan_high_holds,
                    decrease_loan_high_holds_control, decrease_loan_high_holds_value,
                    decrease_loan_high_holds_duration, decrease_loan_high_holds_ignore_statuses,
                    membership_expiry_days_notice, hold_reminder_days,
                    welcome_email, password_change_email, payment_receipt_email,
                    require_payment_method,
                    renewal_base, automatic_renewal_base, automatic_renewal_notices,
                    patrons_control_automatic_renewal, on_site_checkouts,
                    record_local_use, enrolment_renewal_base,
                    patrons_suspend_holds, expire_waiting_holds, total_holds_limit,
                    allow_too_many_override, allow_not_for_loan_override, lost_item_checkout,
                    block_withdrawn_returns, block_lost_returns,
                    overdues_block_checkout, restriction_blocks_renewing,
                    auto_return_checked_out, charge_lost_items,
                    forgive_lost_item_fine, lost_refund_days, paid_lost_refund_days,
                    auto_use_credits, allow_several_copies, fill_holds_at_checkin,
                    holds_on_damaged_items, holds_on_own_loans,
                    pickup_skips_closed_days,
                    expire_holds_on_closed_days,
                    overdue_restriction_end,
                    debt_blocks_automatic_renewal,
                    renew_when_copies_fill_holds,
                    block_withdrawing_when,
                    allow_held_item_checkout,
                    barcode_filter,
                    default_pickup,
                    default_end, default_end_after, default_end_unit,
                    later_day, patrons_choose_later_day, required_days,
                    count_days_ahead, later_day_blocks_renewal,
                    expired_patron_may_not, credits_lower_renewal_debt,
                    staff_set_automatic_renewal, renew_when_fine_is_paid, pickup_where_on_shelf,
                    patron_notes, terminal_holds_wait,
                    allow_hold_policy_override
               FROM circulation_settings WHERE id = 1",
            [],
            |row| {
                Ok(CirculationRow {
                    return_before_expiry: flag(row, 0)?,
                    checkout_debt_limit: money(row, 1)?,
                    renewal_debt_limit: money(row, 2)?,
                    hold_debt_limit: money(row, 3)?,
                    overdue_fine_cap: money(row, 4)?,
                    row_version: row.get(5)?,
                    allow_fine_override: flag(row, 6)?,
                    all_fines_need_override: flag(row, 7)?,
                    overdues_block_renewing: named(row, 8, OverduesBlockRenewing::from_koha)?,
                    fines_calendar: named(row, 9, FinesCalendar::from_koha)?,
                    fines_include_grace_period: flag(row, 10)?,
                    charge_fines_on_closed_days: flag(row, 11)?,
                    suspensions_calendar: named(row, 12, SuspensionsCalendar::from_koha)?,
                    cumulative_restriction_periods: flag(row, 13)?,
                    overdue_notice_calendar: flag(row, 14)?,
                    decrease_loan_high_holds: flag(row, 15)?,
                    decrease_loan_high_holds_control: named(row, 16, HighHoldsControl::from_koha)?,
                    decrease_loan_high_holds_value: number(row, 17)?,
                    decrease_loan_high_holds_duration: number(row, 18)?,
                    decrease_loan_high_holds_ignore_statuses: row
                        .get::<_, Option<String>>(19)?
                        .as_deref()
                        .map(IgnoredStatuses::from_koha),
                    membership_expiry_days_notice: number(row, 20)?,
                    hold_reminder_days: number(row, 21)?,
                    welcome_email: flag(row, 22)?,
                    password_change_email: flag(row, 23)?,
                    payment_receipt_email: flag(row, 24)?,
                    require_payment_method: flag(row, 25)?,
                    renewal_base: named(row, 26, RenewalBase::from_koha)?,
                    automatic_renewal_base: named(row, 27, RenewalBase::from_koha)?,
                    automatic_renewal_notices: row
                        .get::<_, Option<String>>(28)?
                        .map(|saved| saved == "preferences"),
                    patrons_control_automatic_renewal: flag(row, 29)?,
                    on_site_checkouts: flag(row, 30)?,
                    record_local_use: flag(row, 31)?,
                    enrolment_renewal_base: named(row, 32, EnrolmentRenewalBase::from_koha)?,
                    patrons_suspend_holds: flag(row, 33)?,
                    expire_waiting_holds: flag(row, 34)?,
                    total_holds_limit: number(row, 35)?,
                    allow_too_many_override: flag(row, 36)?,
                    allow_not_for_loan_override: flag(row, 37)?,
                    lost_item_checkout: named(row, 38, LostItemCheckout::from_koha)?,
                    block_withdrawn_returns: flag(row, 39)?,
                    block_lost_returns: flag(row, 40)?,
                    overdues_block_checkout: named(row, 41, OverduesBlockCheckout::from_koha)?,
                    restriction_blocks_renewing: flag(row, 42)?,
                    auto_return_checked_out: flag(row, 43)?,
                    charge_lost_items: flag(row, 44)?,
                    forgive_lost_item_fine: flag(row, 45)?,
                    lost_refund_days: number(row, 46)?,
                    paid_lost_refund_days: number(row, 47)?,
                    auto_use_credits: flag(row, 48)?,
                    allow_several_copies: flag(row, 49)?,
                    fill_holds_at_checkin: flag(row, 50)?,
                    holds_on_damaged_items: flag(row, 51)?,
                    holds_on_own_loans: flag(row, 52)?,
                    pickup_skips_closed_days: flag(row, 53)?,
                    expire_holds_on_closed_days: flag(row, 54)?,
                    overdue_restriction_end: named(row, 55, OverdueRestrictionEnd::from_koha)?,
                    debt_blocks_automatic_renewal: flag(row, 56)?,
                    renew_when_copies_fill_holds: flag(row, 57)?,
                    block_withdrawing_when: row
                        .get::<_, Option<String>>(58)?
                        .as_deref()
                        .map(WithdrawalBlocks::from_koha),
                    allow_held_item_checkout: flag(row, 59)?,
                    barcode_filter: named(row, 60, BarcodeFilter::from_koha)?,
                    default_pickup: named(row, 61, HoldPickup::from_koha)?,
                    default_hold_end: flag(row, 62)?,
                    default_hold_end_after: number(row, 63)?,
                    default_hold_end_unit: named(row, 64, HoldEndUnit::from_koha)?,
                    holds_for_later_day: flag(row, 65)?,
                    patrons_choose_later_day: flag(row, 66)?,
                    required_hold_days: named(row, 67, RequiredHoldDays::from_name)?,
                    count_holds_days_ahead: number(row, 68)?,
                    later_day_blocks_renewal: flag(row, 69)?,
                    expired_patron_may_not: row
                        .get::<_, Option<String>>(70)?
                        .as_deref()
                        .map(ExpiredPatronBlocks::from_koha),
                    credits_lower_renewal_debt: flag(row, 71)?,
                    staff_set_automatic_renewal: flag(row, 72)?,
                    renew_when_fine_is_paid: flag(row, 73)?,
                    pickup_where_on_shelf: flag(row, 74)?,
                    patron_hold_notes: flag(row, 75)?,
                    terminal_holds_wait: flag(row, 76)?,
                    allow_hold_policy_override: flag(row, 77)?,
                })
            },
        )
        .optional()?
        .unwrap_or(CirculationRow::EMPTY))
}

/// The barcode of the Item that `scanned` asks for, read the way the library chose
/// (docs/specs/circulation/checkout.md, item 12a). Every look for an Item by a scanned or
/// typed barcode passes here, so the desk, the OPAC, the API and SIP2 find the same Item.
pub(crate) fn scanned_barcode<'a>(
    connection: &Connection,
    scanned: &'a str,
) -> rusqlite::Result<Cow<'a, str>> {
    let filter = connection
        .prepare_cached("SELECT barcode_filter FROM circulation_settings WHERE id = 1")?
        .query_row([], |row| named(row, 0, BarcodeFilter::from_koha))
        .optional()?
        .flatten()
        .unwrap_or_default();
    Ok(filter.read(scanned))
}

/// What a money choice's column holds for the library's "No limit"; any other value is
/// the amount in cents, zero included (the column's `CHECK` allows nothing below it).
const NO_LIMIT: i64 = -1;

/// A money choice's column read back.
pub(crate) const fn money_limit(cents: i64) -> MoneyLimit {
    if cents == NO_LIMIT {
        MoneyLimit::NoLimit
    } else {
        MoneyLimit::Above(Money(cents))
    }
}

/// The column of a money choice.
pub(crate) const fn money_column(limit: MoneyLimit) -> i64 {
    match limit {
        MoneyLimit::NoLimit => NO_LIMIT,
        MoneyLimit::Above(Money(cents)) => cents,
    }
}

impl CirculationPolicies for ElzevirStore {
    fn circulation_policy(&self) -> Result<CirculationPolicy, CirculationDeskError> {
        self.readers()
            .read(|connection| circulation_policy(connection, &self.circulation))
            .map_err(|e| CirculationDeskError::Unavailable(e.to_string()))
    }
}
