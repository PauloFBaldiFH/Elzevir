// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns that the migrations add for the choices about fees and loans, apart from
//! `schema.rs` for its size.

use rusqlite::Connection;

use super::{
    AUTHORITY_RECORD_VERSION, AUTHORITY_RELATIONS_VERSION, BRANCH_DESKS_VERSION,
    CASH_CHOICES_VERSION, CASH_REGISTERS_VERSION, CATALOG_FORM_VERSION, CATALOGING_CHOICES_VERSION,
    CHECKIN_TOLD_VERSION, COURSE_END_VERSION, COURSES_VERSION, DEBTS_NOT_COUNTED_VERSION,
    EMBARGO_VERSION, FIELD_FORMATS_VERSION, FORM_DEMANDS_VERSION, FORM_SOURCES_VERSION,
    GOING_BACK_VERSION, GUARANTOR_COPY_VERSION, HIDDEN_FROM_PUBLIC_VERSION, HOLD_FEES_VERSION,
    HOSTS_AGAIN_VERSION, INSTITUTION_ONLY_VERSION, ITEM_PARTS_VERSION, KIT_ITEMS_VERSION,
    NEWCOMERS_VERSION, ON_SITE_LOANS_VERSION, ON_SITE_USE_VERSION, OPENING_HOURS_VERSION,
    OVERLAY_VERSION, PATRON_TEMPLATE_VERSION, PREVIOUS_LOAN_VERSION, READING_LISTS_VERSION,
    RECALLS_VERSION, RECEIPT_NUMBERS_VERSION, REGISTRATION_MAILS_VERSION,
    RENEWAL_EXCEPTIONS_VERSION, RENTAL_FEES_VERSION, SECOND_FACTOR_VERSION, SELF_SERVICE_VERSION,
    SENSITIVE_FIELDS_VERSION, SUBMISSIONS_VERSION, SUBSCRIPTION_COPY_VERSION,
    SYSTEM_ACCOUNTS_VERSION, TERMINAL_CHOICES_VERSION, VOLUME_HOLDS_VERSION,
    YOUNGER_THAN_AUDIENCE_VERSION,
};
use crate::StoreError;

/// The migration of the orders by EDIFACT.
const EDI_ORDERS_VERSION: i64 = 540;
/// The migration of what is made of the quotes and the invoices of vendors.
const EDI_QUOTES_VERSION: i64 = 541;
/// Migration of the EDIFACT files that come and go by themselves.
const EDI_FILES_VERSION: i64 = 542;
/// The migration of the books taken home, and of how long the library keeps what it knows.
const HOME_DELIVERY_VERSION: i64 = 539;
/// The migration of the rotations, and of the choice of limiting the Items of each branch.
const ROTATIONS_VERSION: i64 = 533;

/// The columns of the choices about the fees of holds and loans, and of the payment methods.
pub(super) fn add(connection: &Connection, version: i64) -> Result<(), StoreError> {
    if version == HOLD_FEES_VERSION {
        crate::circulation_columns::add_hold_fee_columns(connection)?;
        return Ok(());
    }
    add_loan_choice_columns(connection, version)
}

