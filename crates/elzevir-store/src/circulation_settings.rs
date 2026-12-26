// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices on SQLite (ADR 0021, item 4;
//! docs/specs/operations/policy-choices.md, items 12 to 16): one row of
//! `circulation_settings`, written through the writer. Each choice has its own statement,
//! chosen by an exhaustive match, so a choice added to the registry does not compile until
//! it says which column it writes.

use elzevir_app::audit_entities::{AuditEntity, CIRCULATION_SETTINGS};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsError,
    CirculationSettingsRefusal, CirculationSettingsStore, Impact, LoggedChange, Policies,
    PolicyRows,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_data::policy_choice::ChoiceDomain;
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::Money;
use elzevir_domain::hold_queue::HoldsPerItem;
use elzevir_domain::opac_policy::{OpacPolicy, SignInWith};
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::staff_policy::StaffPolicy;
use rusqlite::{Connection, params};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// The ceilings of the group "Debt and fines" (migration 224; policy-choices.md, item 23),
/// one column each, in cents: empty means `elzevir.toml` or Koha's default still gives the
/// value, `-1` is the library's "No limit", and any other value is the amount, zero
/// included (a limit of zero stops at any debt, as Koha's `0.00` does).
const DEBT_COLUMNS: [(&str, &str); 4] = [
    (
        "checkout_debt_limit",
        "ALTER TABLE circulation_settings ADD COLUMN checkout_debt_limit INTEGER
             CHECK (checkout_debt_limit IS NULL OR checkout_debt_limit >= -1)",
    ),
    (
        "renewal_debt_limit",
        "ALTER TABLE circulation_settings ADD COLUMN renewal_debt_limit INTEGER
             CHECK (renewal_debt_limit IS NULL OR renewal_debt_limit >= -1)",
    ),
    (
        "hold_debt_limit",
        "ALTER TABLE circulation_settings ADD COLUMN hold_debt_limit INTEGER
             CHECK (hold_debt_limit IS NULL OR hold_debt_limit >= -1)",
    ),
    (
        "overdue_fine_cap",
        "ALTER TABLE circulation_settings ADD COLUMN overdue_fine_cap INTEGER
             CHECK (overdue_fine_cap IS NULL OR overdue_fine_cap >= -1)",
    ),
];

/// The debt rows of the block matrix (migration 226; docs/specs/circulation/
/// desk-exceptions.md), one column each: empty means Koha's default still gives the value.
const BLOCK_COLUMNS: [(&str, &str); 2] = [
    (
        "allow_fine_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_fine_override INTEGER
             CHECK (allow_fine_override IN (0, 1))",
    ),
    (
        "all_fines_need_override",
        "ALTER TABLE circulation_settings ADD COLUMN all_fines_need_override INTEGER
             CHECK (all_fines_need_override IN (0, 1))",
    ),
];

/// The overdue-renewal row's column (migration 229): Koha's name of the value, or `NULL`.
const OVERDUE_COLUMN: [(&str, &str); 1] = [(
    "overdues_block_renewing",
    "ALTER TABLE circulation_settings ADD COLUMN overdues_block_renewing TEXT
         CHECK (overdues_block_renewing IN ('allow', 'block', 'blockitem'))",
)];

/// Migration 229: adds the overdue-renewal row's column when the row lacks it.
pub(crate) fn add_overdue_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &OVERDUE_COLUMN)
}

/// The group "Closed days" (migration 230; policy-choices.md, item 25), one column per
/// Koha preference: Koha's name of the value, or yes and no; empty means Koha's default
/// still gives the value. The suspension and notice columns are read from W1-8d's pull
/// requests 2 and 3, which keep this one migration for the group.
const CLOSED_DAYS_COLUMNS: [(&str, &str); 6] = [
    (
        "fines_calendar",
        "ALTER TABLE circulation_settings ADD COLUMN fines_calendar TEXT
             CHECK (fines_calendar IN ('noFinesWhenClosed', 'ignoreCalendar'))",
    ),
    (
        "fines_include_grace_period",
        "ALTER TABLE circulation_settings ADD COLUMN fines_include_grace_period INTEGER
             CHECK (fines_include_grace_period IN (0, 1))",
    ),
    (
        "charge_fines_on_closed_days",
        "ALTER TABLE circulation_settings ADD COLUMN charge_fines_on_closed_days INTEGER
             CHECK (charge_fines_on_closed_days IN (0, 1))",
    ),
    (
        "suspensions_calendar",
        "ALTER TABLE circulation_settings ADD COLUMN suspensions_calendar TEXT
             CHECK (suspensions_calendar IN ('noSuspensionsWhenClosed', 'ignoreCalendar'))",
    ),
    (
        "cumulative_restriction_periods",
        "ALTER TABLE circulation_settings ADD COLUMN cumulative_restriction_periods INTEGER
             CHECK (cumulative_restriction_periods IN (0, 1))",
    ),
    (
        "overdue_notice_calendar",
        "ALTER TABLE circulation_settings ADD COLUMN overdue_notice_calendar INTEGER
             CHECK (overdue_notice_calendar IN (0, 1))",
    ),
];

/// Migration 230: adds each column of the group "Closed days" that the row lacks.
pub(crate) fn add_closed_days_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &CLOSED_DAYS_COLUMNS)
}

/// The group "Holds and loan period" (migration 231; high-holds.md, part b), one column
/// per Koha preference: yes and no, Koha's name of the control, whole numbers, and the
/// ignored statuses as Koha's names joined by commas in Koha's order (empty for none);
/// empty means Koha's default still gives the value.
const HIGH_HOLDS_COLUMNS: [(&str, &str); 5] = [
    (
        "decrease_loan_high_holds",
        "ALTER TABLE circulation_settings ADD COLUMN decrease_loan_high_holds INTEGER
             CHECK (decrease_loan_high_holds IN (0, 1))",
    ),
    (
        "decrease_loan_high_holds_control",
        "ALTER TABLE circulation_settings ADD COLUMN decrease_loan_high_holds_control TEXT
             CHECK (decrease_loan_high_holds_control IN ('static', 'dynamic'))",
    ),
    (
        "decrease_loan_high_holds_value",
        "ALTER TABLE circulation_settings ADD COLUMN decrease_loan_high_holds_value INTEGER
             CHECK (decrease_loan_high_holds_value BETWEEN 0 AND 4294967295)",
    ),
    (
        "decrease_loan_high_holds_duration",
        "ALTER TABLE circulation_settings ADD COLUMN decrease_loan_high_holds_duration INTEGER
             CHECK (decrease_loan_high_holds_duration BETWEEN 0 AND 4294967295)",
    ),
    (
        "decrease_loan_high_holds_ignore_statuses",
        "ALTER TABLE circulation_settings ADD COLUMN decrease_loan_high_holds_ignore_statuses
             TEXT CHECK (length(decrease_loan_high_holds_ignore_statuses) <= 64)",
    ),
];

/// Migration 231: adds each column of the group "Holds and loan period" that the row lacks.
pub(crate) fn add_high_holds_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HIGH_HOLDS_COLUMNS)
}

/// The group "Enrolment" (migration 236; expiry-notices.md): the days before the end of an
/// enrolment its notice goes; empty means Koha's default, none.
const ENROLMENT_COLUMNS: [(&str, &str); 1] = [(
    "membership_expiry_days_notice",
    "ALTER TABLE circulation_settings ADD COLUMN membership_expiry_days_notice INTEGER
         CHECK (membership_expiry_days_notice BETWEEN 0 AND 4294967295)",
)];

/// The group "Search at the desk" (migration 262; desk-search.md): whether a code no Item
/// has is looked for in the catalog.
const DESK_SEARCH_COLUMNS: [(&str, &str); 1] = [(
    "item_barcode_fallback_search",
    "ALTER TABLE circulation_settings ADD COLUMN item_barcode_fallback_search INTEGER
         CHECK (item_barcode_fallback_search IN (0, 1))",
)];

/// The group "Returns the patron claims" (migration 298; return-claims.md): whether a claim
/// charges the patron, and the lost status of the Item; empty means Koha's value.
const RETURN_CLAIM_COLUMNS: [(&str, &str); 2] = [
    (
        "claim_returned_charge_fee",
        "ALTER TABLE circulation_settings ADD COLUMN claim_returned_charge_fee TEXT
             CHECK (claim_returned_charge_fee IN ('ask', 'charge', 'no_charge'))",
    ),
    (
        "claim_returned_lost_value",
        "ALTER TABLE circulation_settings ADD COLUMN claim_returned_lost_value INTEGER
             CHECK (claim_returned_lost_value BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 298: adds the columns of the group "Returns the patron claims" that the row
/// lacks.
pub(crate) fn add_return_claim_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RETURN_CLAIM_COLUMNS)
}

/// The rest of the group (migration 315; return-claims.md, items 12, 15 and 16): the term of
/// an open claim, the number that warns, and how long a settled one is kept.
const RETURN_CLAIM_DAYS_COLUMNS: [(&str, &str); 3] = [
    (
        "claim_returned_term_days",
        "ALTER TABLE circulation_settings ADD COLUMN claim_returned_term_days INTEGER
             CHECK (claim_returned_term_days BETWEEN 0 AND 4294967295)",
    ),
    (
        "claim_returned_warning_threshold",
        "ALTER TABLE circulation_settings ADD COLUMN claim_returned_warning_threshold INTEGER
             CHECK (claim_returned_warning_threshold BETWEEN 0 AND 4294967295)",
    ),
    (
        "clean_up_return_claims_days",
        "ALTER TABLE circulation_settings ADD COLUMN clean_up_return_claims_days INTEGER
             CHECK (clean_up_return_claims_days BETWEEN 0 AND 4294967295)",
    ),
];

/// What the list of holds to pull does with an Item not found (migration 329;
/// holds-to-pull.md, item 10).
const PULL_LOSS_COLUMNS: [(&str, &str); 2] = [
    (
        "can_mark_holds_to_pull_as_lost",
        "ALTER TABLE circulation_settings ADD COLUMN can_mark_holds_to_pull_as_lost TEXT
             CHECK (can_mark_holds_to_pull_as_lost
                    IN ('do_not_allow', 'allow', 'allow_and_notify'))",
    ),
    (
        "update_item_when_lost_from_hold_list",
        "ALTER TABLE circulation_settings ADD COLUMN update_item_when_lost_from_hold_list INTEGER
             CHECK (update_item_when_lost_from_hold_list BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 329: adds the columns of an Item not found that the row lacks.
pub(crate) fn add_pull_loss_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PULL_LOSS_COLUMNS)
}

/// The choices about the statements that a patron owes nothing (migration 337; discharge.md,
/// items 11 and 22).
const DISCHARGE_COLUMNS: [(&str, &str); 2] = [
    (
        "use_discharge",
        "ALTER TABLE circulation_settings ADD COLUMN use_discharge INTEGER
             CHECK (use_discharge IN (0, 1))",
    ),
    (
        "discharge_on_date_at_once",
        "ALTER TABLE circulation_settings ADD COLUMN discharge_on_date_at_once INTEGER
             CHECK (discharge_on_date_at_once IN (0, 1))",
    ),
];

/// Migration 337: adds the columns of the statements that the row lacks.
pub(crate) fn add_discharge_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DISCHARGE_COLUMNS)
}

/// The lost status an Item gets when its loss is settled (migration 323; lost-items.md, item
/// 21).
const SETTLED_LOSS_COLUMNS: [(&str, &str); 2] = [
    (
        "update_item_lost_status_when_paid",
        "ALTER TABLE circulation_settings ADD COLUMN update_item_lost_status_when_paid INTEGER
             CHECK (update_item_lost_status_when_paid BETWEEN 0 AND 4294967295)",
    ),
    (
        "update_item_lost_status_when_writeoff",
        "ALTER TABLE circulation_settings ADD COLUMN update_item_lost_status_when_writeoff INTEGER
             CHECK (update_item_lost_status_when_writeoff BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 323: adds the columns of the status of a settled loss that the row lacks.
pub(crate) fn add_settled_loss_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &SETTLED_LOSS_COLUMNS)
}

/// Migration 315: adds the columns of the term, the warning and the keeping of claims that
/// the row lacks.
pub(crate) fn add_return_claim_days_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RETURN_CLAIM_DAYS_COLUMNS)
}

/// Migration 262: adds the column of the group "Search at the desk" when the row lacks it.
pub(crate) fn add_desk_search_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DESK_SEARCH_COLUMNS)
}

/// Migration 236: adds each column of the group "Enrolment" that the row lacks,
/// and to the patron categories whether they require the notice.
pub(crate) fn add_enrolment_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &ENROLMENT_COLUMNS)?;
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_categories')
                         WHERE name = 'tell_enrolment_end')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE patron_categories ADD COLUMN tell_enrolment_end INTEGER NOT NULL
                 DEFAULT 0 CHECK (tell_enrolment_end IN (0, 1));",
        )?;
    }
    Ok(())
}

