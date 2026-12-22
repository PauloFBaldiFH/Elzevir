// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own. Both read the institution row in the operation's own transaction, so a choice
//! saved on screen applies to the next operation, with no cache to empty.

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::catalog::Money;
use elzevir_domain::checkout::{LostItemCheckout, OverduesBlockCheckout};
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::fine::FinesCalendar;
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatuses};
use elzevir_domain::patron::EnrolmentRenewalBase;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::suspension::SuspensionsCalendar;
use rusqlite::{Connection, OptionalExtension};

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

/// The institution row, `circulation_settings`; empty when a fixture rebuilt a schema
/// without it.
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
                    membership_expiry_days_notice, require_payment_method,
                    renewal_base, automatic_renewal_base, automatic_renewal_notices,
                    patrons_control_automatic_renewal, on_site_checkouts,
                    record_local_use, enrolment_renewal_base,
                    patrons_suspend_holds, expire_waiting_holds, total_holds_limit,
                    allow_too_many_override, allow_not_for_loan_override, lost_item_checkout,
                    block_withdrawn_returns, block_lost_returns,
                    overdues_block_checkout, restriction_blocks_renewing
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
                    // The columns' CHECK keeps the numbers within `u32`.
                    decrease_loan_high_holds_value: row
                        .get::<_, Option<i64>>(17)?
                        .and_then(|saved| u32::try_from(saved).ok()),
                    decrease_loan_high_holds_duration: row
                        .get::<_, Option<i64>>(18)?
                        .and_then(|saved| u32::try_from(saved).ok()),
                    decrease_loan_high_holds_ignore_statuses: row
                        .get::<_, Option<String>>(19)?
                        .as_deref()
                        .map(IgnoredStatuses::from_koha),
                    membership_expiry_days_notice: row
                        .get::<_, Option<i64>>(20)?
                        .and_then(|saved| u32::try_from(saved).ok()),
                    require_payment_method: row.get::<_, Option<i64>>(21)?.map(|saved| saved != 0),
                    renewal_base: row
                        .get::<_, Option<String>>(22)?
                        .as_deref()
                        .and_then(RenewalBase::from_koha),
                    automatic_renewal_base: row
                        .get::<_, Option<String>>(23)?
                        .as_deref()
                        .and_then(RenewalBase::from_koha),
                    automatic_renewal_notices: row
                        .get::<_, Option<String>>(24)?
                        .map(|saved| saved == "preferences"),
                    patrons_control_automatic_renewal: row
                        .get::<_, Option<i64>>(25)?
                        .map(|saved| saved != 0),
                    on_site_checkouts: row.get::<_, Option<i64>>(26)?.map(|saved| saved != 0),
                    record_local_use: row.get::<_, Option<i64>>(27)?.map(|saved| saved != 0),
                    enrolment_renewal_base: row
                        .get::<_, Option<String>>(28)?
                        .as_deref()
                        .and_then(EnrolmentRenewalBase::from_koha),
                    patrons_suspend_holds: row.get::<_, Option<i64>>(29)?.map(|saved| saved != 0),
                    expire_waiting_holds: row.get::<_, Option<i64>>(30)?.map(|saved| saved != 0),
                    total_holds_limit: row
                        .get::<_, Option<i64>>(31)?
                        .and_then(|saved| u32::try_from(saved).ok()),
                    allow_too_many_override: row.get::<_, Option<i64>>(32)?.map(|saved| saved != 0),
                    allow_not_for_loan_override: row
                        .get::<_, Option<i64>>(33)?
                        .map(|saved| saved != 0),
                    lost_item_checkout: row
                        .get::<_, Option<String>>(34)?
                        .as_deref()
                        .and_then(LostItemCheckout::from_koha),
                    block_withdrawn_returns: row.get::<_, Option<i64>>(35)?.map(|saved| saved != 0),
                    block_lost_returns: row.get::<_, Option<i64>>(36)?.map(|saved| saved != 0),
                    overdues_block_checkout: row
                        .get::<_, Option<String>>(37)?
                        .as_deref()
                        .and_then(OverduesBlockCheckout::from_koha),
                    restriction_blocks_renewing: row
                        .get::<_, Option<i64>>(38)?
                        .map(|saved| saved != 0),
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
