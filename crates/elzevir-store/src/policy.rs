// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own. Both read the institution row in the operation's own transaction, so a choice
//! saved on screen applies to the next operation, with no cache to empty.

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::catalog::Money;
use elzevir_domain::category_move::OnCategoryChange;
use elzevir_domain::fine::FinesCalendar;
use elzevir_domain::guarantor::SharedFields;
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatuses};
use elzevir_domain::hold_pickup::MovableStatuses;
use elzevir_domain::holds_to_pull::PullLoss;
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::patron::{AgeLimit, CardLength};
use elzevir_domain::patron_form::{FormFields, PatronForm};
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::policy_consent::PolicyConsent;
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::return_claim::ClaimCharge;
use elzevir_domain::service_idle::ServiceIdle;
use elzevir_domain::suspension::SuspensionsCalendar;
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

/// The age limits of a registration at the desk and on the portal, read with the writer's
/// connection.
pub(crate) fn age_limits(
    connection: &Connection,
) -> Result<(AgeLimit, AgeLimit), crate::StoreError> {
    let policy = circulation_policy(connection, &CirculationFile::default())?;
    Ok((policy.age_limit(), policy.portal_age_limit()))
}

/// The length of the library's card numbers, read with the writer's connection.
pub(crate) fn card_length(connection: &Connection) -> Result<CardLength, crate::StoreError> {
    Ok(circulation_policy(connection, &CirculationFile::default())?.card_length())
}

/// The library's patron form (docs/specs/circulation/patron-form.md), which only the
/// institution row sets: `elzevir.toml` has no key for it.
pub(crate) fn patron_form(connection: &Connection) -> Result<PatronForm, crate::StoreError> {
    Ok(circulation_policy(connection, &CirculationFile::default())?.patron_form())
}