/// The reminder of a hold waiting for pickup (migration 237; hold-reminder.md): how many
/// days before the last day it goes; empty means none.
const HOLD_REMINDER_COLUMNS: [(&str, &str); 1] = [(
    "hold_reminder_days",
    "ALTER TABLE circulation_settings ADD COLUMN hold_reminder_days INTEGER
         CHECK (hold_reminder_days BETWEEN 0 AND 4294967295)",
)];

/// Migration 237: adds the column of the hold reminder when the row lacks it.
pub(crate) fn add_hold_reminder_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_REMINDER_COLUMNS)
}

/// The messages about the account (migration 238; account-messages.md, item 1): whether the
/// library sends each; empty means Koha's value.
const ACCOUNT_MESSAGE_COLUMNS: [(&str, &str); 3] = [
    (
        "welcome_email",
        "ALTER TABLE circulation_settings ADD COLUMN welcome_email INTEGER
             CHECK (welcome_email IN (0, 1))",
    ),
    (
        "password_change_email",
        "ALTER TABLE circulation_settings ADD COLUMN password_change_email INTEGER
             CHECK (password_change_email IN (0, 1))",
    ),
    (
        "payment_receipt_email",
        "ALTER TABLE circulation_settings ADD COLUMN payment_receipt_email INTEGER
             CHECK (payment_receipt_email IN (0, 1))",
    ),
];

/// Migration 238: adds the columns of the messages about the account that the row lacks.
pub(crate) fn add_account_message_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &ACCOUNT_MESSAGE_COLUMNS)
}

/// The patron form of the group "Enrolment" (patron-form.md): the names of the fields, in
/// the form's order and joined by commas, empty for none; `NULL` means Koha's default.
const PATRON_FORM_COLUMNS: [(&str, &str); 2] = [
    (
        "patron_required_fields",
        "ALTER TABLE circulation_settings ADD COLUMN patron_required_fields TEXT
             CHECK (length(patron_required_fields) <= 200)",
    ),
    (
        "patron_hidden_fields",
        "ALTER TABLE circulation_settings ADD COLUMN patron_hidden_fields TEXT
             CHECK (length(patron_hidden_fields) <= 200)",
    ),
];

/// The fields the desk form folds (patron-form.md, item 11), kept as the two above.
const FOLDED_COLUMN: [(&str, &str); 1] = [(
    "patron_folded_fields",
    "ALTER TABLE circulation_settings ADD COLUMN patron_folded_fields TEXT
         CHECK (length(patron_folded_fields) <= 200)",
)];

/// Migration 283: adds the column of the folded fields when the row lacks it.
pub(crate) fn add_folded_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &FOLDED_COLUMN)
}

/// Migration 252: adds each column of the patron form that the row lacks.
pub(crate) fn add_patron_form_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PATRON_FORM_COLUMNS)
}

/// The group "Privacy" (policy-choices.md, item 32): how long a service in
/// progress lasts without activity, by the choice's own name; empty means the default.
const SERVICE_COLUMNS: [(&str, &str); 1] = [(
    "service_idle",
    "ALTER TABLE circulation_settings ADD COLUMN service_idle TEXT
         CHECK (service_idle IN
             ('minutes_5', 'minutes_10', 'minutes_15', 'minutes_30', 'minutes_60'))",
)];

/// The migration of the privacy policy adds each column of the group "Privacy" that the row lacks.
pub(crate) fn add_service_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &SERVICE_COLUMNS)
}

/// The notices of a renewal and of a hold placed (migration 260;
/// renewal-and-hold-placed-notices.md, item 1): whether the library sends each; empty means
/// Koha's value.
const EVENT_NOTICE_COLUMNS: [(&str, &str); 3] = [
    (
        "renewal_notice",
        "ALTER TABLE circulation_settings ADD COLUMN renewal_notice INTEGER
             CHECK (renewal_notice IN (0, 1))",
    ),
    (
        "hold_placed_patron_email",
        "ALTER TABLE circulation_settings ADD COLUMN hold_placed_patron_email INTEGER
             CHECK (hold_placed_patron_email IN (0, 1))",
    ),
    (
        "hold_placed_library_email",
        "ALTER TABLE circulation_settings ADD COLUMN hold_placed_library_email INTEGER
             CHECK (hold_placed_library_email IN (0, 1))",
    ),
];

/// The printed overdue notices (migration 260; notices.md, items 33a and 33d): the most
/// Items one lists, and whether the library is told by e-mail of those that wait on paper
/// for want of an address; empty means Koha's value.
const PRINTED_NOTICE_COLUMNS: [(&str, &str); 2] = [
    (
        "print_notices_max_lines",
        "ALTER TABLE circulation_settings ADD COLUMN print_notices_max_lines INTEGER
             CHECK (print_notices_max_lines BETWEEN 0 AND 4294967295)",
    ),
    (
        "email_overdues_no_email",
        "ALTER TABLE circulation_settings ADD COLUMN email_overdues_no_email INTEGER
             CHECK (email_overdues_no_email IN (0, 1))",
    ),
];

/// Migration 260: adds the columns of the notices of a renewal and of a hold placed, and of
/// the printed notices, that the row lacks.
pub(crate) fn add_event_notice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &EVENT_NOTICE_COLUMNS)?;
    add_missing(connection, &PRINTED_NOTICE_COLUMNS)
}

/// The days before the end of an enrolment its warning starts (expiry-notices.md, item 11)
/// and the length of the card numbers (patrons.md, item 53); empty means Koha's default.
const DEPARTURE_COLUMNS: [(&str, &str); 3] = [
    (
        "notify_borrower_departure",
        "ALTER TABLE circulation_settings ADD COLUMN notify_borrower_departure INTEGER
             CHECK (notify_borrower_departure BETWEEN 0 AND 4294967295)",
    ),
    (
        "cardnumber_shortest",
        "ALTER TABLE circulation_settings ADD COLUMN cardnumber_shortest INTEGER
             CHECK (cardnumber_shortest BETWEEN 0 AND 4294967295)",
    ),
    (
        "cardnumber_longest",
        "ALTER TABLE circulation_settings ADD COLUMN cardnumber_longest INTEGER
             CHECK (cardnumber_longest BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 269: adds each column of the warning and of the card numbers that the row
/// lacks.
pub(crate) fn add_departure_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DEPARTURE_COLUMNS)
}

/// The guarantor's fields copied into a dependent's form (guarantors.md, item 17): their
/// names joined by commas, empty for none; `NULL` means Koha's default.
const DEPENDENT_COLUMNS: [(&str, &str); 1] = [(
    "dependent_prefill_fields",
    "ALTER TABLE circulation_settings ADD COLUMN dependent_prefill_fields TEXT
         CHECK (length(dependent_prefill_fields) <= 40)",
)];

/// Migration 270: adds the column of the dependents' form when the row lacks it.
pub(crate) fn add_dependent_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DEPENDENT_COLUMNS)
}

/// What a patron who changes category takes from the new one (patrons.md, item 58):
/// Koha's names; `NULL` means Koha's default.
const CATEGORY_MOVE_COLUMNS: [(&str, &str); 2] = [
    (
        "update_expiry_date_on_category_change",
        "ALTER TABLE circulation_settings ADD COLUMN update_expiry_date_on_category_change TEXT
             CHECK (update_expiry_date_on_category_change IN ('yes', 'softyes', 'softno', 'no'))",
    ),
    (
        "update_messaging_prefs_on_category_change",
        "ALTER TABLE circulation_settings
             ADD COLUMN update_messaging_prefs_on_category_change TEXT
             CHECK (update_messaging_prefs_on_category_change IN ('yes', 'softyes', 'softno', 'no'))",
    ),
];

/// Migration 271: adds each column of a change of category that the row lacks.
pub(crate) fn add_category_move_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &CATEGORY_MOVE_COLUMNS)
}

/// What the library lets its patrons do, and what a failed notice does to them; empty means
/// Koha's value.
const PATRON_CHOICE_COLUMNS: [(&str, &str); 3] = [
    // Whether a failed notice restricts its patron (notices.md, item 17a).
    (
        "restrict_failed_notices",
        "ALTER TABLE circulation_settings ADD COLUMN restrict_failed_notices INTEGER
         CHECK (restrict_failed_notices IN (0, 1))",
    ),
    // In which states a patron moves their hold to another pickup branch (patron-account.md,
    // item 25b), Koha's names joined by commas.
    (
        "patron_changes_pickup",
        "ALTER TABLE circulation_settings ADD COLUMN patron_changes_pickup
         TEXT CHECK (length(patron_changes_pickup) <= 64)",
    ),
    // Whether patrons write notes about their loans (loan-notes.md, item 1).
    (
        "patron_loan_notes",
        "ALTER TABLE circulation_settings ADD COLUMN patron_loan_notes
         INTEGER CHECK (patron_loan_notes IN (0, 1))",
    ),
];

/// Adds the columns of those choices that the row lacks (schema.rs,
/// `PATRON_CHOICES_VERSION`).
pub(crate) fn add_patron_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PATRON_CHOICE_COLUMNS)
}

/// The greatest age at which someone is registered, at the desk and on the portal
/// (patrons.md, item 63); empty means Koha's default, no limit.
const AGE_COLUMNS: [(&str, &str); 2] = [
    (
        "patron_age_restriction",
        "ALTER TABLE circulation_settings ADD COLUMN patron_age_restriction INTEGER
             CHECK (patron_age_restriction BETWEEN 0 AND 4294967295)",
    ),
    (
        "patron_self_registration_age_restriction",
        "ALTER TABLE circulation_settings
             ADD COLUMN patron_self_registration_age_restriction INTEGER
             CHECK (patron_self_registration_age_restriction BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 276: adds each column of the age limits that the row lacks.
pub(crate) fn add_age_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &AGE_COLUMNS)
}

/// Whether a patron search also shows the first name of who uses a preferred name
/// (patrons.md, item 71); empty means Koha's default, no.
const FIRST_NAME_COLUMN: [(&str, &str); 1] = [(
    "show_patron_first_name",
    "ALTER TABLE circulation_settings ADD COLUMN show_patron_first_name INTEGER
         CHECK (show_patron_first_name IN (0, 1))",
)];

/// Migration 277: adds that column when the row lacks it.
pub(crate) fn add_first_name_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &FIRST_NAME_COLUMN)
}

/// Which of a patron's two e-mail addresses the notices go to (patrons.md, item 76); empty
/// means the first, or the second when there is no first.
const NOTICE_EMAIL_COLUMN: [(&str, &str); 1] = [(
    "notice_email",
    "ALTER TABLE circulation_settings ADD COLUMN notice_email TEXT
         CHECK (notice_email IN
                ('first_then_second', 'second_then_first', 'first', 'second', 'both'))",
)];

/// Migration 278: adds that column when the row lacks it.
pub(crate) fn add_notice_email_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &NOTICE_EMAIL_COLUMN)
}

/// What the library asks about its privacy policy and what follows a refusal
/// (docs/specs/opac/privacy-policy-consent.md); empty means Koha's value.
const PRIVACY_CHOICE_COLUMNS: [(&str, &str); 2] = [
    // Whether patrons are asked to accept it (item 2), by the choice's own name.
    (
        "policy_consent",
        "ALTER TABLE circulation_settings ADD COLUMN policy_consent TEXT
         CHECK (policy_consent IN ('not_asked', 'Permissive', 'Enforced'))",
    ),
    // How many days a patron has to change their mind before the account is closed (item 14).
    (
        "unsubscribe_reflection_days",
        "ALTER TABLE circulation_settings ADD COLUMN unsubscribe_reflection_days INTEGER
         CHECK (unsubscribe_reflection_days BETWEEN 0 AND 4294967295)",
    ),
];

/// Adds the columns of those choices that the row lacks (schema.rs,
/// `POLICY_ANSWERS_VERSION`).
pub(crate) fn add_privacy_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PRIVACY_CHOICE_COLUMNS)
}

/// For how long the results of reports are kept (reports.md, "Kept results", item 5), by the
/// choices' own names; empty means the default.
const KEPT_REPORT_COLUMNS: [(&str, &str); 2] = [
    (
        "kept_patron_reports",
        "ALTER TABLE circulation_settings ADD COLUMN kept_patron_reports TEXT
         CHECK (kept_patron_reports IN ('days_7', 'days_15', 'days_30', 'days_60', 'days_90',
                                        'days_180', 'days_365'))",
    ),
    (
        "kept_reports",
        "ALTER TABLE circulation_settings ADD COLUMN kept_reports TEXT
         CHECK (kept_reports IN ('no_limit', 'days_30', 'days_90', 'days_365', 'years_2',
                                 'years_5'))",
    ),
];

/// Adds the columns of those choices that the row lacks.
pub(crate) fn add_kept_report_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &KEPT_REPORT_COLUMNS)
}

/// Adds whether a password the staff set has to be changed (patron-account.md, item 84) when
/// the row lacks it (schema.rs, `STAFF_PASSWORDS_VERSION`).
pub(crate) fn add_staff_password_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "change_staff_password",
            "ALTER TABLE circulation_settings ADD COLUMN change_staff_password INTEGER
             CHECK (change_staff_password IN (0, 1))",
        )],
    )
}

