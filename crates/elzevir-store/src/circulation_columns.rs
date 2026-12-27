// SPDX-License-Identifier: GPL-3.0-or-later
//! The columns the migrations add to the rows of the policy choices. Each is added only when
//! it is missing, so that a migration may run twice.

use rusqlite::Connection;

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

/// How many patrons who returned an Item last it keeps, and for how many days (migration
/// 437; policy-choices.md, item 116), empty at first.
const LAST_BORROWERS_COLUMNS: [(&str, &str); 2] = [
    (
        "last_borrowers",
        "ALTER TABLE circulation_settings ADD COLUMN last_borrowers INTEGER
         CHECK (last_borrowers BETWEEN 0 AND 4294967295)",
    ),
    (
        "last_borrowers_days",
        "ALTER TABLE circulation_settings ADD COLUMN last_borrowers_days INTEGER
         CHECK (last_borrowers_days BETWEEN 0 AND 4294967295)",
    ),
];

/// Migration 437: adds the columns of the choices above.
pub(crate) fn add_last_borrowers_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &LAST_BORROWERS_COLUMNS)
}

/// What counts as a patron being active (migration 439; policy-choices.md, item 118), empty at
/// first.
const PATRON_ACTIVITY_COLUMN: [(&str, &str); 1] = [(
    "patron_activity",
    "ALTER TABLE circulation_settings ADD COLUMN patron_activity TEXT
     CHECK (length(patron_activity) <= 128)",
)];

/// The day a patron was last active, on the record.
const LAST_ACTIVE_COLUMN: [(&str, &str); 1] = [(
    "last_active_on",
    "ALTER TABLE patrons ADD COLUMN last_active_on TEXT",
)];

/// Migration 446: the code the library signs its records with (policy-choices.md, item 122).
/// It starts saved with no code, as it was: Koha's default is a code of nobody.
pub(crate) fn add_organization_code_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                         WHERE name = 'organization_code')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE staff_settings ADD COLUMN organization_code TEXT
             CHECK (length(organization_code) <= 40);
         UPDATE staff_settings SET organization_code = '' WHERE id = 1;",
    )
}

/// Migration 443: the order a host's parts are listed in (policy-choices.md, item 120),
/// empty at first.
pub(crate) fn add_part_order_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "staff_settings",
        &[(
            "part_order",
            "ALTER TABLE staff_settings ADD COLUMN part_order TEXT
             CHECK (length(part_order) <= 32)",
        )],
    )
}

/// Migration 455: what patrons ask of other libraries on the OPAC
/// (interlibrary-loan.md, section 6): on each request, whether it came from there, whether
/// it was over a limit, what the patron said and when they gave it up; and two choices,
/// empty at first.
pub(crate) fn add_portal_request_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[
            (
                "from_portal",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN from_portal INTEGER NOT NULL DEFAULT 0 CHECK (from_portal IN (0, 1))",
            ),
            (
                "over_limit",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN over_limit INTEGER NOT NULL DEFAULT 0 CHECK (over_limit IN (0, 1))",
            ),
            (
                "patron_note",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN patron_note TEXT NOT NULL DEFAULT ''",
            ),
            (
                "cancel_asked_on",
                "ALTER TABLE interlibrary_requests ADD COLUMN cancel_asked_on TEXT",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "approved_at_once",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN approved_at_once INTEGER CHECK (approved_at_once IN (0, 1))",
            ),
            (
                "over_limit_waits",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN over_limit_waits INTEGER CHECK (over_limit_waits IN (0, 1))",
            ),
        ],
    )
}

/// Migration 459: whether a comment on a request was sent to its patron, and what the
/// library is told of the requests (interlibrary-loan.md, items 63 and 64), empty at first.
pub(crate) fn add_request_notice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_comments",
        &[(
            "told",
            "ALTER TABLE interlibrary_comments
               ADD COLUMN told INTEGER NOT NULL DEFAULT 0 CHECK (told IN (0, 1))",
        )],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "request_mails",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN request_mails TEXT CHECK (length(request_mails) <= 64)",
            ),
            (
                "request_mail_address",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN request_mail_address TEXT
                   CHECK (length(request_mail_address) <= 254)",
            ),
        ],
    )
}

/// Migration 463: the address a partner was asked at, and the number it gave the request
/// (interlibrary-loan.md, items 69 and 72). The number a request has is of the partner asked
/// last, and an answer nobody gave before the request ended is awaited no more.
pub(crate) fn add_ask_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "interlibrary_asks",
        &[
            (
                "mailed_to",
                "ALTER TABLE interlibrary_asks ADD COLUMN mailed_to TEXT NOT NULL DEFAULT ''",
            ),
            (
                "reference",
                "ALTER TABLE interlibrary_asks ADD COLUMN reference TEXT NOT NULL DEFAULT ''",
            ),
        ],
    )?;
    connection.execute_batch(
        "UPDATE interlibrary_asks SET reference = r.reference
         FROM interlibrary_requests r
         WHERE r.id = request_id AND interlibrary_asks.reference = '' AND r.reference <> ''
           AND position = (SELECT max(position) FROM interlibrary_asks a
                           WHERE a.request_id = r.id);
         UPDATE interlibrary_asks SET answered_on = r.finished_on, accepted = 0
         FROM interlibrary_requests r
         WHERE r.id = request_id AND answered_on IS NULL AND r.finished_on IS NOT NULL",
    )
}