/// The columns of what the library chooses for the loans of its desk
/// (docs/specs/circulation/checkout.md).
fn add_loan_choice_columns(connection: &Connection, version: i64) -> Result<(), StoreError> {
    match version {
        ON_SITE_LOANS_VERSION => {
            crate::circulation_columns::add_on_site_loans_columns(connection)?;
        }
        ON_SITE_USE_VERSION => crate::circulation_columns::add_on_site_use_columns(connection)?,
        YOUNGER_THAN_AUDIENCE_VERSION => {
            crate::circulation_columns::add_younger_than_audience_column(connection)?;
        }
        PREVIOUS_LOAN_VERSION => {
            crate::circulation_columns::add_previous_loan_columns(connection)?;
        }
        TERMINAL_CHOICES_VERSION => crate::circulation_columns::add_terminal_columns(connection)?,
        RENEWAL_EXCEPTIONS_VERSION => {
            crate::circulation_columns::add_renewal_exception_columns(connection)?;
        }
        GUARANTOR_COPY_VERSION => {
            crate::circulation_columns::add_guarantor_copy_columns(connection)?;
        }
        CHECKIN_TOLD_VERSION => {
            crate::circulation_columns::add_checkin_told_columns(connection)?;
        }
        REGISTRATION_MAILS_VERSION => {
            crate::circulation_columns::add_registration_mail_columns(connection)?;
        }
        ITEM_PARTS_VERSION => {
            crate::circulation_columns::add_confirm_parts_column(connection)?;
        }
        HIDDEN_FROM_PUBLIC_VERSION => {
            crate::circulation_columns::add_hidden_from_public_columns(connection)?;
        }
        OVERLAY_VERSION => crate::catalog_columns::add_overlay_columns(connection)?,
        GOING_BACK_VERSION => crate::circulation_columns::add_going_back_columns(connection)?,
        AUTHORITY_RECORD_VERSION => {
            crate::catalog_columns::add_authority_record_columns(connection)?;
        }
        AUTHORITY_RELATIONS_VERSION => {
            crate::catalog_columns::add_authority_relation_columns(connection)?;
        }
        CATALOG_FORM_VERSION => {
            crate::catalog_columns::add_catalog_form_columns(connection)?;
        }
        FORM_DEMANDS_VERSION => crate::form_templates::add_columns(connection)?,
        FORM_SOURCES_VERSION => crate::form_templates::add_source_columns(connection)?,
        FIELD_FORMATS_VERSION => crate::patron_fields::add_format_columns(connection)?,
        SENSITIVE_FIELDS_VERSION => crate::patron_fields::add_purpose_column(connection)?,
        PATRON_TEMPLATE_VERSION => crate::patron_template::migrate(connection)?,
        HOSTS_AGAIN_VERSION => crate::host_links::link_all_again(connection)?,
        OPENING_HOURS_VERSION => {
            crate::circulation_columns::add_opening_hours_column(connection)?;
        }
        VOLUME_HOLDS_VERSION => {
            crate::hold_volumes::add_columns(connection)?;
            crate::circulation_columns::add_hold_by_volume_column(connection)?;
        }
        KIT_ITEMS_VERSION => crate::circulation_columns::add_hold_item_in_kit_column(connection)?,
        SELF_SERVICE_VERSION => crate::circulation_columns::add_own_device_columns(connection)?,
        ROTATIONS_VERSION => crate::circulation_columns::add_item_limits_column(connection)?,
        EDI_ORDERS_VERSION => crate::edi::orders::add_columns(connection)?,
        EDI_FILES_VERSION => crate::edi::exchange::add_columns(connection)?,
        EDI_QUOTES_VERSION => crate::edi::orders::add_quote_columns(connection)?,
        HOME_DELIVERY_VERSION => crate::circulation_columns::add_home_delivery_columns(connection)?,
        RECALLS_VERSION => {
            crate::recalls::add_columns(connection)?;
            crate::circulation_columns::add_recall_column(connection)?;
        }
        BRANCH_DESKS_VERSION => crate::branch_desks::add_column(connection)?,
        DEBTS_NOT_COUNTED_VERSION => {
            crate::circulation_columns::add_debts_not_counted_columns(connection)?;
        }
        SUBSCRIPTION_COPY_VERSION => {
            crate::circulation_columns::add_subscription_copy_column(connection)?;
        }
        CATALOGING_CHOICES_VERSION => {
            crate::catalog_columns::add_cataloging_choice_columns(connection)?;
        }
        _ => add_institution_columns(connection, version)?,
    }
    if version == RENTAL_FEES_VERSION {
        crate::circulation_columns::add_rental_fee_columns(connection)?;
    }
    if version == CASH_REGISTERS_VERSION {
        crate::cash::add_columns(connection)?;
    }
    if version == CASH_CHOICES_VERSION {
        crate::circulation_columns::add_cash_columns(connection)?;
    }
    if version == RECEIPT_NUMBERS_VERSION {
        crate::receipt_numbers::add_column(connection)?;
        crate::circulation_columns::add_receipt_columns(connection)?;
    }
    if version == COURSES_VERSION {
        crate::courses::add_columns(connection)?;
    }
    if version == READING_LISTS_VERSION {
        crate::circulation_columns::add_reading_list_columns(connection)?;
    }
    if version == COURSE_END_VERSION {
        crate::circulation_columns::add_course_end_columns(connection)?;
    }
    Ok(())
}

/// The columns of what joins the library to its institution: the sign-in of its people, its
/// other systems and its works.
fn add_institution_columns(connection: &Connection, version: i64) -> Result<(), StoreError> {
    match version {
        INSTITUTION_ONLY_VERSION => {
            crate::circulation_columns::add_institution_only_columns(connection)?;
        }
        NEWCOMERS_VERSION => crate::patron_links::add_newcomer_columns(connection)?,
        SECOND_FACTOR_VERSION => crate::circulation_columns::add_second_factor_columns(connection)?,
        SYSTEM_ACCOUNTS_VERSION => crate::system_accounts::add_columns(connection)?,
        EMBARGO_VERSION => crate::repository::add_licence(connection)?,
        SUBMISSIONS_VERSION => crate::submissions::add(connection)?,
        _ => {}
    }
    Ok(())
}