/// Adds the fields that split the loan counts (loan-counts.md, item 5), Koha's names joined
/// by commas, when the row lacks them (schema.rs, `LOAN_COUNTS_VERSION`).
pub(crate) fn add_loan_counts_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "loan_count_fields",
            "ALTER TABLE circulation_settings ADD COLUMN loan_count_fields TEXT
             CHECK (length(loan_count_fields) <= 64)",
        )],
    )
}

/// Whether a payment states its method (migration 285; account.md, item 54); empty means
/// Koha's default, no.
const PAYMENT_METHOD_COLUMN: [(&str, &str); 1] = [(
    "require_payment_method",
    "ALTER TABLE circulation_settings ADD COLUMN require_payment_method INTEGER
         CHECK (require_payment_method IN (0, 1))",
)];

/// Migration 285: adds the column of the choice to require a payment method.
pub(crate) fn add_payment_method_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PAYMENT_METHOD_COLUMN)
}

/// The choices that `elzevir.toml` could already set of the groups "Loans and due dates" and
/// "Enrolment" (migration 290; policy-choices.md, item 29), one column each: Koha's name of
/// the value, or yes and no; empty means the file or Koha's default still gives the value.
const LOAN_COLUMNS: [(&str, &str); 7] = [
    (
        "renewal_base",
        "ALTER TABLE circulation_settings ADD COLUMN renewal_base TEXT
             CHECK (renewal_base IN ('date_due', 'now'))",
    ),
    (
        "automatic_renewal_base",
        "ALTER TABLE circulation_settings ADD COLUMN automatic_renewal_base TEXT
             CHECK (automatic_renewal_base IN ('date_due', 'now'))",
    ),
    (
        "automatic_renewal_notices",
        "ALTER TABLE circulation_settings ADD COLUMN automatic_renewal_notices TEXT
             CHECK (automatic_renewal_notices IN ('preferences', 'never'))",
    ),
    (
        "patrons_control_automatic_renewal",
        "ALTER TABLE circulation_settings ADD COLUMN patrons_control_automatic_renewal INTEGER
             CHECK (patrons_control_automatic_renewal IN (0, 1))",
    ),
    (
        "on_site_checkouts",
        "ALTER TABLE circulation_settings ADD COLUMN on_site_checkouts INTEGER
             CHECK (on_site_checkouts IN (0, 1))",
    ),
    (
        "record_local_use",
        "ALTER TABLE circulation_settings ADD COLUMN record_local_use INTEGER
             CHECK (record_local_use IN (0, 1))",
    ),
    (
        "enrolment_renewal_base",
        "ALTER TABLE circulation_settings ADD COLUMN enrolment_renewal_base TEXT
             CHECK (enrolment_renewal_base IN ('now', 'dateexpiry', 'combination'))",
    ),
];

/// Migration 290: adds each column of the choices the file could already set.
pub(crate) fn add_loan_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &LOAN_COLUMNS)
}

/// The group "Holds" (migration 290; policy-choices.md, item 31), one column each: yes and
/// no, and a whole number; empty means the file or Koha's default still gives the value.
const HOLD_COLUMNS: [(&str, &str); 3] = [
    (
        "patrons_suspend_holds",
        "ALTER TABLE circulation_settings ADD COLUMN patrons_suspend_holds INTEGER
             CHECK (patrons_suspend_holds IN (0, 1))",
    ),
    (
        "expire_waiting_holds",
        "ALTER TABLE circulation_settings ADD COLUMN expire_waiting_holds INTEGER
             CHECK (expire_waiting_holds IN (0, 1))",
    ),
    (
        "total_holds_limit",
        "ALTER TABLE circulation_settings ADD COLUMN total_holds_limit INTEGER
             CHECK (total_holds_limit BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 290: adds each column of the group "Holds".
pub(crate) fn add_hold_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_COLUMNS)
}

/// The checkout rows of the block matrix (migration 292; policy-choices.md, item 32): two
/// yes-or-no columns and Koha's name of what a lost Item does, each empty at first.
const CHECKOUT_BLOCK_COLUMNS: [(&str, &str); 3] = [
    (
        "allow_too_many_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_too_many_override INTEGER
             CHECK (allow_too_many_override IN (0, 1))",
    ),
    (
        "allow_not_for_loan_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_not_for_loan_override INTEGER
             CHECK (allow_not_for_loan_override IN (0, 1))",
    ),
    (
        "lost_item_checkout",
        "ALTER TABLE circulation_settings ADD COLUMN lost_item_checkout TEXT
             CHECK (lost_item_checkout IN ('confirm', 'alert', 'nothing'))",
    ),
];

/// Migration 292: adds each checkout column of the block matrix.
pub(crate) fn add_checkout_block_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &CHECKOUT_BLOCK_COLUMNS)
}

/// The check-in rows of the block matrix (migration 292; policy-choices.md, item 33), each
/// column empty at first.
const CHECKIN_BLOCK_COLUMNS: [(&str, &str); 2] = [
    (
        "block_withdrawn_returns",
        "ALTER TABLE circulation_settings ADD COLUMN block_withdrawn_returns INTEGER
             CHECK (block_withdrawn_returns IN (0, 1))",
    ),
    (
        "block_lost_returns",
        "ALTER TABLE circulation_settings ADD COLUMN block_lost_returns INTEGER
             CHECK (block_lost_returns IN (0, 1))",
    ),
];

/// Migration 292: adds each check-in column of the block matrix.
pub(crate) fn add_checkin_block_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &CHECKIN_BLOCK_COLUMNS)
}

/// The patron rows of the block matrix (migration 292; policy-choices.md, item 34), each
/// column empty at first.
const PATRON_BLOCK_COLUMNS: [(&str, &str); 2] = [
    (
        "overdues_block_checkout",
        "ALTER TABLE circulation_settings ADD COLUMN overdues_block_checkout TEXT
             CHECK (overdues_block_checkout IN ('noblock', 'confirmation', 'block'))",
    ),
    (
        "restriction_blocks_renewing",
        "ALTER TABLE circulation_settings ADD COLUMN restriction_blocks_renewing INTEGER
             CHECK (restriction_blocks_renewing IN (0, 1))",
    ),
];

/// The row of an Item on loan to another patron (migration 292; policy-choices.md, item 35),
/// empty at first.
const AUTO_RETURN_COLUMN: [(&str, &str); 1] = [(
    "auto_return_checked_out",
    "ALTER TABLE circulation_settings ADD COLUMN auto_return_checked_out INTEGER
         CHECK (auto_return_checked_out IN (0, 1))",
)];

/// The choices about the money of a lost Item (migration 304; policy-choices.md, item 37),
/// each empty at first.
const LOST_ITEM_COLUMNS: [(&str, &str); 4] = [
    (
        "charge_lost_items",
        "ALTER TABLE circulation_settings ADD COLUMN charge_lost_items INTEGER
             CHECK (charge_lost_items IN (0, 1))",
    ),
    (
        "forgive_lost_item_fine",
        "ALTER TABLE circulation_settings ADD COLUMN forgive_lost_item_fine INTEGER
             CHECK (forgive_lost_item_fine IN (0, 1))",
    ),
    (
        "lost_refund_days",
        "ALTER TABLE circulation_settings ADD COLUMN lost_refund_days INTEGER
             CHECK (lost_refund_days BETWEEN 0 AND 4294967295)",
    ),
    (
        "paid_lost_refund_days",
        "ALTER TABLE circulation_settings ADD COLUMN paid_lost_refund_days INTEGER
             CHECK (paid_lost_refund_days BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 304: adds the columns of the choices about the money of a lost Item.
pub(crate) fn add_lost_item_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &LOST_ITEM_COLUMNS)
}

/// Whether credits pay by themselves (migration 304; policy-choices.md, item 38), empty at
/// first.
const AUTO_CREDITS_COLUMN: [(&str, &str); 1] = [(
    "auto_use_credits",
    "ALTER TABLE circulation_settings ADD COLUMN auto_use_credits INTEGER
         CHECK (auto_use_credits IN (0, 1))",
)];

/// Migration 304: adds the column of the credits that pay by themselves.
pub(crate) fn add_auto_credits_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &AUTO_CREDITS_COLUMN)
}

/// The row of a title already on loan to the patron (migration 310; policy-choices.md, item
/// 39), empty at first.
const SEVERAL_COPIES_COLUMN: [(&str, &str); 1] = [(
    "allow_several_copies",
    "ALTER TABLE circulation_settings ADD COLUMN allow_several_copies INTEGER
         CHECK (allow_several_copies IN (0, 1))",
)];

/// Migration 310: adds the column of a title already on loan to the patron.
pub(crate) fn add_several_copies_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &SEVERAL_COPIES_COLUMN)
}

/// Whether the check-in fills the hold by itself (migration 310; policy-choices.md, item
/// 40), empty at first.
const FILL_HOLDS_COLUMN: [(&str, &str); 1] = [(
    "fill_holds_at_checkin",
    "ALTER TABLE circulation_settings ADD COLUMN fill_holds_at_checkin INTEGER
         CHECK (fill_holds_at_checkin IN (0, 1))",
)];

/// Migration 310: adds the column of holds filled at check-in.
pub(crate) fn add_fill_holds_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &FILL_HOLDS_COLUMN)
}

/// What may be held (migration 310; policy-choices.md, item 41), empty at first.
const HOLD_SUBJECT_COLUMNS: [(&str, &str); 2] = [
    (
        "holds_on_damaged_items",
        "ALTER TABLE circulation_settings ADD COLUMN holds_on_damaged_items INTEGER
             CHECK (holds_on_damaged_items IN (0, 1))",
    ),
    (
        "holds_on_own_loans",
        "ALTER TABLE circulation_settings ADD COLUMN holds_on_own_loans INTEGER
             CHECK (holds_on_own_loans IN (0, 1))",
    ),
];

/// Migration 310: adds the columns of what may be held.
pub(crate) fn add_hold_subject_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_SUBJECT_COLUMNS)
}

/// Migration 355: adds whether the OPAC is closed for maintenance (maintenance.md, item 1) to
/// the row of the OPAC, when it lacks the column.
pub(crate) fn add_maintenance_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('opac_account_settings')
                         WHERE name = 'maintenance')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE opac_account_settings ADD COLUMN maintenance INTEGER
             CHECK (maintenance IN (0, 1))",
        )?;
    }
    Ok(())
}

/// Migration 292: adds the column of the Items on loan to another patron.
pub(crate) fn add_auto_return_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &AUTO_RETURN_COLUMN)
}

/// Migration 292: adds each patron column of the block matrix.
pub(crate) fn add_patron_block_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PATRON_BLOCK_COLUMNS)
}

/// The hold for who suggested a purchase (migration 293; suggestions.md, item 24a);
/// empty means Koha's value.
const SUGGESTER_HOLD_COLUMN: (&str, &str) = (
    "hold_for_suggester",
    "ALTER TABLE circulation_settings ADD COLUMN hold_for_suggester INTEGER
         CHECK (hold_for_suggester IN (0, 1))",
);

/// Migration 293: adds the column of the hold for who suggested a purchase.
pub(crate) fn add_suggester_hold_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &[SUGGESTER_HOLD_COLUMN])
}

/// Whether who grew past the ages of their category goes to the next one by itself
/// (category-ages.md, item 16); empty means Koha's default, no.
const AGE_MOVE_COLUMN: [(&str, &str); 1] = [(
    "category_change_by_age",
    "ALTER TABLE circulation_settings ADD COLUMN category_change_by_age INTEGER
         CHECK (category_change_by_age IN (0, 1))",
)];

/// Migration 306: adds that column when the row lacks it.
pub(crate) fn add_age_move_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &AGE_MOVE_COLUMN)
}

/// Whether a change of category charges the enrolment fee of the new one
/// (enrolment-fee.md, item 6); empty means Koha's default, yes.
const ENROLMENT_FEE_COLUMN: [(&str, &str); 1] = [(
    "fee_on_category_change",
    "ALTER TABLE circulation_settings ADD COLUMN fee_on_category_change INTEGER
         CHECK (fee_on_category_change IN (0, 1))",
)];

/// Migration 322: adds that column when the row lacks it.
pub(crate) fn add_enrolment_fee_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &ENROLMENT_FEE_COLUMN)
}

/// Migration 224: adds each ceiling's column that the row lacks, so that a step run again
/// on a schema that already has them changes nothing.
pub(crate) fn add_debt_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DEBT_COLUMNS)
}

/// Migration 226: adds each debt row's column of the block matrix that the row lacks.
pub(crate) fn add_block_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &BLOCK_COLUMNS)
}