/// Migration 466: the terms to accept and what a request costs (interlibrary-loan.md,
/// section 9), empty at first.
pub(crate) fn add_terms_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "loan_terms",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN loan_terms TEXT CHECK (length(loan_terms) <= 2000)",
            ),
            (
                "loan_terms_answers",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN loan_terms_answers TEXT CHECK (length(loan_terms_answers) <= 4100)",
            ),
            (
                "copy_terms",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copy_terms TEXT CHECK (length(copy_terms) <= 2000)",
            ),
            (
                "copy_terms_answers",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN copy_terms_answers TEXT CHECK (length(copy_terms_answers) <= 4100)",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[
            (
                "terms_id",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN terms_id INTEGER REFERENCES interlibrary_terms(id)",
            ),
            (
                "terms_answer",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN terms_answer TEXT NOT NULL DEFAULT ''",
            ),
            (
                "terms_on",
                "ALTER TABLE interlibrary_requests ADD COLUMN terms_on TEXT",
            ),
            (
                "cost",
                "ALTER TABLE interlibrary_requests ADD COLUMN cost INTEGER CHECK (cost >= 0)",
            ),
            (
                "paid",
                "ALTER TABLE interlibrary_requests ADD COLUMN paid INTEGER CHECK (paid >= 0)",
            ),
        ],
    )
}

/// Migration 470: the library's own names for where a request is, the one a request has, and
/// the address of a branch for the messages about requests (interlibrary-loan.md, section
/// 12), empty at first.
pub(crate) fn add_label_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "status_names",
            "ALTER TABLE opac_account_settings
               ADD COLUMN status_names TEXT CHECK (length(status_names) <= 4100)",
        )],
    )?;
    add_missing_to(
        connection,
        "interlibrary_requests",
        &[
            (
                "label",
                "ALTER TABLE interlibrary_requests ADD COLUMN label TEXT NOT NULL DEFAULT ''",
            ),
            (
                "public_label",
                "ALTER TABLE interlibrary_requests
                   ADD COLUMN public_label TEXT NOT NULL DEFAULT ''",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "branches",
        &[(
            "requests_email",
            "ALTER TABLE branches
               ADD COLUMN requests_email TEXT CHECK (length(requests_email) <= 254)",
        )],
    )
}

/// For how many days the library usually lends to a partner (migration 449;
/// interlibrary-loan.md, item 6), said by nobody at first.
pub(crate) fn add_borrow_days_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "partner_libraries",
        &[(
            "borrow_days",
            "ALTER TABLE partner_libraries ADD COLUMN borrow_days INTEGER
             CHECK (borrow_days BETWEEN 1 AND 365)",
        )],
    )
}

/// The order a search starts in, for the staff and on the OPAC (migration 441;
/// policy-choices.md, item 119), empty at first.
pub(crate) fn add_search_order_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "staff_settings",
        &[(
            "staff_search_order",
            "ALTER TABLE staff_settings ADD COLUMN staff_search_order TEXT
             CHECK (length(staff_search_order) <= 32)",
        )],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "opac_search_order",
            "ALTER TABLE opac_account_settings ADD COLUMN opac_search_order TEXT
             CHECK (length(opac_search_order) <= 32)",
        )],
    )
}

/// Migration 439: adds the choice above and the day it keeps.
pub(crate) fn add_patron_activity_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PATRON_ACTIVITY_COLUMN)?;
    add_missing_to(connection, "patrons", &LAST_ACTIVE_COLUMN)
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

/// Adds whether a patron may hold any edition of a Work, and whether each edition is charged
/// (any-edition.md, items 1 and 5b), when the row lacks them (schema.rs, `ANY_EDITION_VERSION`); empty means no.
pub(crate) fn add_any_edition_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[
            (
                "any_edition",
                "ALTER TABLE circulation_settings ADD COLUMN any_edition INTEGER
             CHECK (any_edition IN (0, 1))",
            ),
            (
                "any_edition_fee_each",
                "ALTER TABLE circulation_settings ADD COLUMN any_edition_fee_each INTEGER
             CHECK (any_edition_fee_each IN (0, 1))",
            ),
        ],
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

/// Migration 434: what of a patron the staff see (policy-choices.md, item 114). The contacts
/// start empty, shown as they were. The reading history starts closed to the staff, as it
/// was, saved as the library's own value: Koha's default would open it.
pub(crate) fn add_patron_sight_columns(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('staff_settings')
                         WHERE name = 'staff_see_history')",
        [],
        |row| row.get(0),
    )?;
    add_staff_flags(connection, &["hide_patron_contacts", "staff_see_history"])?;
    if !present {
        connection.execute_batch("UPDATE staff_settings SET staff_see_history = 0 WHERE id = 1")?;
    }
    Ok(())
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

