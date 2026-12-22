// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own. Both read the institution row in the operation's own transaction, so a choice
//! saved on screen applies to the next operation, with no cache to empty.

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::catalog::Money;
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::fine::FinesCalendar;
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatuses};
use elzevir_domain::patron::EnrolmentRenewalBase;
use elzevir_domain::patron_form::{FormFields, PatronForm};
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::renewal::OverduesBlockRenewing;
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

/// The library's patron form (docs/specs/circulation/patron-form.md), which only the
/// institution row sets: `elzevir.toml` has no key for it.
pub(crate) fn patron_form(connection: &Connection) -> Result<PatronForm, crate::StoreError> {
    Ok(circulation_policy(connection, &CirculationFile::default())?.patron_form())
}

/// A whole-number choice's column read back; its `CHECK` keeps it within `u32`.
fn whole(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<u32>> {
    let saved: Option<i64> = row.get(column)?;
    Ok(saved.and_then(|saved| u32::try_from(saved).ok()))
}

/// The institution row, `circulation_settings`; empty when a fixture rebuilt a schema
/// without it.
pub(crate) fn circulation_row(connection: &Connection) -> rusqlite::Result<CirculationRow> {
    Ok(connection
        .query_row(
            "SELECT return_before_expiry, checkout_debt_limit, renewal_debt_limit, hold_debt_limit,
                    overdue_fine_cap, row_version, allow_fine_override, all_fines_need_override,
                    overdues_block_renewing, fines_calendar, fines_include_grace_period,
                    charge_fines_on_closed_days, suspensions_calendar,
                    cumulative_restriction_periods, overdue_notice_calendar,
                    decrease_loan_high_holds, decrease_loan_high_holds_control,
                    decrease_loan_high_holds_value, decrease_loan_high_holds_duration,
                    decrease_loan_high_holds_ignore_statuses, membership_expiry_days_notice,
                    hold_reminder_days, welcome_email, password_change_email,
                    payment_receipt_email, patron_required_fields, patron_hidden_fields,
                    service_idle, renewal_notice, hold_placed_patron_email,
                    hold_placed_library_email, print_notices_max_lines, email_overdues_no_email,
                    require_payment_method,
                    renewal_base, automatic_renewal_base, automatic_renewal_notices,
                    patrons_control_automatic_renewal, on_site_checkouts,
                    record_local_use, enrolment_renewal_base
               FROM circulation_settings WHERE id = 1",
            [],
            |row| {
                Ok(CirculationRow {
                    return_before_expiry: row.get::<_, Option<i64>>(0)?.map(|saved| saved != 0),
                    checkout_debt_limit: row.get::<_, Option<i64>>(1)?.map(money_limit),
                    renewal_debt_limit: row.get::<_, Option<i64>>(2)?.map(money_limit),
                    hold_debt_limit: row.get::<_, Option<i64>>(3)?.map(money_limit),
                    overdue_fine_cap: row.get::<_, Option<i64>>(4)?.map(money_limit),
                    row_version: row.get(5)?,
                    allow_fine_override: row.get::<_, Option<i64>>(6)?.map(|saved| saved != 0),
                    all_fines_need_override: row.get::<_, Option<i64>>(7)?.map(|saved| saved != 0),
                    // The column's CHECK keeps Koha's three names; another would read as
                    // nothing saved.
                    overdues_block_renewing: row
                        .get::<_, Option<String>>(8)?
                        .as_deref()
                        .and_then(OverduesBlockRenewing::from_koha),
                    fines_calendar: row
                        .get::<_, Option<String>>(9)?
                        .as_deref()
                        .and_then(FinesCalendar::from_koha),
                    fines_include_grace_period: row
                        .get::<_, Option<i64>>(10)?
                        .map(|saved| saved != 0),
                    charge_fines_on_closed_days: row
                        .get::<_, Option<i64>>(11)?
                        .map(|saved| saved != 0),
                    suspensions_calendar: row
                        .get::<_, Option<String>>(12)?
                        .as_deref()
                        .and_then(SuspensionsCalendar::from_koha),
                    cumulative_restriction_periods: row
                        .get::<_, Option<i64>>(13)?
                        .map(|saved| saved != 0),
                    overdue_notice_calendar: row.get::<_, Option<i64>>(14)?.map(|saved| saved != 0),
                    decrease_loan_high_holds: row
                        .get::<_, Option<i64>>(15)?
                        .map(|saved| saved != 0),
                    decrease_loan_high_holds_control: row
                        .get::<_, Option<String>>(16)?
                        .as_deref()
                        .and_then(HighHoldsControl::from_koha),
                    decrease_loan_high_holds_value: whole(row, 17)?,
                    decrease_loan_high_holds_duration: whole(row, 18)?,
                    decrease_loan_high_holds_ignore_statuses: row
                        .get::<_, Option<String>>(19)?
                        .as_deref()
                        .map(IgnoredStatuses::from_koha),
                    membership_expiry_days_notice: whole(row, 20)?,
                    hold_reminder_days: whole(row, 21)?,
                    welcome_email: row.get(22)?,
                    password_change_email: row.get(23)?,
                    payment_receipt_email: row.get(24)?,
                    patron_required_fields: row
                        .get::<_, Option<String>>(25)?
                        .as_deref()
                        .map(FormFields::from_names),
                    patron_hidden_fields: row
                        .get::<_, Option<String>>(26)?
                        .as_deref()
                        .map(FormFields::from_names),
                    service_idle: row
                        .get::<_, Option<String>>(27)?
                        .as_deref()
                        .and_then(ServiceIdle::from_name),
                    renewal_notice: row.get(28)?,
                    hold_placed_patron_email: row.get(29)?,
                    hold_placed_library_email: row.get(30)?,
                    print_notices_max_lines: whole(row, 31)?,
                    email_overdues_no_email: row.get(32)?,
                    require_payment_method: row.get::<_, Option<i64>>(33)?.map(|saved| saved != 0),
                    renewal_base: row
                        .get::<_, Option<String>>(34)?
                        .as_deref()
                        .and_then(RenewalBase::from_koha),
                    automatic_renewal_base: row
                        .get::<_, Option<String>>(35)?
                        .as_deref()
                        .and_then(RenewalBase::from_koha),
                    automatic_renewal_notices: row
                        .get::<_, Option<String>>(36)?
                        .map(|saved| saved == "preferences"),
                    patrons_control_automatic_renewal: row
                        .get::<_, Option<i64>>(37)?
                        .map(|saved| saved != 0),
                    on_site_checkouts: row.get::<_, Option<i64>>(38)?.map(|saved| saved != 0),
                    record_local_use: row.get::<_, Option<i64>>(39)?.map(|saved| saved != 0),
                    enrolment_renewal_base: row
                        .get::<_, Option<String>>(40)?
                        .as_deref()
                        .and_then(EnrolmentRenewalBase::from_koha),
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