/// Closed days in the pickup of a hold (migration 317; policy-choices.md, item 43), empty at first.
const HOLD_CLOSED_DAYS_COLUMNS: [(&str, &str); 2] = [
    (
        "pickup_skips_closed_days",
        "ALTER TABLE circulation_settings ADD COLUMN pickup_skips_closed_days INTEGER
             CHECK (pickup_skips_closed_days IN (0, 1))",
    ),
    (
        "expire_holds_on_closed_days",
        "ALTER TABLE circulation_settings ADD COLUMN expire_holds_on_closed_days INTEGER
             CHECK (expire_holds_on_closed_days IN (0, 1))",
    ),
];

/// Migration 317: adds the columns of the choices above.
pub(crate) fn add_hold_closed_days_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_CLOSED_DAYS_COLUMNS)
}

/// The end of an overdue restriction and the automatic renewal of who owes (migration 317; policy-choices.md, item 44), empty at first.
const OVERDUE_ENDS_COLUMNS: [(&str, &str); 2] = [
    (
        "debt_blocks_automatic_renewal",
        "ALTER TABLE circulation_settings ADD COLUMN debt_blocks_automatic_renewal INTEGER
             CHECK (debt_blocks_automatic_renewal IN (0, 1))",
    ),
    (
        "overdue_restriction_end",
        "ALTER TABLE circulation_settings ADD COLUMN overdue_restriction_end TEXT
             CHECK (overdue_restriction_end IN
                 ('no', 'when_no_overdue', 'when_no_overdue_causing_debarment'))",
    ),
];

/// Migration 317: adds the columns of the choices above.
pub(crate) fn add_overdue_ends_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &OVERDUE_ENDS_COLUMNS)
}

/// Renewing a loan whose holds other copies can fill (migration 317; policy-choices.md, item 45), empty at first.
const RENEW_WITH_COPIES_COLUMNS: [(&str, &str); 1] = [(
    "renew_when_copies_fill_holds",
    "ALTER TABLE circulation_settings ADD COLUMN renew_when_copies_fill_holds INTEGER
             CHECK (renew_when_copies_fill_holds IN (0, 1))",
)];

/// Migration 317: adds the columns of the choices above.
pub(crate) fn add_renew_with_copies_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RENEW_WITH_COPIES_COLUMNS)
}

/// What keeps an Item from being withdrawn (migration 317; policy-choices.md, item 46), empty
/// at first.
const BLOCK_WITHDRAWING_COLUMNS: [(&str, &str); 1] = [(
    "block_withdrawing_when",
    "ALTER TABLE circulation_settings ADD COLUMN block_withdrawing_when TEXT
         CHECK (length(block_withdrawing_when) <= 64)",
)];

/// Migration 317: adds the column of the choice above.
pub(crate) fn add_block_withdrawing_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &BLOCK_WITHDRAWING_COLUMNS)
}

/// Lending an Item held for another patron (migration 325; policy-choices.md, item 47), empty at first.
const HELD_ITEMS_COLUMNS: [(&str, &str); 1] = [(
    "allow_held_item_checkout",
    "ALTER TABLE circulation_settings ADD COLUMN allow_held_item_checkout INTEGER
             CHECK (allow_held_item_checkout IN (0, 1))",
)];

/// Migration 325: adds the columns of the choices above.
pub(crate) fn add_held_items_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HELD_ITEMS_COLUMNS)
}

/// Migration 325: the wrong passwords before a wait and the length of a staff session
/// (policy-choices.md, item 48). The session starts at the eight hours it always had, saved
/// as the library's own value: Koha's one day would leave a shared desk open overnight.
pub(crate) fn add_sign_in_columns(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                         WHERE name = 'session_minutes')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE staff_settings ADD COLUMN wrong_passwords_before_wait INTEGER
             CHECK (wrong_passwords_before_wait >= 0);
         ALTER TABLE staff_settings ADD COLUMN session_minutes INTEGER
             CHECK (session_minutes >= 0);
         UPDATE staff_settings SET session_minutes = 480 WHERE id = 1;",
    )
}

/// Migration 380: where a staff session starts (staff-profiles.md, items 58 to 60), empty
/// at first, so Koha's defaults hold and, with no network typed, nothing changes.
pub(crate) fn add_session_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_staff_flags(
        connection,
        &[
            "ask_branch",
            "branch_by_network",
            "branch_only_from_network",
        ],
    )
}

/// Migration 384: which screens of rules open at the branch the session is at
/// (staff-profiles.md, item 61), empty at first, so they open at every branch as they did.
pub(crate) fn add_opening_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_staff_flags(
        connection,
        &[
            "loan_rules_at_session_branch",
            "overdue_notices_at_session_branch",
        ],
    )
}

/// Migration 391: what an account that works at some branches does not do for the others
/// (staff-profiles.md, item 42d), empty at first, so nothing changes.
pub(crate) fn add_own_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_staff_flags(
        connection,
        &["requests_of_own_branches", "transfers_need_every_branch"],
    )
}

/// Migration 396: whether the Items of a branch are changed only by who works there
/// (staff-profiles.md, item 42e), empty at first, so nothing changes.
pub(crate) fn add_kept_items_column(connection: &Connection) -> rusqlite::Result<()> {
    add_staff_flags(connection, &["branches_kept_apart"])
}

/// Whose rules decide a loan and which branch stands for an Item (migration 405;
/// policy-choices.md, item 94), empty at first, which is Koha's default.
const LOAN_BRANCH_COLUMNS: [(&str, &str); 2] = [
    (
        "loan_rules_of",
        "ALTER TABLE circulation_settings ADD COLUMN loan_rules_of TEXT
             CHECK (loan_rules_of IN ('ItemHomeLibrary', 'PatronLibrary', 'PickupLibrary'))",
    ),
    (
        "item_branch",
        "ALTER TABLE circulation_settings ADD COLUMN item_branch TEXT
             CHECK (item_branch IN ('homebranch', 'holdingbranch'))",
    ),
];

/// Migration 405: adds the columns of the choices above.
pub(crate) fn add_loan_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &LOAN_BRANCH_COLUMNS)
}

/// Migration 409: whose rules decide a hold (policy-choices.md, item 96), empty at first, which
/// is Koha's default.
pub(crate) fn add_hold_branch_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "hold_rules_of",
            "ALTER TABLE circulation_settings ADD COLUMN hold_rules_of TEXT
                 CHECK (hold_rules_of IN ('PatronLibrary', 'ItemHomeLibrary'))",
        )],
    )
}

/// Adds to `staff_settings` the yes-or-no columns it lacks.
fn add_staff_flags(connection: &Connection, columns: &[&str]) -> rusqlite::Result<()> {
    for column in columns {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings') WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(&format!(
                "ALTER TABLE staff_settings ADD COLUMN {column} INTEGER CHECK ({column} IN (0, 1))"
            ))?;
        }
    }
    Ok(())
}

/// Whether accounts start with the sounds of the desk (migration 362; policy-choices.md, item
/// 61), empty at first.
pub(crate) fn add_desk_sounds_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                         WHERE name = 'desk_sounds')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE staff_settings ADD COLUMN desk_sounds INTEGER
             CHECK (desk_sounds IN (0, 1));",
    )
}

/// The day the calendars start their weeks on, of the library and of each account (migration
/// 371; policy-choices.md, item 67), empty at first.
pub(crate) fn add_first_weekday_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (table, sql) in [
        (
            "staff_settings",
            "ALTER TABLE staff_settings ADD COLUMN first_weekday TEXT
                 CHECK (first_weekday IN ('0', '1', '2', '3', '4', '5', '6'))",
        ),
        (
            "staff_preferences",
            "ALTER TABLE staff_preferences ADD COLUMN first_weekday TEXT
                 CHECK (first_weekday IN ('0', '1', '2', '3', '4', '5', '6'))",
        ),
    ] {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = 'first_weekday')",
            [table],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// Migration 376: the fields of an Item that a limited account changes (policy-choices.md,
/// item 68), empty at first.
pub(crate) fn add_limited_item_fields_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                         WHERE name = 'limited_item_fields')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE staff_settings ADD COLUMN limited_item_fields TEXT
             CHECK (length(limited_item_fields) <= 256)",
    )
}

/// Whether the catalog shows only the Items of the branch the session is at, of the library
/// and of each account (migration 379; policy-choices.md, item 69), empty at first.
pub(crate) fn add_own_branch_items_columns(connection: &Connection) -> rusqlite::Result<()> {
    for (table, sql) in [
        (
            "staff_settings",
            "ALTER TABLE staff_settings ADD COLUMN own_branch_items INTEGER
                 CHECK (own_branch_items IN (0, 1))",
        ),
        (
            "staff_preferences",
            "ALTER TABLE staff_preferences ADD COLUMN own_branch_items INTEGER
                 CHECK (own_branch_items IN (0, 1))",
        ),
    ] {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = 'own_branch_items')",
            [table],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// Whether the search of the Patrons module suggests patrons (migration 385;
/// policy-choices.md, item 73), empty at first.
pub(crate) fn add_patron_suggestions_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                         WHERE name = 'patron_suggestions')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE staff_settings ADD COLUMN patron_suggestions INTEGER
             CHECK (patron_suggestions IN (0, 1));",
    )
}

/// What is done to a scanned barcode (migration 325; policy-choices.md, item 49), empty at
/// first.
const BARCODE_FILTER_COLUMNS: [(&str, &str); 1] = [(
    "barcode_filter",
    "ALTER TABLE circulation_settings ADD COLUMN barcode_filter TEXT
         CHECK (barcode_filter IN ('OFF', 'whitespace', 'cuecat', 'T-prefix', 'EAN13'))",
)];

/// Migration 325: adds the column of the choice above.
pub(crate) fn add_barcode_filter_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &BARCODE_FILTER_COLUMNS)
}

/// The pickup branch a hold starts with (migration 334; policy-choices.md, item 50), empty
/// at first.
const DEFAULT_PICKUP_COLUMNS: [(&str, &str); 1] = [(
    "default_pickup",
    "ALTER TABLE circulation_settings ADD COLUMN default_pickup TEXT
         CHECK (default_pickup IN ('loggedinlibrary', 'homebranch', 'holdingbranch'))",
)];

/// Migration 334: adds the column of the choice above.
pub(crate) fn add_default_pickup_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &DEFAULT_PICKUP_COLUMNS)
}

/// The time a hold nobody gave a last day to stays in the queue (migration 339;
/// policy-choices.md, item 51), empty at first.
const HOLD_END_COLUMNS: [(&str, &str); 3] = [
    (
        "default_end",
        "ALTER TABLE circulation_settings ADD COLUMN default_end INTEGER
             CHECK (default_end IN (0, 1))",
    ),
    (
        "default_end_after",
        "ALTER TABLE circulation_settings ADD COLUMN default_end_after INTEGER
             CHECK (default_end_after BETWEEN 0 AND 4294967295)",
    ),
    (
        "default_end_unit",
        "ALTER TABLE circulation_settings ADD COLUMN default_end_unit TEXT
             CHECK (default_end_unit IN ('days', 'weeks', 'months', 'years'))",
    ),
];

/// Migration 339: adds the columns of the choices above, and to each hold the last day it
/// was asked for (holds.md, item 9a). No hold of before has one.
pub(crate) fn add_hold_end_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_END_COLUMNS)?;
    add_hold_column(
        connection,
        "wanted_until",
        "ALTER TABLE holds ADD COLUMN wanted_until TEXT",
    )
}

/// What a patron whose enrolment ended may not do, and the credits in the debt that stops a
/// renewal (migration 344; policy-choices.md, item 53), empty at first.
const EXPIRED_PATRON_COLUMNS: [(&str, &str); 2] = [
    (
        "expired_patron_may_not",
        "ALTER TABLE circulation_settings ADD COLUMN expired_patron_may_not TEXT
             CHECK (length(expired_patron_may_not) <= 64)",
    ),
    (
        "credits_lower_renewal_debt",
        "ALTER TABLE circulation_settings ADD COLUMN credits_lower_renewal_debt INTEGER
             CHECK (credits_lower_renewal_debt IN (0, 1))",
    ),
];

/// Migration 344: adds the columns of the choices above.
pub(crate) fn add_expired_patron_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &EXPIRED_PATRON_COLUMNS)
}

/// Whether the desk may mark one loan to renew itself (migration 344; policy-choices.md,
/// item 54), empty at first.
const STAFF_SET_AUTOMATIC_COLUMN: [(&str, &str); 1] = [(
    "staff_set_automatic_renewal",
    "ALTER TABLE circulation_settings ADD COLUMN staff_set_automatic_renewal INTEGER
         CHECK (staff_set_automatic_renewal IN (0, 1))",
)];

/// Migration 344: adds the column of the choice above.
pub(crate) fn add_staff_set_automatic_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &STAFF_SET_AUTOMATIC_COLUMN)
}

/// Whether paying the fine renews the loan (migration 344; policy-choices.md, item 55), empty
/// at first.
const RENEW_WHEN_PAID_COLUMN: [(&str, &str); 1] = [(
    "renew_when_fine_is_paid",
    "ALTER TABLE circulation_settings ADD COLUMN renew_when_fine_is_paid INTEGER
         CHECK (renew_when_fine_is_paid IN (0, 1))",
)];