/// What a desk exception renews past (migration 469; policy-choices.md, item 138), empty at
/// first.
const RENEWAL_EXCEPTION_COLUMNS: [(&str, &str); 4] = [
    (
        "allow_renewal_limit_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_renewal_limit_override INTEGER
             CHECK (allow_renewal_limit_override IN (0, 1))",
    ),
    (
        "allow_renewal_debt_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_renewal_debt_override INTEGER
             CHECK (allow_renewal_debt_override IN (0, 1))",
    ),
    (
        "allow_renewal_on_hold_override",
        "ALTER TABLE circulation_settings ADD COLUMN allow_renewal_on_hold_override INTEGER
             CHECK (allow_renewal_on_hold_override IN (0, 1))",
    ),
    (
        "renewal_exception_passes_rest",
        "ALTER TABLE circulation_settings ADD COLUMN renewal_exception_passes_rest INTEGER
             CHECK (renewal_exception_passes_rest IN (0, 1))",
    ),
];

/// Migration 469: adds the columns of the choices above.
pub(crate) fn add_renewal_exception_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RENEWAL_EXCEPTION_COLUMNS)
}

/// What a return tells the desk of the patron who had the Item (migration 472;
/// policy-choices.md, item 141), empty at first.
const CHECKIN_TOLD_COLUMNS: [(&str, &str); 2] = [
    (
        "tell_waiting_holds_at_checkin",
        "ALTER TABLE circulation_settings ADD COLUMN tell_waiting_holds_at_checkin INTEGER
             CHECK (tell_waiting_holds_at_checkin IN (0, 1))",
    ),
    (
        "tell_debt_at_checkin",
        "ALTER TABLE circulation_settings ADD COLUMN tell_debt_at_checkin INTEGER
             CHECK (tell_debt_at_checkin IN (0, 1))",
    ),
];

/// Migration 472: adds the columns of the choices above.
pub(crate) fn add_checkin_told_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &CHECKIN_TOLD_COLUMNS)
}

/// Whether the notices of a patron also go to their guarantors (migration 471;
/// policy-choices.md, item 140), empty at first.
const GUARANTOR_COPY_COLUMNS: [(&str, &str); 1] = [(
    "copy_to_guarantors",
    "ALTER TABLE circulation_settings ADD COLUMN copy_to_guarantors INTEGER
         CHECK (copy_to_guarantors IN (0, 1))",
)];

/// Migration 471: adds the column of the choice above, and to each notice to how many
/// guarantors it went (guarantors.md, item 25). No notice of before went to any.
pub(crate) fn add_guarantor_copy_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &GUARANTOR_COPY_COLUMNS)?;
    let there: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('notices') WHERE name = 'guarantors')",
        [],
        |row| row.get(0),
    )?;
    if !there {
        connection.execute_batch(
            "ALTER TABLE notices ADD COLUMN guarantors INTEGER NOT NULL DEFAULT 0
                 CHECK (guarantors >= 0)",
        )?;
    }
    Ok(())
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

/// Whether patrons say where they pick a hold up (migration 416; policy-choices.md, item 100),
/// empty at first.
const PICKUP_CHOICE_COLUMNS: [(&str, &str); 1] = [(
    "patrons_choose_pickup",
    "ALTER TABLE circulation_settings ADD COLUMN patrons_choose_pickup INTEGER
         CHECK (patrons_choose_pickup IN (0, 1))",
)];

/// Migration 416: adds the column of the choice above.
pub(crate) fn add_pickup_choice_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &PICKUP_CHOICE_COLUMNS)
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

/// Migration 422: adds the computers of the library that read the pages only for who signed in
/// (docs/specs/opac/restricted-pages.md, item 7), empty at first.
pub(crate) fn add_library_networks_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "library_networks",
            "ALTER TABLE opac_account_settings ADD COLUMN library_networks TEXT",
        )],
    )
}

/// Migration 425: adds whether patrons choose a new password from an e-mailed link and share
/// their lists (docs/specs/operations/policy-choices.md, item 105), empty at first.
pub(crate) fn add_password_reset_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "password_reset",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN password_reset INTEGER CHECK (password_reset IN (0, 1))",
            ),
            (
                "list_sharing",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN list_sharing INTEGER CHECK (list_sharing IN (0, 1))",
            ),
        ],
    )
}

/// Migration 428: adds whether people create their own accounts, with the e-mail verified
/// first, and how long they may wait for the staff
/// (docs/specs/operations/policy-choices.md, item 108), empty at first.
pub(crate) fn add_self_registration_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "self_registration",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN self_registration INTEGER CHECK (self_registration IN (0, 1))",
            ),
            (
                "self_registration_verify",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN self_registration_verify INTEGER
                   CHECK (self_registration_verify IN (0, 1))",
            ),
            (
                "self_registration_waiting_days",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN self_registration_waiting_days INTEGER
                   CHECK (self_registration_waiting_days BETWEEN 0 AND 4294967295)",
            ),
        ],
    )
}