/// A yes-or-no choice's column read back; its `CHECK` keeps it to 0 and 1.
fn flag(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<bool>> {
    row.get(column)
}

/// A whole-number choice's column read back; its `CHECK` keeps it within `u32`.
fn whole(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<u32>> {
    let saved: Option<i64> = row.get(column)?;
    Ok(saved.and_then(|saved| u32::try_from(saved).ok()))
}

/// What a change of category gives, one of Koha's four names, which the column's CHECK keeps.
fn on_change(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<OnCategoryChange>> {
    let saved: Option<String> = row.get(column)?;
    Ok(saved.as_deref().and_then(OnCategoryChange::from_koha))
}

/// A set of patron fields the row holds, by name, or nothing where it was never saved.
fn form_fields(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<FormFields>> {
    let saved: Option<String> = row.get(column)?;
    Ok(saved.as_deref().map(FormFields::from_names))
}

/// A choice's column that keeps a name, or a list of names, as text.
fn text(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<String>> {
    row.get(column)
}

/// The institution row, `circulation_settings`; empty when a fixture rebuilt a schema
/// without it.
#[expect(clippy::too_many_lines, reason = "one field for each choice")]
pub(crate) fn circulation_row(connection: &Connection) -> rusqlite::Result<CirculationRow> {
    Ok(connection
        .query_row(
            "SELECT return_before_expiry, checkout_debt_limit, renewal_debt_limit,
                    hold_debt_limit, overdue_fine_cap, row_version, allow_fine_override,
                    all_fines_need_override, overdues_block_renewing, fines_calendar,
                    fines_include_grace_period, charge_fines_on_closed_days, suspensions_calendar,
                    cumulative_restriction_periods, overdue_notice_calendar,
                    decrease_loan_high_holds, decrease_loan_high_holds_control,
                    decrease_loan_high_holds_value, decrease_loan_high_holds_duration,
                    decrease_loan_high_holds_ignore_statuses, membership_expiry_days_notice,
                    hold_reminder_days, welcome_email, password_change_email,
                    payment_receipt_email, patron_required_fields, patron_hidden_fields,
                    service_idle, renewal_notice, hold_placed_patron_email,
                    hold_placed_library_email, print_notices_max_lines, email_overdues_no_email,
                    notify_borrower_departure, cardnumber_shortest, cardnumber_longest,
                    dependent_prefill_fields, update_expiry_date_on_category_change,
                    update_messaging_prefs_on_category_change, item_barcode_fallback_search,
                    restrict_failed_notices, patron_changes_pickup, patron_loan_notes,
                    patron_age_restriction, patron_self_registration_age_restriction,
                    show_patron_first_name, notice_email, policy_consent,
                    unsubscribe_reflection_days, change_staff_password, patron_folded_fields,
                    require_payment_method, claim_returned_charge_fee,
                    claim_returned_lost_value, claim_returned_term_days,
                    claim_returned_warning_threshold, clean_up_return_claims_days,
                    update_item_lost_status_when_paid, update_item_lost_status_when_writeoff,
                    can_mark_holds_to_pull_as_lost, update_item_when_lost_from_hold_list
               FROM circulation_settings WHERE id = 1",
            [],
            |row| {
                Ok(CirculationRow {
                    return_before_expiry: flag(row, 0)?,
                    checkout_debt_limit: row.get::<_, Option<i64>>(1)?.map(money_limit),
                    renewal_debt_limit: row.get::<_, Option<i64>>(2)?.map(money_limit),
                    hold_debt_limit: row.get::<_, Option<i64>>(3)?.map(money_limit),
                    overdue_fine_cap: row.get::<_, Option<i64>>(4)?.map(money_limit),
                    row_version: row.get(5)?,
                    allow_fine_override: flag(row, 6)?,
                    all_fines_need_override: flag(row, 7)?,
                    // The column's CHECK keeps Koha's three names; another would read as
                    // nothing saved.
                    overdues_block_renewing: text(row, 8)?
                        .as_deref()
                        .and_then(OverduesBlockRenewing::from_koha),
                    fines_calendar: text(row, 9)?.as_deref().and_then(FinesCalendar::from_koha),
                    fines_include_grace_period: row.get(10)?,
                    charge_fines_on_closed_days: row.get(11)?,
                    suspensions_calendar: text(row, 12)?
                        .as_deref()
                        .and_then(SuspensionsCalendar::from_koha),
                    cumulative_restriction_periods: row.get(13)?,
                    overdue_notice_calendar: row.get(14)?,
                    decrease_loan_high_holds: row.get(15)?,
                    decrease_loan_high_holds_control: text(row, 16)?
                        .as_deref()
                        .and_then(HighHoldsControl::from_koha),
                    decrease_loan_high_holds_value: whole(row, 17)?,
                    decrease_loan_high_holds_duration: whole(row, 18)?,
                    decrease_loan_high_holds_ignore_statuses: text(row, 19)?
                        .as_deref()
                        .map(IgnoredStatuses::from_koha),
                    membership_expiry_days_notice: whole(row, 20)?,
                    hold_reminder_days: whole(row, 21)?,
                    welcome_email: row.get(22)?,
                    password_change_email: row.get(23)?,
                    payment_receipt_email: row.get(24)?,
                    patron_required_fields: form_fields(row, 25)?,
                    patron_hidden_fields: form_fields(row, 26)?,
                    notify_borrower_departure: whole(row, 33)?,
                    cardnumber_shortest: whole(row, 34)?,
                    cardnumber_longest: whole(row, 35)?,
                    dependent_prefill_fields: text(row, 36)?
                        .as_deref()
                        .map(SharedFields::from_names),
                    update_expiry_date_on_category_change: on_change(row, 37)?,
                    update_messaging_prefs_on_category_change: on_change(row, 38)?,
                    service_idle: text(row, 27)?.as_deref().and_then(ServiceIdle::from_name),
                    renewal_notice: row.get(28)?,
                    hold_placed_patron_email: row.get(29)?,
                    hold_placed_library_email: row.get(30)?,
                    print_notices_max_lines: whole(row, 31)?,
                    email_overdues_no_email: row.get(32)?,
                    item_barcode_fallback_search: row.get(39)?,
                    restrict_failed_notices: row.get(40)?,
                    patron_changes_pickup: text(row, 41)?
                        .as_deref()
                        .map(MovableStatuses::from_koha),
                    patron_loan_notes: row.get(42)?,
                    patron_age_restriction: whole(row, 43)?,
                    patron_self_registration_age_restriction: whole(row, 44)?,
                    show_patron_first_name: row.get(45)?,
                    notice_email: text(row, 46)?.as_deref().and_then(NoticeEmail::from_name),
                    policy_consent: text(row, 47)?.as_deref().and_then(PolicyConsent::from_name),
                    unsubscribe_reflection_days: whole(row, 48)?,
                    change_staff_password: row.get(49)?,
                    patron_folded_fields: form_fields(row, 50)?,
                    require_payment_method: row.get(51)?,
                    claim_returned_charge_fee: text(row, 52)?
                        .as_deref()
                        .and_then(ClaimCharge::from_koha),
                    claim_returned_lost_value: whole(row, 53)?,
                    claim_returned_term_days: whole(row, 54)?,
                    claim_returned_warning_threshold: whole(row, 55)?,
                    clean_up_return_claims_days: whole(row, 56)?,
                    update_item_lost_status_when_paid: whole(row, 57)?,
                    update_item_lost_status_when_writeoff: whole(row, 58)?,
                    can_mark_holds_to_pull_as_lost: text(row, 59)?
                        .as_deref()
                        .and_then(PullLoss::from_koha),
                    update_item_when_lost_from_hold_list: whole(row, 60)?,
                })
            },
        )
        .optional()?
        .unwrap_or(CirculationRow::EMPTY))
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