/// Migration 344: adds the column of the choice above.
pub(crate) fn add_renew_when_paid_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RENEW_WHEN_PAID_COLUMN)
}

/// The holds for a later day (migration 339; policy-choices.md, item 52), empty at first.
const LATER_HOLD_COLUMNS: [(&str, &str); 5] = [
    (
        "later_day",
        "ALTER TABLE circulation_settings ADD COLUMN later_day INTEGER
             CHECK (later_day IN (0, 1))",
    ),
    (
        "patrons_choose_later_day",
        "ALTER TABLE circulation_settings ADD COLUMN patrons_choose_later_day INTEGER
             CHECK (patrons_choose_later_day IN (0, 1))",
    ),
    (
        "required_days",
        "ALTER TABLE circulation_settings ADD COLUMN required_days TEXT
             CHECK (required_days IN ('OFF', 'start', 'end', 'both'))",
    ),
    (
        "count_days_ahead",
        "ALTER TABLE circulation_settings ADD COLUMN count_days_ahead INTEGER
             CHECK (count_days_ahead BETWEEN 0 AND 4294967295)",
    ),
    (
        "later_day_blocks_renewal",
        "ALTER TABLE circulation_settings ADD COLUMN later_day_blocks_renewal INTEGER
             CHECK (later_day_blocks_renewal IN (0, 1))",
    ),
];

/// Migration 339: adds the columns of the choices above, and to each hold the day it enters
/// the queue (holds.md, item 3b). Every hold of before is in it already.
pub(crate) fn add_later_hold_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &LATER_HOLD_COLUMNS)?;
    add_hold_column(
        connection,
        "starts_on",
        "ALTER TABLE holds ADD COLUMN starts_on TEXT",
    )
}

/// The notes the patrons write on their holds (migration 351; policy-choices.md, item 57),
/// empty at first.
const PATRON_NOTE_COLUMNS: [(&str, &str); 1] = [(
    "patron_notes",
    "ALTER TABLE circulation_settings ADD COLUMN patron_notes INTEGER
         CHECK (patron_notes IN (0, 1))",
)];

/// Migration 351: adds the column of the choice above, and to each hold its note (holds.md,
/// item 7a). No hold of before has one.
pub(crate) fn add_hold_note_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PATRON_NOTE_COLUMNS)?;
    add_hold_column(connection, "note", "ALTER TABLE holds ADD COLUMN note TEXT")
}

/// Whether a hold filled at a terminal waits for the staff (migration 357; policy-choices.md, item 59), empty at first.
const TERMINAL_HOLDS_COLUMNS: [(&str, &str); 1] = [(
    "terminal_holds_wait",
    "ALTER TABLE circulation_settings ADD COLUMN terminal_holds_wait INTEGER
         CHECK (terminal_holds_wait IN (0, 1))",
)];

/// Migration 357: adds the column of the choice above.
pub(crate) fn add_terminal_holds_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &TERMINAL_HOLDS_COLUMNS)
}

/// Whether the staff may place a hold against the rules (migration 363; policy-choices.md,
/// item 59), empty at first.
const HOLD_OVERRIDE_COLUMNS: [(&str, &str); 1] = [(
    "allow_hold_policy_override",
    "ALTER TABLE circulation_settings ADD COLUMN allow_hold_policy_override INTEGER
         CHECK (allow_hold_policy_override IN (0, 1))",
)];

/// Migration 363: adds the column of the choice above.
pub(crate) fn add_hold_override_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_OVERRIDE_COLUMNS)
}

/// Whether the Item of an expired hold goes to the next one (migration 363;
/// policy-choices.md, item 63), empty at first.
const PASS_ON_COLUMNS: [(&str, &str); 1] = [(
    "pass_expired_hold_on",
    "ALTER TABLE circulation_settings ADD COLUMN pass_expired_hold_on INTEGER
         CHECK (pass_expired_hold_on IN (0, 1))",
)];

/// Migration 363: adds the column of the choice above, and to each hold the day the run gave
/// it the Item of an expired one (holds.md, item 18b). No hold of before has one.
pub(crate) fn add_pass_on_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PASS_ON_COLUMNS)?;
    add_hold_column(
        connection,
        "passed_on",
        "ALTER TABLE holds ADD COLUMN passed_on TEXT",
    )
}

/// Whether the slip of a hold is printed at once (migration 363; policy-choices.md, item 64), empty at first.
const PRINT_SLIP_COLUMNS: [(&str, &str); 1] = [(
    "print_slip_when_set_aside",
    "ALTER TABLE circulation_settings ADD COLUMN print_slip_when_set_aside INTEGER
         CHECK (print_slip_when_set_aside IN (0, 1))",
)];

/// Migration 363: adds the column of the choice above.
pub(crate) fn add_print_slip_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PRINT_SLIP_COLUMNS)
}

/// Whether holds are placed on several titles in one step (migration 370; policy-choices.md, item 65), empty at first.
const SEVERAL_TITLES_COLUMNS: [(&str, &str); 1] = [(
    "several_titles",
    "ALTER TABLE circulation_settings ADD COLUMN several_titles INTEGER
         CHECK (several_titles IN (0, 1))",
)];

/// Migration 370: adds the column of the choice above.
pub(crate) fn add_several_titles_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &SEVERAL_TITLES_COLUMNS)
}

/// What on-site loans count for and become (migration 390;
/// policy-choices.md, items 77 and 78), empty at first.
const ON_SITE_LOANS_COLUMNS: [(&str, &str); 2] = [
    (
        "on_site_counts_in_limit",
        "ALTER TABLE circulation_settings ADD COLUMN on_site_counts_in_limit INTEGER
             CHECK (on_site_counts_in_limit IN (0, 1))",
    ),
    (
        "switch_on_site",
        "ALTER TABLE circulation_settings ADD COLUMN switch_on_site INTEGER
             CHECK (switch_on_site IN (0, 1))",
    ),
];

/// Migration 390: adds the columns above.
pub(crate) fn add_on_site_loans_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &ON_SITE_LOANS_COLUMNS)
}

/// Who uses the library on site and the box kept (migration 394;
/// policy-choices.md, items 81 and 82), empty at first.
const ON_SITE_USE_COLUMNS: [(&str, &str); 2] = [
    (
        "on_site_when_blocked",
        "ALTER TABLE circulation_settings ADD COLUMN on_site_when_blocked INTEGER
             CHECK (on_site_when_blocked IN (0, 1))",
    ),
    (
        "keep_on_site",
        "ALTER TABLE circulation_settings ADD COLUMN keep_on_site INTEGER
             CHECK (keep_on_site IN (0, 1))",
    ),
];

/// Migration 394: adds the columns above.
pub(crate) fn add_on_site_use_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &ON_SITE_USE_COLUMNS)
}

/// What the desk does when the patron is younger than the Work's audience (migration 397;
/// policy-choices.md, item 85), empty at first.
const YOUNGER_THAN_AUDIENCE_COLUMN: [(&str, &str); 1] = [(
    "younger_than_audience",
    "ALTER TABLE circulation_settings ADD COLUMN younger_than_audience TEXT
         CHECK (younger_than_audience IN ('noblock', 'confirmation', 'block'))",
)];

/// Migration 397: adds the column of the choice above.
pub(crate) fn add_younger_than_audience_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &YOUNGER_THAN_AUDIENCE_COLUMN)
}

/// Whether a title the patron had before is asked about, and how long ago (migration 400;
/// policy-choices.md, items 89 and 90), empty at first.
const PREVIOUS_LOAN_COLUMNS: [(&str, &str); 2] = [
    (
        "ask_previous_loan",
        "ALTER TABLE circulation_settings ADD COLUMN ask_previous_loan TEXT
             CHECK (ask_previous_loan IN ('hardno', 'hardyes'))",
    ),
    (
        "previous_loan_days",
        "ALTER TABLE circulation_settings ADD COLUMN previous_loan_days INTEGER
             CHECK (previous_loan_days >= 0)",
    ),
];

/// Migration 400: adds the columns above.
pub(crate) fn add_previous_loan_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PREVIOUS_LOAN_COLUMNS)
}

/// What the library chooses for its self-service terminals (migration 411;
/// docs/specs/circulation/sip2.md, items 44 to 48), empty at first.
const TERMINAL_COLUMNS: [(&str, &str); 5] = [
    (
        "terminal_lends_held_items",
        "ALTER TABLE circulation_settings ADD COLUMN terminal_lends_held_items TEXT
             CHECK (terminal_lends_held_items IN ('none', 'queue', 'all'))",
    ),
    (
        "terminal_lends_lent_items",
        "ALTER TABLE circulation_settings ADD COLUMN terminal_lends_lent_items INTEGER
             CHECK (terminal_lends_lent_items IN (0, 1))",
    ),
    (
        "terminal_asks_to_cancel",
        "ALTER TABLE circulation_settings ADD COLUMN terminal_asks_to_cancel TEXT
             CHECK (terminal_asks_to_cancel IN ('no', 'set_aside', 'every'))",
    ),
    (
        "terminal_tells_messages",
        "ALTER TABLE circulation_settings ADD COLUMN terminal_tells_messages INTEGER
             CHECK (terminal_tells_messages IN (0, 1))",
    ),
    (
        "terminal_tells_location",
        "ALTER TABLE circulation_settings ADD COLUMN terminal_tells_location INTEGER
             CHECK (terminal_tells_location IN (0, 1))",
    ),
];

/// Migration 411: adds the columns above.
pub(crate) fn add_terminal_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &TERMINAL_COLUMNS)
}

/// Whether holds are placed on several Items of a title in one step (migration 370; policy-choices.md, item 66), empty at first.
const SEVERAL_ITEMS_COLUMNS: [(&str, &str); 1] = [(
    "several_items",
    "ALTER TABLE circulation_settings ADD COLUMN several_items INTEGER
         CHECK (several_items IN (0, 1))",
)];

/// Migration 370: adds the column of the choice above.
pub(crate) fn add_several_items_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &SEVERAL_ITEMS_COLUMNS)
}

/// The choices about the fees of holds (migration 383; policy-choices.md, item 71), empty at
/// first.
const HOLD_FEE_COLUMNS: [(&str, &str); 2] = [
    (
        "hold_fee_mode",
        "ALTER TABLE circulation_settings ADD COLUMN hold_fee_mode TEXT
             CHECK (hold_fee_mode IN ('not_always', 'any_time_is_placed',
                                      'any_time_is_collected'))",
    ),
    (
        "title_hold_fee",
        "ALTER TABLE circulation_settings ADD COLUMN title_hold_fee TEXT
             CHECK (title_hold_fee IN ('highest', 'lowest', 'most_common'))",
    ),
];

/// Migration 383: adds the columns of the choices above.
pub(crate) fn add_hold_fee_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLD_FEE_COLUMNS)
}

/// How many holds for each Item a queue has before it is long (migration 386; policy-choices.md, item 74), empty at first.
const HOLDS_PER_ITEM_COLUMNS: [(&str, &str); 1] = [(
    "holds_per_item",
    "ALTER TABLE circulation_settings ADD COLUMN holds_per_item INTEGER
         CHECK (holds_per_item BETWEEN 0 AND 4294967295)",
)];

/// Migration 386: adds the column of the choice above.
pub(crate) fn add_holds_per_item_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &HOLDS_PER_ITEM_COLUMNS)
}

/// The choices about offline desks (migration 387; policy-choices.md, items 75 and 76), empty
/// at first.
const OFFLINE_COLUMNS: [(&str, &str); 2] = [
    (
        "offline_oldest_days",
        "ALTER TABLE circulation_settings ADD COLUMN offline_oldest_days INTEGER
             CHECK (offline_oldest_days BETWEEN 0 AND 4294967295)",
    ),
    (
        "offline_payments",
        "ALTER TABLE circulation_settings ADD COLUMN offline_payments INTEGER
             CHECK (offline_payments IN (0, 1))",
    ),
];

/// Migration 387: adds the columns of the choices above.
pub(crate) fn add_offline_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &OFFLINE_COLUMNS)
}

/// The choices about the fees of loans (migration 389; policy-choices.md, item 79), empty at
/// first.
const RENTAL_FEE_COLUMNS: [(&str, &str); 3] = [
    (
        "rental_skips_closed_days",
        "ALTER TABLE circulation_settings ADD COLUMN rental_skips_closed_days INTEGER
             CHECK (rental_skips_closed_days IN (0, 1))",
    ),
    (
        "confirm_rental_fee",
        "ALTER TABLE circulation_settings ADD COLUMN confirm_rental_fee INTEGER
             CHECK (confirm_rental_fee IN (0, 1))",
    ),
    (
        "list_asks_debt_once",
        "ALTER TABLE circulation_settings ADD COLUMN list_asks_debt_once INTEGER
             CHECK (list_asks_debt_once IN (0, 1))",
    ),
];

/// Migration 389: adds the columns of the choices above.
pub(crate) fn add_rental_fee_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RENTAL_FEE_COLUMNS)
}