/// Migration 448: adds whether the OPAC shows what others asked the library to buy, and hears
/// who has no account (docs/specs/operations/policy-choices.md, item 123), empty at first.
pub(crate) fn add_suggestion_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "others_suggestions",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN others_suggestions INTEGER CHECK (others_suggestions IN (0, 1))",
            ),
            (
                "visitor_suggestions",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN visitor_suggestions INTEGER CHECK (visitor_suggestions IN (0, 1))",
            ),
        ],
    )
}

/// The fields of the suggestion form, each a column of its choice.
const SUGGESTION_FIELD_COLUMNS: [&str; 11] = [
    "suggestion_author",
    "suggestion_publisher",
    "suggestion_place",
    "suggestion_series",
    "suggestion_isbn",
    "suggestion_year",
    "suggestion_quantity",
    "suggestion_format",
    "suggestion_reason",
    "suggestion_note",
    "suggestion_branch",
];

/// The columns of the choices about serials (policy-choices.md, item 130).
const SERIAL_COLUMNS: [(&str, &str); 9] = [
    (
        "carry_notes",
        "ALTER TABLE technical_settings ADD COLUMN carry_notes INTEGER CHECK (carry_notes IN (0, 1))",
    ),
    (
        "previous_issue_loanable",
        "ALTER TABLE technical_settings ADD COLUMN previous_issue_loanable INTEGER CHECK (previous_issue_loanable IN (0, 1))",
    ),
    (
        "renewal_adds_suggestion",
        "ALTER TABLE technical_settings ADD COLUMN renewal_adds_suggestion INTEGER CHECK (renewal_adds_suggestion IN (0, 1))",
    ),
    (
        "routing_lists",
        "ALTER TABLE technical_settings ADD COLUMN routing_lists INTEGER CHECK (routing_lists IN (0, 1))",
    ),
    (
        "routing_adds_holds",
        "ALTER TABLE technical_settings ADD COLUMN routing_adds_holds INTEGER CHECK (routing_adds_holds IN (0, 1))",
    ),
    (
        "staff_issue_count",
        "ALTER TABLE technical_settings ADD COLUMN staff_issue_count INTEGER CHECK (staff_issue_count BETWEEN 1 AND 100)",
    ),
    (
        "opac_issue_count",
        "ALTER TABLE technical_settings ADD COLUMN opac_issue_count INTEGER CHECK (opac_issue_count BETWEEN 1 AND 100)",
    ),
    (
        "claims_from",
        "ALTER TABLE technical_settings ADD COLUMN claims_from TEXT CHECK (length(claims_from) <= 254)",
    ),
    (
        "claims_reply_to",
        "ALTER TABLE technical_settings ADD COLUMN claims_reply_to TEXT CHECK (length(claims_reply_to) <= 254)",
    ),
];

/// The columns of the choices about the printed order (policy-choices.md, item 132).
const PRINTING_COLUMNS: [(&str, &str); 2] = [
    (
        "order_columns",
        "ALTER TABLE technical_settings
           ADD COLUMN order_columns TEXT CHECK (order_columns IN ('plain', 'with_taxes'))",
    ),
    (
        "order_text",
        "ALTER TABLE technical_settings
           ADD COLUMN order_text TEXT CHECK (length(order_text) <= 2000)",
    ),
];

/// Migration 476: adds what the library asks of who catalogs
/// (docs/specs/operations/policy-choices.md, item 145), empty at first.
pub(crate) fn add_cataloging_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "unique_inventory_number",
                "ALTER TABLE technical_settings ADD COLUMN unique_inventory_number INTEGER
                   CHECK (unique_inventory_number IN (0, 1))",
            ),
            (
                "existing_headings_only",
                "ALTER TABLE technical_settings ADD COLUMN existing_headings_only INTEGER
                   CHECK (existing_headings_only IN (0, 1))",
            ),
        ],
    )
}

/// The groups of fields an import treats apart when it replaces a record.
const OVERLAY_COLUMNS: [(&str, &str); 4] = [
    (
        "import_protected",
        "ALTER TABLE technical_settings ADD COLUMN import_protected TEXT
           CHECK (length(import_protected) <= 400)",
    ),
    (
        "import_fills",
        "ALTER TABLE technical_settings ADD COLUMN import_fills TEXT
           CHECK (length(import_fills) <= 400)",
    ),
    (
        "import_joins",
        "ALTER TABLE technical_settings ADD COLUMN import_joins TEXT
           CHECK (length(import_joins) <= 400)",
    ),
    (
        "import_keeps_missing",
        "ALTER TABLE technical_settings ADD COLUMN import_keeps_missing TEXT
           CHECK (length(import_keeps_missing) <= 400)",
    ),
];

/// Migration 482: adds what an import that replaces a record does to each group of fields
/// (docs/specs/catalog/record-matching.md, item 18), nothing apart at first.
pub(crate) fn add_overlay_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(connection, "technical_settings", &OVERLAY_COLUMNS)
}

/// Migration 481: adds whether an open record leads to the next result and how many of the
/// last patrons opened a session goes back to (docs/specs/catalog/listing.md, item 51;
/// docs/specs/circulation/lgpd.md, item 66).
pub(crate) fn add_going_back_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "staff_settings",
        &[
            (
                "browse_results",
                "ALTER TABLE staff_settings ADD COLUMN browse_results INTEGER
                   CHECK (browse_results IN (0, 1))",
            ),
            (
                "last_patrons",
                "ALTER TABLE staff_settings ADD COLUMN last_patrons INTEGER
                   CHECK (last_patrons BETWEEN 0 AND 4294967295)",
            ),
        ],
    )
}

/// Migration 480: adds what an authority record says of the uses of its heading and of a
/// person or an organization, and whether the catalog and the OPAC follow and show it
/// (docs/specs/catalog/authorities.md, items 81 to 89).
pub(crate) fn add_authority_record_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "authority_nodes",
        &[(
            "heading_use",
            "ALTER TABLE authority_nodes ADD COLUMN heading_use INTEGER
               CHECK (heading_use BETWEEN 0 AND 7)",
        )],
    )?;
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "consider_heading_use",
                "ALTER TABLE technical_settings ADD COLUMN consider_heading_use INTEGER
                   CHECK (consider_heading_use IN (0, 1))",
            ),
            (
                "show_heading_use",
                "ALTER TABLE technical_settings ADD COLUMN show_heading_use INTEGER
                   CHECK (show_heading_use IN (0, 1))",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "author_information",
            "ALTER TABLE opac_account_settings ADD COLUMN author_information TEXT
               CHECK (length(author_information) <= 200)",
        )],
    )?;
    connection.execute_batch(include_str!("author_facts.sql"))
}

/// Migration 479: adds whether an authority shows its tree and whether a search follows its
/// links (docs/specs/catalog/authorities.md, items 78 to 80), and lets a link be to a
/// broader or a narrower term.
pub(crate) fn add_authority_relation_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "authority_hierarchy",
                "ALTER TABLE technical_settings ADD COLUMN authority_hierarchy INTEGER
                   CHECK (authority_hierarchy IN (0, 1))",
            ),
            (
                "related_terms_in_search",
                "ALTER TABLE technical_settings ADD COLUMN related_terms_in_search INTEGER
                   CHECK (related_terms_in_search IN (0, 1))",
            ),
        ],
    )?;
    connection.execute_batch(include_str!("authority_relation_kinds.sql"))
}

/// Migration 478: adds the field of the files with the content warnings
/// (docs/specs/catalog/marc21-mapping.md, "Content warnings") and the address of the help for
/// the fields of the forms (docs/specs/catalog/editing.md, item 70), empty at first.
pub(crate) fn add_catalog_form_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[
            (
                "content_warning_field",
                "ALTER TABLE technical_settings ADD COLUMN content_warning_field TEXT
                   CHECK (length(content_warning_field) IN (0, 3))",
            ),
            (
                "field_help_address",
                "ALTER TABLE technical_settings ADD COLUMN field_help_address TEXT
                   CHECK (length(field_help_address) <= 500)",
            ),
        ],
    )
}

/// Migration 477: adds which fields the copy of a subscription leaves empty
/// (docs/specs/serials/subscriptions.md, item 23.11), none at first.
pub(crate) fn add_subscription_copy_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "technical_settings",
        &[(
            "copy_leaves_empty",
            "ALTER TABLE technical_settings ADD COLUMN copy_leaves_empty TEXT
               CHECK (length(copy_leaves_empty) <= 400)",
        )],
    )
}

/// Migration 461: adds the columns of the choices about the printed order that are missing.
pub(crate) fn add_printing_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(connection, "technical_settings", &PRINTING_COLUMNS)
}

/// Migration 458: adds the columns of the choices about serials that are missing.
pub(crate) fn add_serial_choice_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(connection, "technical_settings", &SERIAL_COLUMNS)
}

/// Migration 452: adds the rules of the patrons' purchase suggestions
/// (docs/specs/operations/policy-choices.md, item 125), empty at first.
pub(crate) fn add_suggestion_rule_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "purchase_suggestions",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN purchase_suggestions INTEGER
                   CHECK (purchase_suggestions IN (0, 1))",
            ),
            (
                "max_open_suggestions",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN max_open_suggestions INTEGER
                   CHECK (max_open_suggestions BETWEEN 0 AND 4294967295)",
            ),
            (
                "max_total_suggestions",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN max_total_suggestions INTEGER
                   CHECK (max_total_suggestions BETWEEN 0 AND 4294967295)",
            ),
            (
                "suggestion_period_days",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN suggestion_period_days INTEGER
                   CHECK (suggestion_period_days BETWEEN 0 AND 4294967295)",
            ),
        ],
    )?;
    for column in SUGGESTION_FIELD_COLUMNS {
        let sql = format!(
            "ALTER TABLE opac_account_settings ADD COLUMN {column} TEXT
               CHECK ({column} IN ('optional', 'required', 'hidden'))"
        );
        add_missing_to(connection, "opac_account_settings", &[(column, &sql)])?;
    }
    crate::purchase_suggestions::add_category_mark(connection)
}