/// Whether anyone reads the catalog and whether patrons have accounts (migration 395;
/// docs/specs/opac/closed-catalog.md, items 1 and 9), empty at first.
const CLOSED_CATALOG_COLUMNS: [(&str, &str); 2] = [
    (
        "public_catalog",
        "ALTER TABLE opac_account_settings ADD COLUMN public_catalog INTEGER
         CHECK (public_catalog IN (0, 1))",
    ),
    (
        "patron_accounts",
        "ALTER TABLE opac_account_settings ADD COLUMN patron_accounts INTEGER
         CHECK (patron_accounts IN (0, 1))",
    ),
];

/// Migration 395: adds the columns of the choices above.
pub(crate) fn add_closed_catalog_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(connection, "opac_account_settings", &CLOSED_CATALOG_COLUMNS)
}

/// The choices about the cash register (migration 398; policy-choices.md, items 86 and 87),
/// empty at first.
const CASH_COLUMNS: [(&str, &str); 2] = [
    (
        "difference_closed_alone",
        "ALTER TABLE circulation_settings ADD COLUMN difference_closed_alone INTEGER
             CHECK (difference_closed_alone >= -1)",
    ),
    (
        "require_cash_session",
        "ALTER TABLE circulation_settings ADD COLUMN require_cash_session INTEGER
             CHECK (require_cash_session IN (0, 1))",
    ),
];

/// Migration 398: adds the columns of the choices above.
pub(crate) fn add_cash_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &CASH_COLUMNS)
}

/// Whether patrons renew and place holds from the OPAC (migration 399;
/// docs/specs/opac/patron-account.md, items 20a and 23d), empty at first.
const ACCOUNT_SERVICES_COLUMNS: [(&str, &str); 2] = [
    (
        "renewals",
        "ALTER TABLE opac_account_settings ADD COLUMN renewals INTEGER
         CHECK (renewals IN (0, 1))",
    ),
    (
        "hold_requests",
        "ALTER TABLE opac_account_settings ADD COLUMN hold_requests INTEGER
         CHECK (hold_requests IN (0, 1))",
    ),
];

/// Migration 399: adds the columns of the choices above.
pub(crate) fn add_account_services_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &ACCOUNT_SERVICES_COLUMNS,
    )
}

/// The choices about receipts (migration 403; policy-choices.md, items 91 to 93), empty at
/// first.
const RECEIPT_COLUMNS: [(&str, &str); 3] = [
    (
        "receipt_numbering",
        "ALTER TABLE circulation_settings ADD COLUMN receipt_numbering TEXT
             CHECK (receipt_numbering IN ('line', 'incremental', 'annual', 'branchyyyymmincr'))",
    ),
    (
        "numbered_credits",
        "ALTER TABLE circulation_settings ADD COLUMN numbered_credits TEXT
             CHECK (length(numbered_credits) <= 200)",
    ),
    (
        "open_receipt_after_payment",
        "ALTER TABLE circulation_settings ADD COLUMN open_receipt_after_payment INTEGER
             CHECK (open_receipt_after_payment IN (0, 1))",
    ),
];

/// Migration 403: adds the columns of the choices above.
pub(crate) fn add_receipt_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RECEIPT_COLUMNS)
}

/// Migration 406: what patrons type to sign in on the OPAC, empty at first
/// (docs/specs/opac/patron-account.md, item 5a).
pub(crate) fn add_sign_in_with_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "sign_in_with",
            "ALTER TABLE opac_account_settings ADD COLUMN sign_in_with TEXT
             CHECK (sign_in_with IN ('cardnumber', 'cardnumber_or_email',
                                     'cardnumber_or_id_number', 'any'))",
        )],
    )
}

/// Adds the column `name` to the holds with `statement`, unless it is already there.
fn add_hold_column(connection: &Connection, name: &str, statement: &str) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('holds') WHERE name = ?1)",
        [name],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(statement)?;
    }
    Ok(())
}

/// Migration 325: whether the periodic run leaves the overdue Items of a patron category
/// alone (account.md, item 25a). No category starts so, as in Koha.
pub(crate) fn add_long_overdue_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_categories')
                         WHERE name = 'long_overdue_spared')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE patron_categories ADD COLUMN long_overdue_spared INTEGER NOT NULL
             DEFAULT 0 CHECK (long_overdue_spared IN (0, 1));",
    )
}

/// Adds each of `columns` that `circulation_settings` lacks.
pub(crate) fn add_missing(
    connection: &Connection,
    columns: &[(&str, &str)],
) -> rusqlite::Result<()> {
    add_missing_to(connection, "circulation_settings", columns)
}

/// Adds the `columns` that `table` lacks, each with its statement.
fn add_missing_to(
    connection: &Connection,
    table: &str,
    columns: &[(&str, &str)],
) -> rusqlite::Result<()> {
    for (column, sql) in columns.iter().copied() {
        let present: bool = connection.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info(?1) WHERE name = ?2)",
            [table, column],
            |row| row.get(0),
        )?;
        if !present {
            connection.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// The value `choice`'s column holds: `NULL` empties it.
fn stored(choice: Choice, value: Option<ChoiceValue>) -> rusqlite::types::Value {
    use elzevir_data::policy_choice::ChoiceType;
    use rusqlite::types::Value;
    match value {
        None => Value::Null,
        Some(ChoiceValue::Boolean(on)) => Value::Integer(i64::from(on)),
        Some(ChoiceValue::MoneyLimit(limit)) => Value::Integer(crate::policy::money_column(limit)),
        Some(ChoiceValue::Option(name)) => Value::Text(name.0.to_owned()),
        Some(ChoiceValue::WholeNumber(number)) => Value::Integer(i64::from(number)),
        // `check` has kept the set to the choice's own values, written in their order.
        Some(ChoiceValue::OptionSet(set)) => Value::Text(match choice.0.info().value {
            ChoiceType::OptionSet { values, .. } => set.text(values),
            _ => set.names().join(","),
        }),
    }
}

/// The row's table of a choice, by its domain (ADR 0021, item 4).
const fn table(domain: ChoiceDomain) -> &'static str {
    match domain {
        ChoiceDomain::Circulation => "circulation_settings",
        ChoiceDomain::Opac => "opac_account_settings",
        ChoiceDomain::Catalog => "catalog_settings",
        ChoiceDomain::Staff => "staff_settings",
    }
}

/// The column of one of the two choices of how long the results of reports stay.
const fn kept_column(choice: ChoiceKey) -> &'static str {
    if matches!(choice, ChoiceKey::KeptPatronReports) {
        "kept_patron_reports"
    } else {
        "kept_reports"
    }
}