/// Migration 451: adds who the server tells of each new suggestion
/// (docs/specs/operations/policy-choices.md, item 124), empty at first.
pub(crate) fn add_suggestion_mail_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "new_suggestion_mail",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN new_suggestion_mail TEXT
                   CHECK (new_suggestion_mail IN ('none', 'BranchEmailAddress',
                              'KohaAdminEmailAddress', 'EmailAddressForSuggestions'))",
            ),
            (
                "suggestion_mail_address",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN suggestion_mail_address TEXT
                   CHECK (length(suggestion_mail_address) <= 254)",
            ),
        ],
    )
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

/// The virtual card, its code, and where patrons read what their loans would have cost
/// (migration 412; docs/specs/opac/virtual-card.md and patron-account.md, item 72a), empty
/// at first.
const CARD_AND_SAVINGS_COLUMNS: [(&str, &str); 3] = [
    (
        "virtual_card",
        "ALTER TABLE opac_account_settings ADD COLUMN virtual_card INTEGER
         CHECK (virtual_card IN (0, 1))",
    ),
    (
        "virtual_card_code",
        "ALTER TABLE opac_account_settings ADD COLUMN virtual_card_code TEXT
         CHECK (length(virtual_card_code) <= 32)",
    ),
    (
        "savings",
        "ALTER TABLE opac_account_settings ADD COLUMN savings TEXT
         CHECK (length(savings) <= 64)",
    ),
];

/// Migration 412: adds the columns of the choices above.
pub(crate) fn add_card_and_savings_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &CARD_AND_SAVINGS_COLUMNS,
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

/// Whose rules say where a returned Item goes, where it may be returned and whether it is sent
/// at once (migration 414; policy-choices.md, item 99), empty at first, which is Koha's
/// default.
const RETURN_BRANCH_COLUMNS: [(&str, &str); 3] = [
    (
        "return_rules_of",
        "ALTER TABLE circulation_settings ADD COLUMN return_rules_of TEXT
             CHECK (return_rules_of IN
                    ('ItemHomeLibrary', 'ItemHoldingLibrary', 'CheckInLibrary'))",
    ),
    (
        "return_at",
        "ALTER TABLE circulation_settings ADD COLUMN return_at TEXT
             CHECK (return_at IN
                    ('anywhere', 'homebranch', 'holdingbranch', 'homeorholdingbranch'))",
    ),
    (
        "send_back_at_once",
        "ALTER TABLE circulation_settings ADD COLUMN send_back_at_once INTEGER
             CHECK (send_back_at_once IN (0, 1))",
    ),
];

/// Migration 414: adds the columns of the choices above.
pub(crate) fn add_return_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RETURN_BRANCH_COLUMNS)
}

/// Whose rules charge a lost Item and give back the charge of a found one (migration 420;
/// policy-choices.md, item 102), empty at first, which is Koha's default.
const LOSS_BRANCH_COLUMNS: [(&str, &str); 2] = [
    (
        "loss_rules_of",
        "ALTER TABLE circulation_settings ADD COLUMN loss_rules_of TEXT
             CHECK (loss_rules_of IN ('ItemHomeLibrary', 'PatronLibrary', 'PickupLibrary'))",
    ),
    (
        "refund_rules_of",
        "ALTER TABLE circulation_settings ADD COLUMN refund_rules_of TEXT
             CHECK (refund_rules_of IN
                    ('CheckinLibrary', 'ItemHomeBranch', 'ItemHoldingBranch'))",
    ),
];

/// Migration 420: adds the columns of the choices above.
pub(crate) fn add_loss_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &LOSS_BRANCH_COLUMNS)
}

/// The branch a renewal in the OPAC and one through the API are counted for (migration 423;
/// policy-choices.md, item 104), empty at first, which is Koha's default.
const RENEWAL_BRANCH_COLUMNS: [(&str, &str); 2] = [
    (
        "opac_renewals_for",
        "ALTER TABLE circulation_settings ADD COLUMN opac_renewals_for TEXT
             CHECK (opac_renewals_for IN
                    ('checkoutbranch', 'itemhomebranch', 'patronhomebranch', 'opacrenew'))",
    ),
    (
        "api_renewals_for",
        "ALTER TABLE circulation_settings ADD COLUMN api_renewals_for TEXT
             CHECK (api_renewals_for IN
                    ('apiuserbranch', 'checkoutbranch', 'itemhomebranch', 'patronhomebranch',
                     'apirenew'))",
    ),
];

/// Migration 423: adds the columns of the choices above.
pub(crate) fn add_renewal_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &RENEWAL_BRANCH_COLUMNS)
}

/// Migration 427: whether holds go between branches kept apart (policy-choices.md, item 107),
/// empty at first, which is Koha's default.
pub(crate) fn add_other_branch_holds_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "hold_other_branches",
            "ALTER TABLE circulation_settings ADD COLUMN hold_other_branches INTEGER
                 CHECK (hold_other_branches IN (0, 1))",
        )],
    )
}