/// The column that holds the choice in its domain's row.
#[expect(clippy::too_many_lines, reason = "one match arm per choice")]
const fn column(choice: ChoiceKey) -> &'static str {
    match choice {
        ChoiceKey::ReturnBeforeExpiry => "return_before_expiry",
        ChoiceKey::CheckoutDebtLimit => "checkout_debt_limit",
        ChoiceKey::RenewalDebtLimit => "renewal_debt_limit",
        ChoiceKey::HoldDebtLimit => "hold_debt_limit",
        ChoiceKey::OverdueFineCap => "overdue_fine_cap",
        ChoiceKey::RequirePaymentMethod => "require_payment_method",
        ChoiceKey::AllowFineOverride => "allow_fine_override",
        ChoiceKey::AllFinesNeedOverride => "all_fines_need_override",
        ChoiceKey::AllowTooManyOverride => "allow_too_many_override",
        ChoiceKey::AllowHoldPolicyOverride => "allow_hold_policy_override",
        ChoiceKey::AllowNotForLoanOverride => "allow_not_for_loan_override",
        ChoiceKey::LostItemCheckout => "lost_item_checkout",
        ChoiceKey::AutoReturnCheckedOut => "auto_return_checked_out",
        ChoiceKey::ChargeLostItems => "charge_lost_items",
        ChoiceKey::ForgiveLostItemFine => "forgive_lost_item_fine",
        ChoiceKey::LostRefundDays => "lost_refund_days",
        ChoiceKey::PaidLostRefundDays => "paid_lost_refund_days",
        ChoiceKey::AutoUseCredits => "auto_use_credits",
        ChoiceKey::AllowSeveralCopies => "allow_several_copies",
        ChoiceKey::FillHoldsAtCheckin => "fill_holds_at_checkin",
        ChoiceKey::HoldsOnDamagedItems => "holds_on_damaged_items",
        ChoiceKey::HoldsOnOwnLoans => "holds_on_own_loans",
        ChoiceKey::PickupWhereOnShelf => "pickup_where_on_shelf",
        ChoiceKey::PickupSkipsClosedDays => "pickup_skips_closed_days",
        ChoiceKey::ExpireHoldsOnClosedDays => "expire_holds_on_closed_days",
        ChoiceKey::DebtBlocksAutomaticRenewal => "debt_blocks_automatic_renewal",
        ChoiceKey::RenewWhenCopiesFillHolds => "renew_when_copies_fill_holds",
        ChoiceKey::AllowHeldItemCheckout => "allow_held_item_checkout",
        ChoiceKey::BarcodeFilter => "barcode_filter",
        ChoiceKey::DefaultPickup => "default_pickup",
        ChoiceKey::DefaultEnd => "default_end",
        ChoiceKey::DefaultEndAfter => "default_end_after",
        ChoiceKey::DefaultEndUnit => "default_end_unit",
        ChoiceKey::LaterDay => "later_day",
        ChoiceKey::PatronNotes => "patron_notes",
        ChoiceKey::HoldFeeMode => "hold_fee_mode",
        ChoiceKey::RentalSkipsClosedDays => "rental_skips_closed_days",
        ChoiceKey::ConfirmRentalFee => "confirm_rental_fee",
        ChoiceKey::ListAsksDebtOnce => "list_asks_debt_once",
        ChoiceKey::TitleHoldFee => "title_hold_fee",
        ChoiceKey::HoldsPerItem => "holds_per_item",
        ChoiceKey::OnSiteCountsInLimit => "on_site_counts_in_limit",
        ChoiceKey::SwitchOnSite => "switch_on_site",
        ChoiceKey::OnSiteWhenBlocked => "on_site_when_blocked",
        ChoiceKey::KeepOnSite => "keep_on_site",
        ChoiceKey::LoanRulesOf => "loan_rules_of",
        ChoiceKey::ItemBranch => "item_branch",
        ChoiceKey::HoldRulesOf => "hold_rules_of",
        ChoiceKey::SeveralItems => "several_items",
        ChoiceKey::OfflineOldestDays => "offline_oldest_days",
        ChoiceKey::OfflinePayments => "offline_payments",
        ChoiceKey::DifferenceClosedAlone => "difference_closed_alone",
        ChoiceKey::RequireCashSession => "require_cash_session",
        ChoiceKey::ReceiptNumbering => "receipt_numbering",
        ChoiceKey::NumberedCredits => "numbered_credits",
        ChoiceKey::OpenReceiptAfterPayment => "open_receipt_after_payment",
        ChoiceKey::SeveralTitles => "several_titles",
        ChoiceKey::PrintSlipWhenSetAside => "print_slip_when_set_aside",
        ChoiceKey::PassExpiredHoldOn => "pass_expired_hold_on",
        ChoiceKey::TerminalHoldsWait => "terminal_holds_wait",
        ChoiceKey::PatronsChooseLaterDay => "patrons_choose_later_day",
        ChoiceKey::RequiredDays => "required_days",
        ChoiceKey::CountDaysAhead => "count_days_ahead",
        ChoiceKey::LaterDayBlocksRenewal => "later_day_blocks_renewal",
        ChoiceKey::ExpiredPatronMayNot => "expired_patron_may_not",
        ChoiceKey::CreditsLowerRenewalDebt => "credits_lower_renewal_debt",
        ChoiceKey::StaffSetAutomaticRenewal => "staff_set_automatic_renewal",
        ChoiceKey::RenewWhenFineIsPaid => "renew_when_fine_is_paid",
        ChoiceKey::BlockWithdrawingWhen => "block_withdrawing_when",
        ChoiceKey::OverdueRestrictionEnd => "overdue_restriction_end",
        ChoiceKey::PatronDetails => "patron_details",
        ChoiceKey::ApproveDetails => "approve_details",
        ChoiceKey::PasswordChange => "password_change",
        ChoiceKey::Maintenance => "maintenance",
        ChoiceKey::PublicCatalog => "public_catalog",
        ChoiceKey::PatronAccounts => "patron_accounts",
        ChoiceKey::Renewals => "renewals",
        ChoiceKey::HoldRequests => "hold_requests",
        ChoiceKey::SignInWith => "sign_in_with",
        ChoiceKey::ProtectSystemAccounts => "protect_system_accounts",
        ChoiceKey::RecordSignIns => "record_sign_ins",
        ChoiceKey::WrongPasswordsBeforeWait => "wrong_passwords_before_wait",
        ChoiceKey::SessionMinutes => "session_minutes",
        ChoiceKey::AskBranch => "ask_branch",
        ChoiceKey::BranchByNetwork => "branch_by_network",
        ChoiceKey::BranchOnlyFromNetwork => "branch_only_from_network",
        ChoiceKey::LoanRulesAtSessionBranch => "loan_rules_at_session_branch",
        ChoiceKey::OverdueNoticesAtSessionBranch => "overdue_notices_at_session_branch",
        ChoiceKey::RequestsOfOwnBranches => "requests_of_own_branches",
        ChoiceKey::TransfersNeedEveryBranch => "transfers_need_every_branch",
        ChoiceKey::BranchesKeptApart => "branches_kept_apart",
        ChoiceKey::DeskSounds => "desk_sounds",
        ChoiceKey::FirstWeekday => "first_weekday",
        ChoiceKey::LimitedItemFields => "limited_item_fields",
        ChoiceKey::OwnBranchItems => "own_branch_items",
        ChoiceKey::PatronSuggestions => "patron_suggestions",
        ChoiceKey::OverduesBlockCheckout => "overdues_block_checkout",
        ChoiceKey::AskPreviousLoan => "ask_previous_loan",
        ChoiceKey::PreviousLoanDays => "previous_loan_days",
        ChoiceKey::YoungerThanAudience => "younger_than_audience",
        ChoiceKey::TerminalLendsHeldItems => "terminal_lends_held_items",
        ChoiceKey::TerminalLendsLentItems => "terminal_lends_lent_items",
        ChoiceKey::TerminalAsksToCancel => "terminal_asks_to_cancel",
        ChoiceKey::TerminalTellsMessages => "terminal_tells_messages",
        ChoiceKey::TerminalTellsLocation => "terminal_tells_location",
        ChoiceKey::RestrictionBlocksRenewing => "restriction_blocks_renewing",
        ChoiceKey::BlockWithdrawnReturns => "block_withdrawn_returns",
        ChoiceKey::BlockLostReturns => "block_lost_returns",
        ChoiceKey::OverduesBlockRenewing => "overdues_block_renewing",
        ChoiceKey::FinesCalendar => "fines_calendar",
        ChoiceKey::FinesIncludeGracePeriod => "fines_include_grace_period",
        ChoiceKey::ChargeFinesOnClosedDays => "charge_fines_on_closed_days",
        ChoiceKey::SuspensionsCalendar => "suspensions_calendar",
        ChoiceKey::CumulativeRestrictionPeriods => "cumulative_restriction_periods",
        ChoiceKey::OverdueNoticeCalendar => "overdue_notice_calendar",
        ChoiceKey::DecreaseLoanHighHolds => "decrease_loan_high_holds",
        ChoiceKey::DecreaseLoanHighHoldsControl => "decrease_loan_high_holds_control",
        ChoiceKey::DecreaseLoanHighHoldsValue => "decrease_loan_high_holds_value",
        ChoiceKey::DecreaseLoanHighHoldsDuration => "decrease_loan_high_holds_duration",
        ChoiceKey::ItemBarcodeFallbackSearch => "item_barcode_fallback_search",
        ChoiceKey::MembershipExpiryDaysNotice => "membership_expiry_days_notice",
        ChoiceKey::HoldReminderDays => "hold_reminder_days",
        ChoiceKey::HoldForSuggester => "hold_for_suggester",
        ChoiceKey::WelcomeEmail => "welcome_email",
        ChoiceKey::PasswordChangeEmail => "password_change_email",
        ChoiceKey::PaymentReceiptEmail => "payment_receipt_email",
        ChoiceKey::NotifyBorrowerDeparture => "notify_borrower_departure",
        ChoiceKey::CardnumberShortest => "cardnumber_shortest",
        ChoiceKey::CardnumberLongest => "cardnumber_longest",
        ChoiceKey::PatronAgeRestriction => "patron_age_restriction",
        ChoiceKey::PatronSelfRegistrationAgeRestriction => {
            "patron_self_registration_age_restriction"
        }
        ChoiceKey::ShowPatronFirstName => "show_patron_first_name",
        ChoiceKey::NoticeEmail => "notice_email",
        ChoiceKey::FeeOnCategoryChange => "fee_on_category_change",
        ChoiceKey::CategoryChangeByAge => "category_change_by_age",
        ChoiceKey::PatronRequiredFields => "patron_required_fields",
        ChoiceKey::PatronHiddenFields => "patron_hidden_fields",
        ChoiceKey::ServiceIdle => "service_idle",
        ChoiceKey::RenewalNotice => "renewal_notice",
        ChoiceKey::HoldPlacedPatronEmail => "hold_placed_patron_email",
        ChoiceKey::HoldPlacedLibraryEmail => "hold_placed_library_email",
        ChoiceKey::PrintNoticesMaxLines => "print_notices_max_lines",
        ChoiceKey::EmailOverduesNoEmail => "email_overdues_no_email",
        ChoiceKey::UseDischarge => "use_discharge",
        ChoiceKey::DischargeOnDateAtOnce => "discharge_on_date_at_once",
        ChoiceKey::PatronFoldedFields => "patron_folded_fields",
        ChoiceKey::DependentPrefillFields => "dependent_prefill_fields",
        ChoiceKey::UpdateExpiryDateOnCategoryChange => "update_expiry_date_on_category_change",
        ChoiceKey::UpdateMessagingPrefsOnCategoryChange => {
            "update_messaging_prefs_on_category_change"
        }
        ChoiceKey::RestrictFailedNotices => "restrict_failed_notices",
        ChoiceKey::PatronChangesPickup => "patron_changes_pickup",
        ChoiceKey::PatronLoanNotes => "patron_loan_notes",
        ChoiceKey::ClaimReturnedChargeFee => "claim_returned_charge_fee",
        ChoiceKey::ClaimReturnedLostValue => "claim_returned_lost_value",
        ChoiceKey::ClaimReturnedTermDays => "claim_returned_term_days",
        ChoiceKey::ClaimReturnedWarningThreshold => "claim_returned_warning_threshold",
        ChoiceKey::CleanUpReturnClaimsDays => "clean_up_return_claims_days",
        ChoiceKey::CanMarkHoldsToPullAsLost => "can_mark_holds_to_pull_as_lost",
        ChoiceKey::UpdateItemWhenLostFromHoldList => "update_item_when_lost_from_hold_list",
        ChoiceKey::UpdateItemLostStatusWhenPaid => "update_item_lost_status_when_paid",
        ChoiceKey::UpdateItemLostStatusWhenWriteoff => "update_item_lost_status_when_writeoff",
        ChoiceKey::PolicyConsent => "policy_consent",
        ChoiceKey::KeptPatronReports | ChoiceKey::KeptReports => kept_column(choice),
        ChoiceKey::UnsubscribeReflectionDays => "unsubscribe_reflection_days",
        ChoiceKey::ChangeStaffPassword => "change_staff_password",
        ChoiceKey::LoanCountFields => "loan_count_fields",
        ChoiceKey::RenewalBase => "renewal_base",
        ChoiceKey::AutomaticRenewalBase => "automatic_renewal_base",
        ChoiceKey::AutomaticRenewalNotices => "automatic_renewal_notices",
        ChoiceKey::PatronsControlAutomaticRenewal => "patrons_control_automatic_renewal",
        ChoiceKey::OnSiteCheckouts => "on_site_checkouts",
        ChoiceKey::RecordLocalUse => "record_local_use",
        ChoiceKey::EnrolmentRenewalBase => "enrolment_renewal_base",
        ChoiceKey::PatronsSuspendHolds => "patrons_suspend_holds",
        ChoiceKey::ExpireWaitingHolds => "expire_waiting_holds",
        ChoiceKey::TotalHoldsLimit => "total_holds_limit",
        ChoiceKey::DecreaseLoanHighHoldsIgnoreStatuses => {
            "decrease_loan_high_holds_ignore_statuses"
        }
    }
}

/// Writes `value` into the choice's column; with `row_version`, only if the row is still
/// at that version. Says whether the row changed.
fn write(
    connection: &Connection,
    choice: Choice,
    value: Option<ChoiceValue>,
    row_version: Option<i64>,
) -> Result<bool, StoreError> {
    // The table and the column are names from above, never text from outside.
    let sql = format!(
        "UPDATE {} SET {} = ?1, row_version = row_version + 1
          WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)",
        table(choice.0.info().domain),
        column(choice.0)
    );
    Ok(connection.execute(&sql, params![stored(choice, value), row_version])? == 1)
}

/// Applies a circulation choices command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CirculationSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    command.check().map_err(refused)?;
    let connection = tx.connection();
    match command {
        CirculationSettingsCommand::Save {
            choice,
            value,
            row_version,
            ..
        } => {
            if !write(connection, *choice, Some(*value), Some(*row_version))? {
                return Err(refused(CirculationSettingsRefusal::Stale));
            }
        }
        CirculationSettingsCommand::Reset {
            choice,
            row_version,
            ..
        } => {
            if !write(connection, *choice, None, Some(*row_version))? {
                return Err(refused(CirculationSettingsRefusal::Stale));
            }
        }
        CirculationSettingsCommand::MigrateKoha { values } => {
            for (choice, value) in values {
                write(connection, *choice, Some(*value), None)?;
            }
        }
        CirculationSettingsCommand::TakeFile {
            values,
            row_version,
        } => {
            // Each write raises the version, so only the first one compares it: all of
            // them are in the command's transaction.
            for (index, (choice, value)) in values.iter().enumerate() {
                let version = (index == 0).then_some(*row_version);
                if !write(connection, *choice, Some(*value), version)? {
                    return Err(refused(CirculationSettingsRefusal::Stale));
                }
            }
        }
        CirculationSettingsCommand::ExceptionReason(change) => {
            crate::desk_exceptions::change(connection, change)?
                .map_err(CirculationSettingsRefusal::ExceptionReason)
                .map_err(refused)?;
        }
    }
    Ok(WriteOutput::CirculationSettings)
}

fn refused(refusal: CirculationSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))
}

fn unavailable(error: &impl std::fmt::Display) -> CirculationSettingsError {
    CirculationSettingsError::Unavailable(error.to_string())
}

/// The open loans and their patrons, counted by how the due date stands to the patron's
/// enrolment end: `>` for those due after it, `=` for those due on it. Read-only.
fn loans_against_enrolment(connection: &Connection, after: bool) -> rusqlite::Result<(u64, u64)> {
    let sql = if after {
        "SELECT count(*), count(DISTINCT l.patron_id) FROM loans l
           JOIN patrons p ON p.id = l.patron_id
          WHERE substr(l.due, 1, 10) > p.expires"
    } else {
        "SELECT count(*), count(DISTINCT l.patron_id) FROM loans l
           JOIN patrons p ON p.id = l.patron_id
          WHERE substr(l.due, 1, 10) = p.expires"
    };
    connection.query_row(sql, [], |row| {
        let count = |index| {
            row.get::<_, i64>(index)
                .map(|n| u64::try_from(n).unwrap_or(0))
        };
        Ok((count(0)?, count(1)?))
    })
}

/// Each open loan, by its patron and whether it is overdue at `at`.
fn open_loans(connection: &Connection, at: jiff::Timestamp) -> rusqlite::Result<Vec<(i64, bool)>> {
    let mut statement = connection.prepare("SELECT patron_id, due FROM loans")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    rows.map(|row| {
        let (patron, due) = row?;
        let due: jiff::Zoned = due.parse().map_err(|error: jiff::Error| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, error.into())
        })?;
        Ok((patron, due.timestamp() < at))
    })
    .collect()
}

/// How many of `loans` a renewal would be refused for overdues under `value`.
///
/// Koha: `C4::Circulation::CanBookBeRenewed` (`overdue`).
fn not_renewing(loans: &[(i64, bool)], value: OverduesBlockRenewing) -> u64 {
    let late: std::collections::BTreeSet<i64> = loans
        .iter()
        .filter(|(_, overdue)| *overdue)
        .map(|(patron, _)| *patron)
        .collect();
    let count = loans
        .iter()
        .filter(|(patron, overdue)| match value {
            OverduesBlockRenewing::Allow => false,
            OverduesBlockRenewing::Block => late.contains(patron),
            OverduesBlockRenewing::BlockItem => *overdue,
        })
        .count();
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// How a debt limit measures what a patron owes.
#[derive(Clone, Copy)]
enum Owing {
    /// The balance: debits less unused credits (Koha: `Koha::Account::balance`, for
    /// `maxoutstanding`, and for `FineNoRenewals` with `FineNoRenewalsIncludeCredits` on).
    Balance,
    /// The debits alone (Koha: `Koha::Account::non_issues_charges`, for `noissuescharge`).
    Debits,
}

/// How many patrons owe, as `owing` measures it, more than `limit` (none when there is
/// no limit). Read-only.
fn patrons_over(connection: &Connection, owing: Owing, limit: MoneyLimit) -> rusqlite::Result<u64> {
    let Some(Money(limit)) = limit.amount() else {
        return Ok(0);
    };
    let sql = match owing {
        Owing::Balance => {
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines
                                    GROUP BY patron_id HAVING sum(outstanding) > ?1)"
        }
        Owing::Debits => {
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines
                                    WHERE debit_type IS NOT NULL
                                    GROUP BY patron_id HAVING sum(outstanding) > ?1)"
        }
    };
    connection
        .query_row(sql, [limit], |row| row.get::<_, i64>(0))
        .map(|n| u64::try_from(n).unwrap_or(0))
}