/// Migration 435: which branches pull for a hold (policy-choices.md, item 115), empty at
/// first, which is Koha's list.
pub(crate) fn add_pull_by_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "pull_by",
            "ALTER TABLE circulation_settings ADD COLUMN pull_by TEXT
                 CHECK (pull_by IN ('every_branch', 'one_branch'))",
        )],
    )
}

/// Migration 438: how the branch that pulls is chosen (policy-choices.md, item 117), empty at
/// first, which is Koha's default.
pub(crate) fn add_pull_order_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[
            (
                "pull_shuffled",
                "ALTER TABLE circulation_settings ADD COLUMN pull_shuffled INTEGER
                     CHECK (pull_shuffled IN (0, 1))",
            ),
            (
                "pull_skips_closed",
                "ALTER TABLE circulation_settings ADD COLUMN pull_skips_closed INTEGER
                     CHECK (pull_skips_closed IN (0, 1))",
            ),
        ],
    )
}

/// Migration 445: the days a transfer travels before it is late (policy-choices.md, item 121),
/// empty at first, which is Koha's default.
pub(crate) fn add_late_transfer_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "late_after_days",
            "ALTER TABLE circulation_settings ADD COLUMN late_after_days INTEGER
                 CHECK (late_after_days BETWEEN 0 AND 4294967295)",
        )],
    )
}

/// Migration 454: the branch an overdue notice is of (policy-choices.md, item 126) and where
/// the texts of the notices open (item 127), empty at first, which is Koha's default.
pub(crate) fn add_notice_branch_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "overdue_notice_of",
            "ALTER TABLE circulation_settings ADD COLUMN overdue_notice_of TEXT
                 CHECK (overdue_notice_of IN
                        ('cron', 'item-homebranch', 'patron-homebranch'))",
        )],
    )?;
    add_staff_flags(connection, &["notice_texts_at_session_branch"])
}

/// Migration 457: which branch stands for an Item in the OPAC and in the searches
/// (docs/specs/opac/branches.md, items 1 and 2), empty at first, which is Koha's default. An
/// Item that is now at another branch is indexed again from here on.
pub(crate) fn add_item_place_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "copies_show",
                "ALTER TABLE opac_account_settings ADD COLUMN copies_show TEXT
                 CHECK (copies_show IN ('home', 'holding', 'both'))",
            ),
            (
                "branch_facets",
                "ALTER TABLE opac_account_settings ADD COLUMN branch_facets TEXT
                 CHECK (branch_facets IN ('home', 'holding', 'both'))",
            ),
        ],
    )?;
    connection.execute_batch(
        "CREATE TRIGGER IF NOT EXISTS availability_branch_changed
             AFTER UPDATE OF holding_branch ON items
             WHEN OLD.holding_branch <> NEW.holding_branch BEGIN
             INSERT OR IGNORE INTO availability_changes (instance_id) VALUES (NEW.instance_id);
         END;",
    )
}

/// Migration 460: where a search looks (docs/specs/opac/branches.md, items 5 to 9): the
/// groups of branches the public and the staff may look in, none at first, and the two
/// choices of the OPAC, empty at first, which is Koha's default.
pub(crate) fn add_search_place_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "branch_groups",
        &[
            (
                "public_search",
                "ALTER TABLE branch_groups ADD COLUMN public_search INTEGER NOT NULL
                 DEFAULT 0 CHECK (public_search IN (0, 1))",
            ),
            (
                "staff_search",
                "ALTER TABLE branch_groups ADD COLUMN staff_search INTEGER NOT NULL
                 DEFAULT 0 CHECK (staff_search IN (0, 1))",
            ),
        ],
    )?;
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "place_looks_at",
                "ALTER TABLE opac_account_settings ADD COLUMN place_looks_at TEXT
                 CHECK (place_looks_at IN ('homebranch', 'holdingbranch', 'both'))",
            ),
            (
                "own_branch_first",
                "ALTER TABLE opac_account_settings ADD COLUMN own_branch_first INTEGER
                 CHECK (own_branch_first IN (0, 1))",
            ),
        ],
    )
}

/// Migration 462: the branches in the OPAC (docs/specs/opac/branches.md, items 10 to 13): the
/// two choices, empty at first, which is Koha's default, and the branches the public does not
/// see, none at first.
pub(crate) fn add_branch_page_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "branch_pages",
                "ALTER TABLE opac_account_settings ADD COLUMN branch_pages INTEGER
                 CHECK (branch_pages IN (0, 1))",
            ),
            (
                "news_of_any_branch",
                "ALTER TABLE opac_account_settings ADD COLUMN news_of_any_branch INTEGER
                 CHECK (news_of_any_branch IN (0, 1))",
            ),
        ],
    )?;
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS branches_not_public (
             branch_id INTEGER PRIMARY KEY REFERENCES branches (id) ON DELETE CASCADE
         ) STRICT;",
    )
}