/// How many patrons already owe `cap` or more in overdue fines, so that their fines no
/// longer grow (Koha: `C4::Overdues::UpdateFine`). Read-only.
fn patrons_at_fine_cap(connection: &Connection, cap: MoneyLimit) -> rusqlite::Result<u64> {
    let Some(Money(cap)) = cap.amount() else {
        return Ok(0);
    };
    connection
        .query_row(
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines WHERE debit_type = ?1
                                    GROUP BY patron_id HAVING sum(outstanding) >= ?2)",
            params![DebitType::Overdue.code(), cap],
            |row| row.get::<_, i64>(0),
        )
        .map(|n| u64::try_from(n).unwrap_or(0))
}

/// The preview of a choice about notices; `None` for a choice without one, and for a value
/// of another type, which `check` refuses before any write.
fn notice_impact(
    connection: &Connection,
    choice: ChoiceKey,
    value: ChoiceValue,
    today: jiff::civil::Date,
) -> rusqlite::Result<Option<Impact>> {
    match (choice, value) {
        (ChoiceKey::MembershipExpiryDaysNotice, ChoiceValue::WholeNumber(days)) => {
            crate::expiry_notices::impact(connection, today, days)
        }
        (ChoiceKey::HoldReminderDays, ChoiceValue::WholeNumber(days)) => {
            crate::hold_reminders::impact(connection, today, days)
        }
        (
            ChoiceKey::HoldPlacedLibraryEmail
            | ChoiceKey::EmailOverduesNoEmail
            | ChoiceKey::PatronLoanNotes,
            ChoiceValue::Boolean(true),
        ) => crate::hold_placed_notices::impact(connection).map(Some),
        (ChoiceKey::PrintNoticesMaxLines, ChoiceValue::WholeNumber(most)) => {
            crate::notices::prints_shortened(connection, most).map(Some)
        }
        (ChoiceKey::RestrictFailedNotices, ChoiceValue::Boolean(true)) => {
            crate::restrictions::impact(connection).map(Some)
        }
        (ChoiceKey::ServiceIdle, ChoiceValue::Option(_)) => Ok(Some(Impact::NextServices)),
        (ChoiceKey::PolicyConsent, ChoiceValue::Option(name)) if name.0 != "not_asked" => {
            crate::policy_answers::impact(connection).map(Some)
        }
        // A value of another type: `check` refuses it before any write.
        (_, _) => Ok(None),
    }
}

/// The patrons with a password and those without one, who are not anonymized.
fn sign_in_counts(connection: &Connection) -> rusqlite::Result<(u64, u64)> {
    connection.query_row(
        "SELECT count(password_hash), count(*) - count(password_hash)
           FROM patrons WHERE anonymized_at IS NULL",
        [],
        |row| {
            let count = |n: i64| u64::try_from(n).unwrap_or(0);
            Ok((count(row.get(0)?), count(row.get(1)?)))
        },
    )
}

/// How many enrolments the desk marks as about to end, with the days in force and with `days`.
fn departure_impact(
    connection: &Connection,
    file: &CirculationFile,
    today: jiff::civil::Date,
    days: u32,
) -> rusqlite::Result<Impact> {
    let now = crate::policy::circulation_policy(connection, file)?
        .notify_borrower_departure()
        .value;
    Ok(Impact::EnrolmentsEnding {
        now: crate::expiry_notices::ending_soon(connection, today, now)?,
        after: crate::expiry_notices::ending_soon(connection, today, days)?,
    })
}

impl ElzevirStore {
    /// The previews that need the policy in force and the moment, and those of the notices.
    fn other_impact(
        &self,
        connection: &Connection,
        choice: ChoiceKey,
        value: ChoiceValue,
        at: &jiff::Zoned,
    ) -> rusqlite::Result<Option<Impact>> {
        match (choice, value) {
            (ChoiceKey::PatronChangesPickup, ChoiceValue::OptionSet(statuses)) => {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let in_force = policy.patron_changes_pickup().value;
                crate::hold_pickup::impact(connection, in_force, statuses).map(Some)
            }
            (ChoiceKey::HoldsPerItem, ChoiceValue::WholeNumber(after)) => {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let after = HoldsPerItem::chosen(after);
                crate::hold_queue::impact(connection, policy.long_queue(), after).map(Some)
            }
            (ChoiceKey::NotifyBorrowerDeparture, ChoiceValue::WholeNumber(days)) => {
                departure_impact(connection, &self.circulation, at.date(), days).map(Some)
            }
            (ChoiceKey::UnsubscribeReflectionDays, ChoiceValue::WholeNumber(days)) => {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let asks = policy.policy_consent().value.asks();
                crate::account_closing::impact(connection, at, days, asks)
            }
            (ChoiceKey::KeptPatronReports | ChoiceKey::KeptReports, ChoiceValue::Option(name)) => {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let personal = choice == ChoiceKey::KeptPatronReports;
                let today = at.date();
                crate::reports::library::kept::impact(connection, &policy, personal, name.0, today)
            }
            (ChoiceKey::ClaimReturnedTermDays, ChoiceValue::WholeNumber(days)) => {
                crate::return_claims::term_impact(connection, days, at.date())
            }
            (ChoiceKey::CleanUpReturnClaimsDays, ChoiceValue::WholeNumber(days)) => {
                crate::return_claims::keeping_impact(connection, days, at.date())
            }
            (ChoiceKey::CategoryChangeByAge, ChoiceValue::Boolean(true)) => {
                let patrons = crate::age_moves::to_move(connection, at)?;
                Ok(Some(Impact::PatronsToMove { patrons }))
            }
            (ChoiceKey::ChangeStaffPassword, ChoiceValue::Boolean(true)) => {
                crate::staff_set_passwords::impact(connection).map(Some)
            }
            (ChoiceKey::PublicCatalog, ChoiceValue::Boolean(false)) => {
                let (patrons, others) = sign_in_counts(connection)?;
                Ok(Some(Impact::PatronsWhoSignIn { patrons, others }))
            }
            (ChoiceKey::SignInWith, ChoiceValue::Option(name)) => {
                let with = SignInWith::from_name(name.0).unwrap_or_default();
                crate::patron_sign_in::impact(connection, with)
            }
            (
                ChoiceKey::PatronAccounts | ChoiceKey::Renewals | ChoiceKey::HoldRequests,
                ChoiceValue::Boolean(false),
            ) => {
                let (patrons, _) = sign_in_counts(connection)?;
                Ok(Some(Impact::PatronsWithPassword { patrons }))
            }
            _ => notice_impact(connection, choice, value, at.date()),
        }
    }
}

impl CirculationSettingsStore for ElzevirStore {
    fn circulation_row(&self) -> Result<CirculationRow, CirculationSettingsError> {
        self.readers()
            .read(crate::policy::circulation_row)
            .map_err(|e| unavailable(&e))
    }

    fn policy_in_force(&self) -> Result<CirculationPolicy, CirculationSettingsError> {
        self.readers()
            .read(|connection| crate::policy::circulation_policy(connection, &self.circulation))
            .map_err(|e| unavailable(&e))
    }

    fn rows(&self) -> Result<PolicyRows, CirculationSettingsError> {
        self.readers()
            .read(|connection| -> rusqlite::Result<PolicyRows> {
                Ok(PolicyRows {
                    circulation: crate::policy::circulation_row(connection)?,
                    opac: crate::policy::opac_row(connection)?,
                    staff: crate::policy::staff_row(connection)?,
                })
            })
            .map_err(|e| unavailable(&e))
    }

    fn file_policies(&self) -> Policies {
        self.resolved(&PolicyRows::EMPTY)
    }

    fn resolved(&self, rows: &PolicyRows) -> Policies {
        Policies {
            circulation: CirculationPolicy::resolve(&self.circulation, &rows.circulation),
            opac: OpacPolicy::resolve(&self.opac, &rows.opac),
            staff: StaffPolicy::resolve(&rows.staff),
        }
    }

    fn impact(
        &self,
        choice: ChoiceKey,
        value: ChoiceValue,
        at: &jiff::Zoned,
    ) -> Result<Option<Impact>, CirculationSettingsError> {
        match (choice, value) {
            (ChoiceKey::ReturnBeforeExpiry, ChoiceValue::Boolean(on)) => self
                .readers()
                .read(|connection| loans_against_enrolment(connection, on))
                .map(|(loans, patrons)| {
                    Some(if on {
                        Impact::LoansPastEnrolment { loans, patrons }
                    } else {
                        Impact::LoansAtEnrolmentEnd { loans, patrons }
                    })
                })
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::CheckoutDebtLimit, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .checkout_debt_limit()
                        .value;
                    Ok(Impact::PatronsOverLimit {
                        now: patrons_over(connection, Owing::Debits, now)?,
                        after: patrons_over(connection, Owing::Debits, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::RenewalDebtLimit, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .renewal_debt_limit()
                        .value;
                    Ok(Impact::PatronsOverLimit {
                        now: patrons_over(connection, Owing::Balance, now)?,
                        after: patrons_over(connection, Owing::Balance, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::HoldDebtLimit, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .hold_debt_limit()
                        .value;
                    Ok(Impact::PatronsOverLimit {
                        now: patrons_over(connection, Owing::Balance, now)?,
                        after: patrons_over(connection, Owing::Balance, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::OverdueFineCap, ChoiceValue::MoneyLimit(after)) => self
                .readers()
                .read(|connection| -> rusqlite::Result<Impact> {
                    let now = crate::policy::circulation_policy(connection, &self.circulation)?
                        .overdue_fine_cap()
                        .value;
                    Ok(Impact::PatronsAtFineCap {
                        now: patrons_at_fine_cap(connection, now)?,
                        after: patrons_at_fine_cap(connection, after)?,
                    })
                })
                .map(Some)
                .map_err(|e| unavailable(&e)),
            (ChoiceKey::OverduesBlockRenewing, ChoiceValue::Option(name)) => {
                let Some(after) = OverduesBlockRenewing::from_koha(name.0) else {
                    return Ok(None);
                };
                self.readers()
                    .read(|connection| -> rusqlite::Result<Impact> {
                        let now = crate::policy::circulation_policy(connection, &self.circulation)?
                            .overdues_block_renewing()
                            .value;
                        let loans = open_loans(connection, at.timestamp())?;
                        Ok(Impact::LoansNotRenewing {
                            now: not_renewing(&loans, now),
                            after: not_renewing(&loans, after),
                        })
                    })
                    .map(Some)
                    .map_err(|e| unavailable(&e))
            }
            _ => self
                .readers()
                .read(|connection| self.other_impact(connection, choice, value, at))
                .map_err(|e| unavailable(&e)),
        }
    }

    fn exception_reasons(
        &self,
    ) -> Result<Vec<elzevir_app::desk_exceptions::ExceptionReason>, CirculationSettingsError> {
        self.readers()
            .read(crate::desk_exceptions::all)
            .map_err(|e| unavailable(&e))
    }

    fn changes(&self) -> Result<Vec<LoggedChange>, CirculationSettingsError> {
        let rows: Vec<(i64, Option<String>, Option<String>, String)> = self
            .readers()
            .read(|connection| {
                let mut statement = connection.prepare(
                    "SELECT a.seq, a.at, s.login, a.command
                       FROM audit_entities e
                       JOIN audit_log a ON a.seq = e.audit_seq
                       LEFT JOIN staff_accounts s ON s.id = a.actor
                      WHERE e.entity_kind = ?1 AND e.entity_id = ?2
                      ORDER BY a.seq",
                )?;
                statement
                    .query_map(
                        params![AuditEntity::Settings.number(), CIRCULATION_SETTINGS],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                    )?
                    .collect()
            })
            .map_err(|e| unavailable(&e))?;
        Ok(rows
            .into_iter()
            .filter_map(|(seq, at, actor, command)| {
                // Only this row's own commands; any other kind on the entity is skipped.
                match serde_json::from_str::<WriteCommand>(&command) {
                    Ok(WriteCommand::CirculationSettings(command)) => Some(LoggedChange {
                        seq,
                        at,
                        actor,
                        command,
                    }),
                    _ => None,
                }
            })
            .collect())
    }

    fn change(
        &self,
        actor: StaffId,
        command: CirculationSettingsCommand,
    ) -> Result<(), CirculationSettingsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::CirculationSettings(command))
            .map_err(|error| match error {
                SubmitError::Busy => CirculationSettingsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::CirculationSettings) => Ok(()),
            Ok(_) => Err(CirculationSettingsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))) => {
                Err(CirculationSettingsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