/// Migration 465: what the staff of a group of branches see and change together
/// (docs/specs/operations/branch-groups.md, items 11b and 11c), nothing at first.
pub(crate) fn add_group_staff_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "branch_groups",
        &[
            (
                "patrons_seen",
                "ALTER TABLE branch_groups ADD COLUMN patrons_seen INTEGER NOT NULL
                 DEFAULT 0 CHECK (patrons_seen IN (0, 1))",
            ),
            (
                "items_changed",
                "ALTER TABLE branch_groups ADD COLUMN items_changed INTEGER NOT NULL
                 DEFAULT 0 CHECK (items_changed IN (0, 1))",
            ),
        ],
    )
}

/// Migration 468: the branch the list of results says of the copies available
/// (docs/specs/opac/branches.md, item 1a), and whether an Item whose waiting hold is
/// cancelled is sent at once (docs/specs/circulation/holds.md, item 35); empty at first,
/// which is Koha's default.
pub(crate) fn add_results_and_sending_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[(
            "results_show",
            "ALTER TABLE opac_account_settings ADD COLUMN results_show TEXT
             CHECK (results_show IN ('homebranch', 'holdingbranch'))",
        )],
    )?;
    add_missing(
        connection,
        &[(
            "send_when_cancelled",
            "ALTER TABLE circulation_settings ADD COLUMN send_when_cancelled INTEGER
             CHECK (send_when_cancelled IN (0, 1))",
        )],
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
pub(crate) fn add_missing_to(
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

/// Who sees the reading lists and whether they say who teaches (migration 419;
/// docs/specs/circulation/course-reserves.md, item 26c), empty at first.
const READING_LIST_COLUMNS: [(&str, &str); 2] = [
    (
        "public_reading_lists",
        "ALTER TABLE opac_account_settings ADD COLUMN public_reading_lists INTEGER
         CHECK (public_reading_lists IN (0, 1))",
    ),
    (
        "reading_list_instructors",
        "ALTER TABLE opac_account_settings ADD COLUMN reading_list_instructors INTEGER
         CHECK (reading_list_instructors IN (0, 1))",
    ),
];

/// Migration 419: adds the columns of the choices above.
pub(crate) fn add_reading_list_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(connection, "opac_account_settings", &READING_LIST_COLUMNS)
}

/// How many days before its last one a period of a course is said to end (migration 426;
/// policy-choices.md, item 106), empty at first.
const COURSE_END_COLUMNS: [(&str, &str); 1] = [(
    "course_end_notice_days",
    "ALTER TABLE circulation_settings ADD COLUMN course_end_notice_days INTEGER
         CHECK (course_end_notice_days BETWEEN 0 AND 4294967295)",
)];

/// Migration 420: adds the column of the choice above, and the day an Item was put back.
pub(crate) fn add_course_end_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(connection, &COURSE_END_COLUMNS)?;
    add_missing_to(
        connection,
        "course_item_rules",
        &[(
            "put_back_on",
            "ALTER TABLE course_item_rules ADD COLUMN put_back_on TEXT",
        )],
    )
}

/// Migration 473: adds whether an e-mail address registers once on the OPAC and who hears of
/// the registrations (docs/specs/operations/policy-choices.md, item 142), empty at first.
pub(crate) fn add_registration_mail_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "self_registration_unique_email",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN self_registration_unique_email INTEGER
                   CHECK (self_registration_unique_email IN (0, 1))",
            ),
            (
                "registration_mail",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN registration_mail TEXT
                   CHECK (registration_mail IN ('none', 'BranchEmailAddress',
                              'KohaAdminEmailAddress', 'EmailAddressForPatronRegistrations'))",
            ),
            (
                "registration_mail_address",
                "ALTER TABLE opac_account_settings
                   ADD COLUMN registration_mail_address TEXT
                   CHECK (length(registration_mail_address) <= 254)",
            ),
        ],
    )
}

/// Migration 474: adds whether the desk checks the parts of an Item
/// (docs/specs/operations/policy-choices.md, item 143), empty at first.
pub(crate) fn add_confirm_parts_column(connection: &Connection) -> rusqlite::Result<()> {
    add_missing(
        connection,
        &[(
            "confirm_parts",
            "ALTER TABLE circulation_settings ADD COLUMN confirm_parts INTEGER
             CHECK (confirm_parts IN (0, 1))",
        )],
    )
}

/// Migration 475: adds which kinds of note the OPAC leaves out and which computers see the
/// records hidden from it (docs/specs/operations/policy-choices.md, item 144), empty at first.
pub(crate) fn add_hidden_from_public_columns(connection: &Connection) -> rusqlite::Result<()> {
    add_missing_to(
        connection,
        "opac_account_settings",
        &[
            (
                "hidden_records_networks",
                "ALTER TABLE opac_account_settings ADD COLUMN hidden_records_networks TEXT
                   CHECK (length(hidden_records_networks) <= 1000)",
            ),
            (
                "hidden_notes",
                "ALTER TABLE opac_account_settings ADD COLUMN hidden_notes TEXT
                   CHECK (length(hidden_notes) <= 400)",
            ),
        ],
    )
}
