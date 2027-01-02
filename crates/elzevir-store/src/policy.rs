// SPDX-License-Identifier: GPL-3.0-or-later
//! The one place the store takes the circulation policy from (ADR 0021, item 1). A command
//! asks [`crate::WriteTx::circulation_policy`] once and hands the policy down to every step
//! that applies it; the readers ask it through [`CirculationPolicies`], so no channel builds
//! its own. Both read the institution row in the operation's own transaction, so a choice
//! saved on screen applies to the next operation, with no cache to empty.

use elzevir_app::catalog::CatalogReadError;
use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::marc_mapping::{KohaPrices, WarningField};
use elzevir_app::policy::CirculationPolicies;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::article_copies::{CopyFields, CopyFormats, CopyLink};
use elzevir_domain::audience::YoungerThanAudience;
use elzevir_domain::author_facts::ShownFacts;
use elzevir_domain::barcode_filter::BarcodeFilter;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::catalog::Money;
use elzevir_domain::category_move::OnCategoryChange;
use elzevir_domain::checkout::LostItemCheckout;
use elzevir_domain::checkout::OverduesBlockCheckout;
use elzevir_domain::checkout::TerminalHeldItems;
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::due_date::ConsiderLibraryHours;
use elzevir_domain::expired_patron::ExpiredPatronBlocks;
use elzevir_domain::fine::FinesCalendar;
use elzevir_domain::guarantor::SharedFields;
use elzevir_domain::hidden_notes::HiddenNotes;
use elzevir_domain::high_holds::{HighHoldsControl, IgnoredStatuses};
use elzevir_domain::hold::{HoldPickup, TerminalCancellation};
use elzevir_domain::hold_days::RequiredHoldDays;
use elzevir_domain::hold_end::HoldEndUnit;
use elzevir_domain::hold_fee::HoldFeeMoment;
use elzevir_domain::hold_fee::TitleHoldFee;
use elzevir_domain::hold_pickup::MovableStatuses;
use elzevir_domain::holds_to_pull::{PullBy, PullLoss};
use elzevir_domain::interlibrary_notices::RequestMails;
use elzevir_domain::item_fields::ItemFields;
use elzevir_domain::kept_for::KeptFor;
use elzevir_domain::loan_counts::LoanCountFields;
use elzevir_domain::notice::{OverdueNoticeOf, OverdueRestrictionEnd};
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::opac_policy::{ItemPlace, LibraryNetworks, OpacRow, SavingsPages, SignInWith};
use elzevir_domain::organization_code::OrganizationCode;
use elzevir_domain::overlay::{FieldGroups, OverlayRules};
use elzevir_domain::part_order::PartOrder;
use elzevir_domain::patron::EnrolmentRenewalBase;
use elzevir_domain::patron::PatronId;
use elzevir_domain::patron::{AgeLimit, CardLength};
use elzevir_domain::patron_activity::Activities;
use elzevir_domain::patron_form::{FormFields, PatronForm};
use elzevir_domain::player_sites::PlayerSites;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::policy_consent::PolicyConsent;
use elzevir_domain::previous_loan::AskPreviousLoan;
use elzevir_domain::receipt_number::{NumberedCredits, ReceiptNumbering};
use elzevir_domain::registration_mail::RegistrationMail;
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::return_claim::ClaimCharge;
use elzevir_domain::rule_branch::{
    HoldRules, ItemBranch, LoanRules, RenewalCounted, ReturnAt, ReturnRules,
};
use elzevir_domain::search_order::Sort;
use elzevir_domain::self_service::OwnDeviceLoans;
use elzevir_domain::serial::history::IssueCount;
use elzevir_domain::service_idle::ServiceIdle;
use elzevir_domain::staff_policy::{FirstWeekday, SecondFactorUse, StaffPolicy, StaffRow};
use elzevir_domain::subscription_copy::LeftEmpty;
use elzevir_domain::suggestion::{FieldUse, SuggestionMail};
use elzevir_domain::suspension::SuspensionsCalendar;
use elzevir_domain::symbology::CardCode;
use elzevir_domain::technical_policy::{
    CallNumberFrom, OrderColumns, TechnicalFile, TechnicalPolicy, TechnicalRow,
};
use elzevir_domain::uncounted_debts::UncountedDebts;
use elzevir_domain::withdrawal::WithdrawalBlocks;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, Row};
use std::borrow::Cow;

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
#[expect(clippy::too_many_lines, reason = "one line for each column")]
pub(crate) fn opac_row(connection: &Connection) -> rusqlite::Result<OpacRow> {
    Ok(connection
        .query_row(
            "SELECT patron_details, approve_details, password_change, maintenance, row_version,
                    public_catalog, patron_accounts, renewals, hold_requests,
                    sign_in_with, virtual_card, virtual_card_code, savings,
                    library_networks, password_reset, list_sharing,
                    self_registration, self_registration_verify, self_registration_waiting_days,
                    EXISTS (SELECT 1 FROM patron_categories WHERE registration_waits = 1),
                    opac_search_order, others_suggestions, visitor_suggestions,
                    new_suggestion_mail, suggestion_mail_address, purchase_suggestions,
                    suggestion_author, suggestion_publisher, suggestion_place,
                    suggestion_series, suggestion_isbn, suggestion_year, suggestion_quantity,
                    suggestion_format, suggestion_reason, suggestion_note, suggestion_branch,
                    max_open_suggestions, max_total_suggestions, suggestion_period_days,
                    public_reading_lists, reading_list_instructors,
                    approved_at_once, over_limit_waits,
                    copies_show, branch_facets, request_mails, request_mail_address,
                    place_looks_at, own_branch_first,
                    branch_pages, news_of_any_branch,
                    (SELECT count(*) > 1
                            OR coalesce(max(coalesce(address, phone, email, url)), '') <> ''
                       FROM branches
                      WHERE id NOT IN (SELECT branch_id FROM branches_not_public)),
                    loan_terms, loan_terms_answers, copy_terms, copy_terms_answers,
                    results_show,
                    status_names,
                    self_registration_unique_email, registration_mail,
                    registration_mail_address, hidden_records_networks, hidden_notes,
                    author_information, patrons_by_institution_only,
                    sent_work_kinds, sent_embargo_months, sent_file_megabytes, sent_only_pdf,
                    sent_declaration,
                    copies_wanted, copies_wanted_of_title, copies_wanted_of_item,
                    copies_formats, copies_follow_host, copies_link
               FROM opac_account_settings WHERE id = 1",
            [],
            |row| {
                Ok(OpacRow {
                    patron_details: flag(row, 0)?,
                    approve_details: flag(row, 1)?,
                    password_change: flag(row, 2)?,
                    maintenance: flag(row, 3)?,
                    row_version: row.get(4)?,
                    public_catalog: flag(row, 5)?,
                    patron_accounts: flag(row, 6)?,
                    renewals: flag(row, 7)?,
                    hold_requests: flag(row, 8)?,
                    sign_in_with: named(row, 9, SignInWith::from_name)?,
                    virtual_card: flag(row, 10)?,
                    virtual_card_code: named(row, 11, CardCode::from_koha)?,
                    savings: text(row, 12)?.as_deref().map(SavingsPages::from_text),
                    public_reading_lists: flag(row, 40)?,
                    reading_list_instructors: flag(row, 41)?,
                    // The writer keeps only what is read; another text is no network.
                    library_networks: text(row, 13)?.map(|saved| LibraryNetworks::read(&saved)),
                    password_reset: flag(row, 14)?,
                    list_sharing: flag(row, 15)?,
                    self_registration: flag(row, 16)?,
                    self_registration_verify: flag(row, 17)?,
                    self_registration_waiting_days: row.get(18)?,
                    registration_category_marked: row.get(19)?,
                    opac_search_order: named(row, 20, Sort::from_name)?,
                    approved_at_once: flag(row, 42)?,
                    over_limit_waits: flag(row, 43)?,
                    request_mails: text(row, 46)?.as_deref().map(RequestMails::from_text),
                    request_mail_address: text(row, 47)?,
                    loan_terms: text(row, 53)?,
                    loan_terms_answers: text(row, 54)?,
                    copy_terms: text(row, 55)?,
                    copy_terms_answers: text(row, 56)?,
                    status_names: text(row, 58)?,
                    copies_wanted: text(row, 71)?.as_deref().map(CopyFields::from_text),
                    copies_wanted_of_title: text(row, 72)?.as_deref().map(CopyFields::from_text),
                    copies_wanted_of_item: text(row, 73)?.as_deref().map(CopyFields::from_text),
                    copies_formats: text(row, 74)?.as_deref().map(CopyFormats::from_text),
                    copies_follow_host: flag(row, 75)?,
                    copies_link: named(row, 76, CopyLink::from_name)?,
                    self_registration_unique_email: flag(row, 59)?,
                    registration_mail: named(row, 60, RegistrationMail::from_name)?,
                    registration_mail_address: text(row, 61)?,
                    hidden_records_networks: text(row, 62)?.as_deref().map(LibraryNetworks::read),
                    hidden_notes: text(row, 63)?.as_deref().map(HiddenNotes::from_text),
                    author_information: text(row, 64)?.as_deref().map(ShownFacts::from_text),
                    patrons_by_institution_only: flag(row, 65)?,
                    sent_work_kinds: text(row, 66)?,
                    sent_embargo_months: row.get(67)?,
                    sent_file_megabytes: row.get(68)?,
                    sent_only_pdf: flag(row, 69)?,
                    sent_declaration: text(row, 70)?,
                    others_suggestions: flag(row, 21)?,
                    visitor_suggestions: flag(row, 22)?,
                    new_suggestion_mail: named(row, 23, SuggestionMail::from_name)?,
                    suggestion_mail_address: text(row, 24)?,
                    purchase_suggestions: flag(row, 25)?,
                    suggestion_fields: {
                        let mut fields = [None; 11];
                        for (field, column) in fields.iter_mut().zip(26..) {
                            *field = named(row, column, FieldUse::from_name)?;
                        }
                        fields
                    },
                    max_open_suggestions: row.get(37)?,
                    max_total_suggestions: row.get(38)?,
                    suggestion_period_days: row.get(39)?,
                    copies_show: named(row, 44, ItemPlace::from_name)?,
                    branch_facets: named(row, 45, ItemPlace::from_name)?,
                    place_looks_at: named(row, 48, ItemPlace::from_name)?,
                    own_branch_first: flag(row, 49)?,
                    branch_pages: flag(row, 50)?,
                    news_of_any_branch: flag(row, 51)?,
                    branches_to_show: row.get(52)?,
                    results_show: named(row, 57, ItemPlace::from_name)?,
                })
            },
        )
        .optional()?
        .unwrap_or(OpacRow::EMPTY))
}

/// The code the library signs its records with (docs/specs/catalog/authority-export.md, item
/// 4a). It has no key in the file.
pub(crate) fn organization_code(connection: &Connection) -> rusqlite::Result<OrganizationCode> {
    let row = staff_row(connection)?;
    Ok(StaffPolicy::resolve(&row).organization_code().value)
}

/// The institution row of the `technical` domain, `technical_settings`; empty when a fixture
/// rebuilt an older schema without it.
pub(crate) fn technical_row(connection: &Connection) -> rusqlite::Result<TechnicalRow> {
    Ok(connection
        .query_row(
            "SELECT row_version, create_items, fund_values_include_tax, price_rounding,
                    orders_from, orders_reply_to,
                    carry_notes, previous_issue_loanable, renewal_adds_suggestion, routing_lists,
                    routing_adds_holds, staff_issue_count, opac_issue_count,
                    claims_from, claims_reply_to,
                    order_columns, order_text,
                    unique_inventory_number, existing_headings_only, copy_leaves_empty,
                    content_warning_field, field_help_address,
                    authority_hierarchy, related_terms_in_search,
                    consider_heading_use, show_heading_use,
                    import_protected, import_fills, import_joins, import_keeps_missing,
                    online_notice_days, player_sites, staff_api_call_days,
                    koha_item_prices, call_number_from
               FROM technical_settings WHERE id = 1",
            [],
            |row| {
                Ok(TechnicalRow {
                    row_version: row.get(0)?,
                    create_items: named(row, 1, ItemsMade::from_name)?,
                    fund_values_include_tax: flag(row, 2)?,
                    price_rounding: named(row, 3, PriceRounding::from_name)?,
                    orders_from: row.get(4)?,
                    orders_reply_to: row.get(5)?,
                    carry_notes: flag(row, 6)?,
                    previous_issue_loanable: flag(row, 7)?,
                    renewal_adds_suggestion: flag(row, 8)?,
                    routing_lists: flag(row, 9)?,
                    routing_adds_holds: flag(row, 10)?,
                    staff_issue_count: row.get::<_, Option<u32>>(11)?.and_then(IssueCount::typed),
                    opac_issue_count: row.get::<_, Option<u32>>(12)?.and_then(IssueCount::typed),
                    claims_from: row.get(13)?,
                    claims_reply_to: row.get(14)?,
                    order_columns: named(row, 15, OrderColumns::from_name)?,
                    order_text: row.get(16)?,
                    unique_inventory_number: flag(row, 17)?,
                    existing_headings_only: flag(row, 18)?,
                    copy_leaves_empty: text(row, 19)?.as_deref().map(LeftEmpty::from_text),
                    content_warning_field: text(row, 20)?,
                    field_help_address: text(row, 21)?,
                    authority_hierarchy: flag(row, 22)?,
                    related_terms_in_search: flag(row, 23)?,
                    consider_heading_use: flag(row, 24)?,
                    show_heading_use: flag(row, 25)?,
                    import_protected: text(row, 26)?.as_deref().map(FieldGroups::from_text),
                    import_fills: text(row, 27)?.as_deref().map(FieldGroups::from_text),
                    import_joins: text(row, 28)?.as_deref().map(FieldGroups::from_text),
                    import_keeps_missing: text(row, 29)?.as_deref().map(FieldGroups::from_text),
                    online_notice_days: row.get(30)?,
                    // The writer keeps only what is read; another text is no site.
                    player_sites: text(row, 31)?.as_deref().and_then(PlayerSites::parse),
                    staff_api_call_days: row.get(32)?,
                    koha_item_prices: flag(row, 33)?,
                    call_number_from: named(row, 34, CallNumberFrom::from_name)?,
                })
            },
        )
        .optional()?
        .unwrap_or(TechnicalRow::EMPTY))
}

/// What an import that replaces a record does to each group of fields
/// (docs/specs/catalog/record-matching.md, items 18 to 25).
pub(crate) fn overlay_rules(connection: &Connection) -> rusqlite::Result<OverlayRules> {
    let row = technical_row(connection)?;
    Ok(TechnicalPolicy::resolve(&TechnicalFile::default(), &row).overlay_rules())
}

/// The field where the library's files keep content warnings (docs/specs/catalog/
/// marc21-mapping.md, "Content warnings").
pub(crate) fn warning_field(connection: &Connection) -> rusqlite::Result<Option<WarningField>> {
    let tag = technical_row(connection)?.content_warning_field;
    Ok(tag.as_deref().and_then(WarningField::read))
}

/// Which classification gives its number to an Item that came without a call number
/// (docs/specs/catalog/items.md, item 56).
pub(crate) fn call_number_from(connection: &Connection) -> rusqlite::Result<CallNumberFrom> {
    let row = technical_row(connection)?;
    let policy = TechnicalPolicy::resolve(&TechnicalFile::default(), &row);
    Ok(policy.call_number_from().value)
}

/// How an import keeps an Item's prices, when the library chose Koha's way; `today` is the
/// day an Item that brings none gets (docs/specs/catalog/items.md, item 54a).
pub(crate) fn koha_prices(
    connection: &Connection,
    today: Option<Date>,
) -> rusqlite::Result<Option<KohaPrices>> {
    let chosen = technical_row(connection)?.koha_item_prices == Some(true);
    Ok(chosen.then_some(KohaPrices { today }))
}

impl ElzevirStore {
    /// Which classification gives its number to an Item that an import brings without a call
    /// number.
    ///
    /// # Errors
    ///
    /// When storage fails.
    pub fn call_number_from(&self) -> Result<CallNumberFrom, CatalogReadError> {
        self.readers()
            .read(call_number_from)
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    /// How an import of this library keeps an Item's prices, when it chose Koha's way.
    ///
    /// # Errors
    ///
    /// When storage fails.
    pub fn koha_prices(&self, today: Date) -> Result<Option<KohaPrices>, CatalogReadError> {
        self.readers()
            .read(|connection| koha_prices(connection, Some(today)))
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }

    /// The field where the files of this library keep content warnings, for an import.
    ///
    /// # Errors
    ///
    /// When storage fails.
    pub fn warning_field(&self) -> Result<Option<WarningField>, CatalogReadError> {
        self.readers()
            .read(warning_field)
            .map_err(|error: rusqlite::Error| CatalogReadError(error.to_string()))
    }
}

/// The institution row of the `staff` domain, `staff_settings`; empty when a fixture rebuilt
/// a schema without it.
pub(crate) fn staff_row(connection: &Connection) -> rusqlite::Result<StaffRow> {
    Ok(connection
        .query_row(
            "SELECT protect_system_accounts, record_sign_ins, row_version,
                    wrong_passwords_before_wait, session_minutes, desk_sounds,
                    first_weekday, limited_item_fields, own_branch_items,
                    ask_branch,
                    branch_by_network,
                    branch_only_from_network,
                    loan_rules_at_session_branch,
                    overdue_notices_at_session_branch,
                    patron_suggestions,
                    requests_of_own_branches,
                    transfers_need_every_branch,
                    hide_patron_contacts, staff_see_history, staff_search_order,
                    part_order, organization_code,
                    branches_kept_apart,
                    notice_texts_at_session_branch, browse_results, last_patrons,
                    staff_by_institution_only, second_factor,
                    second_factor_after_institution
               FROM staff_settings WHERE id = 1",
            [],
            |row| {
                Ok(StaffRow {
                    protect_system_accounts: flag(row, 0)?,
                    record_sign_ins: flag(row, 1)?,
                    row_version: row.get(2)?,
                    wrong_passwords_before_wait: row.get(3)?,
                    session_minutes: row.get(4)?,
                    desk_sounds: flag(row, 5)?,
                    first_weekday: named(row, 6, FirstWeekday::from_koha)?,
                    limited_item_fields: row
                        .get::<_, Option<String>>(7)?
                        .map(|names| ItemFields::from_names(&names)),
                    own_branch_items: flag(row, 8)?,
                    ask_branch: flag(row, 9)?,
                    branch_by_network: flag(row, 10)?,
                    branch_only_from_network: flag(row, 11)?,
                    loan_rules_at_session_branch: flag(row, 12)?,
                    overdue_notices_at_session_branch: flag(row, 13)?,
                    patron_suggestions: flag(row, 14)?,
                    requests_of_own_branches: flag(row, 15)?,
                    transfers_need_every_branch: flag(row, 16)?,
                    branches_kept_apart: flag(row, 22)?,
                    hide_patron_contacts: flag(row, 17)?,
                    staff_see_history: flag(row, 18)?,
                    staff_search_order: named(row, 19, Sort::from_name)?,
                    part_order: named(row, 20, PartOrder::from_name)?,
                    // The writer keeps only what is read; another text is no code.
                    organization_code: text(row, 21)?.map(|code| {
                        OrganizationCode::read(&code).unwrap_or(OrganizationCode::NONE)
                    }),
                    notice_texts_at_session_branch: flag(row, 23)?,
                    browse_results: flag(row, 24)?,
                    last_patrons: row.get(25)?,
                    staff_by_institution_only: flag(row, 26)?,
                    second_factor: named(row, 27, SecondFactorUse::from_name)?,
                    second_factor_after_institution: flag(row, 28)?,
                })
            },
        )
        .optional()?
        .unwrap_or(StaffRow::EMPTY))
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

/// The institution row, `circulation_settings`; empty when a fixture rebuilt a schema
/// without it.
#[expect(clippy::too_many_lines, reason = "one line for each column")]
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
                    membership_expiry_days_notice, hold_reminder_days, welcome_email,
                    password_change_email, payment_receipt_email, patron_required_fields,
                    patron_hidden_fields, notify_borrower_departure, cardnumber_shortest,
                    cardnumber_longest, dependent_prefill_fields,
                    update_expiry_date_on_category_change,
                    update_messaging_prefs_on_category_change, service_idle, renewal_notice,
                    hold_placed_patron_email, hold_placed_library_email,
                    print_notices_max_lines, email_overdues_no_email,
                    item_barcode_fallback_search, restrict_failed_notices,
                    patron_changes_pickup, patron_loan_notes, patron_age_restriction,
                    patron_self_registration_age_restriction, show_patron_first_name,
                    notice_email, policy_consent, unsubscribe_reflection_days,
                    change_staff_password, patron_folded_fields, require_payment_method,
                    loan_count_fields, renewal_base, automatic_renewal_base,
                    automatic_renewal_notices, patrons_control_automatic_renewal,
                    on_site_checkouts, record_local_use, enrolment_renewal_base,
                    patrons_suspend_holds, expire_waiting_holds, total_holds_limit,
                    allow_too_many_override, allow_not_for_loan_override, lost_item_checkout,
                    block_withdrawn_returns, block_lost_returns, overdues_block_checkout,
                    restriction_blocks_renewing, auto_return_checked_out, hold_for_suggester,
                    claim_returned_charge_fee, claim_returned_lost_value, charge_lost_items,
                    forgive_lost_item_fine, lost_refund_days, paid_lost_refund_days,
                    auto_use_credits, category_change_by_age, allow_several_copies,
                    fill_holds_at_checkin, holds_on_damaged_items, holds_on_own_loans,
                    claim_returned_term_days, claim_returned_warning_threshold,
                    clean_up_return_claims_days, pickup_skips_closed_days,
                    expire_holds_on_closed_days, overdue_restriction_end,
                    debt_blocks_automatic_renewal, renew_when_copies_fill_holds,
                    block_withdrawing_when, fee_on_category_change,
                    update_item_lost_status_when_paid, update_item_lost_status_when_writeoff,
                    allow_held_item_checkout, barcode_filter,
                    can_mark_holds_to_pull_as_lost, update_item_when_lost_from_hold_list,
                    default_pickup, use_discharge, default_end, default_end_after,
                    default_end_unit, later_day, patrons_choose_later_day, required_days,
                    count_days_ahead, later_day_blocks_renewal, expired_patron_may_not,
                    credits_lower_renewal_debt, staff_set_automatic_renewal,
                    renew_when_fine_is_paid, discharge_on_date_at_once, pickup_where_on_shelf,
                    patron_notes, terminal_holds_wait,
                    kept_patron_reports, kept_reports, allow_hold_policy_override,
                    pass_expired_hold_on, print_slip_when_set_aside, several_titles, several_items,
                    hold_fee_mode, title_hold_fee,
                    holds_per_item,
                    offline_oldest_days, offline_payments, rental_skips_closed_days,
                    confirm_rental_fee, list_asks_debt_once,
                    on_site_counts_in_limit,
                    switch_on_site,
                    on_site_when_blocked,
                    keep_on_site,
                    patrons_choose_pickup, last_borrowers, last_borrowers_days,
                    patron_activity,
                    younger_than_audience,
                    difference_closed_alone, require_cash_session,
                    ask_previous_loan, previous_loan_days,
                    receipt_numbering, numbered_credits, open_receipt_after_payment,
                    loan_rules_of, item_branch, hold_rules_of,
                    terminal_lends_held_items,
                    terminal_lends_lent_items,
                    terminal_asks_to_cancel,
                    terminal_tells_messages,
                    terminal_tells_location,
                    return_rules_of, return_at, send_back_at_once,
                    any_edition, any_edition_fee_each,
                    loss_rules_of, refund_rules_of,
                    opac_renewals_for, api_renewals_for,
                    course_end_notice_days,
                    hold_other_branches,
                    pull_by,
                    pull_shuffled, pull_skips_closed,
                    late_after_days, overdue_notice_of,
                    send_when_cancelled,
                    allow_renewal_limit_override, allow_renewal_debt_override,
                    allow_renewal_on_hold_override, renewal_exception_passes_rest,
                    copy_to_guarantors, tell_waiting_holds_at_checkin, tell_debt_at_checkin, confirm_parts,
                    debts_not_counted, recall_goes_first, opening_hours, hold_by_volume,
                    hold_item_in_kit, own_device_loans, own_device_with_debt, item_limits,
                    consent_months, past_visit_days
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
                    overdues_block_renewing: named(row, 8, OverduesBlockRenewing::from_koha)?,
                    fines_calendar: named(row, 9, FinesCalendar::from_koha)?,
                    fines_include_grace_period: row.get(10)?,
                    charge_fines_on_closed_days: row.get(11)?,
                    suspensions_calendar: named(row, 12, SuspensionsCalendar::from_koha)?,
                    cumulative_restriction_periods: row.get(13)?,
                    overdue_notice_calendar: row.get(14)?,
                    decrease_loan_high_holds: row.get(15)?,
                    decrease_loan_high_holds_control: named(row, 16, HighHoldsControl::from_koha)?,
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
                    notify_borrower_departure: whole(row, 27)?,
                    cardnumber_shortest: whole(row, 28)?,
                    cardnumber_longest: whole(row, 29)?,
                    dependent_prefill_fields: text(row, 30)?
                        .as_deref()
                        .map(SharedFields::from_names),
                    update_expiry_date_on_category_change: on_change(row, 31)?,
                    update_messaging_prefs_on_category_change: on_change(row, 32)?,
                    service_idle: named(row, 33, ServiceIdle::from_name)?,
                    renewal_notice: row.get(34)?,
                    hold_placed_patron_email: row.get(35)?,
                    hold_placed_library_email: row.get(36)?,
                    print_notices_max_lines: whole(row, 37)?,
                    email_overdues_no_email: row.get(38)?,
                    item_barcode_fallback_search: row.get(39)?,
                    restrict_failed_notices: row.get(40)?,
                    patron_changes_pickup: text(row, 41)?
                        .as_deref()
                        .map(MovableStatuses::from_koha),
                    patron_loan_notes: row.get(42)?,
                    patron_age_restriction: whole(row, 43)?,
                    patron_self_registration_age_restriction: whole(row, 44)?,
                    show_patron_first_name: row.get(45)?,
                    notice_email: named(row, 46, NoticeEmail::from_name)?,
                    policy_consent: named(row, 47, PolicyConsent::from_name)?,
                    unsubscribe_reflection_days: whole(row, 48)?,
                    change_staff_password: row.get(49)?,
                    patron_folded_fields: form_fields(row, 50)?,
                    require_payment_method: row.get(51)?,
                    loan_count_fields: text(row, 52)?.as_deref().map(LoanCountFields::from_text),
                    renewal_base: named(row, 53, RenewalBase::from_koha)?,
                    automatic_renewal_base: named(row, 54, RenewalBase::from_koha)?,
                    automatic_renewal_notices: row
                        .get::<_, Option<String>>(55)?
                        .map(|saved| saved == "preferences"),
                    patrons_control_automatic_renewal: flag(row, 56)?,
                    on_site_checkouts: flag(row, 57)?,
                    record_local_use: flag(row, 58)?,
                    enrolment_renewal_base: named(row, 59, EnrolmentRenewalBase::from_koha)?,
                    patrons_suspend_holds: flag(row, 60)?,
                    expire_waiting_holds: flag(row, 61)?,
                    total_holds_limit: whole(row, 62)?,
                    allow_too_many_override: flag(row, 63)?,
                    allow_not_for_loan_override: flag(row, 64)?,
                    lost_item_checkout: named(row, 65, LostItemCheckout::from_koha)?,
                    block_withdrawn_returns: flag(row, 66)?,
                    block_lost_returns: flag(row, 67)?,
                    overdues_block_checkout: named(row, 68, OverduesBlockCheckout::from_koha)?,
                    restriction_blocks_renewing: flag(row, 69)?,
                    auto_return_checked_out: flag(row, 70)?,
                    hold_for_suggester: flag(row, 71)?,
                    claim_returned_charge_fee: named(row, 72, ClaimCharge::from_koha)?,
                    claim_returned_lost_value: whole(row, 73)?,
                    charge_lost_items: flag(row, 74)?,
                    forgive_lost_item_fine: flag(row, 75)?,
                    lost_refund_days: whole(row, 76)?,
                    paid_lost_refund_days: whole(row, 77)?,
                    auto_use_credits: flag(row, 78)?,
                    category_change_by_age: row.get(79)?,
                    allow_several_copies: flag(row, 80)?,
                    fill_holds_at_checkin: flag(row, 81)?,
                    holds_on_damaged_items: flag(row, 82)?,
                    holds_on_own_loans: flag(row, 83)?,
                    claim_returned_term_days: whole(row, 84)?,
                    claim_returned_warning_threshold: whole(row, 85)?,
                    clean_up_return_claims_days: whole(row, 86)?,
                    pickup_skips_closed_days: flag(row, 87)?,
                    expire_holds_on_closed_days: flag(row, 88)?,
                    overdue_restriction_end: named(row, 89, OverdueRestrictionEnd::from_koha)?,
                    debt_blocks_automatic_renewal: flag(row, 90)?,
                    renew_when_copies_fill_holds: flag(row, 91)?,
                    block_withdrawing_when: row
                        .get::<_, Option<String>>(92)?
                        .as_deref()
                        .map(WithdrawalBlocks::from_koha),
                    fee_on_category_change: flag(row, 93)?,
                    update_item_lost_status_when_paid: whole(row, 94)?,
                    update_item_lost_status_when_writeoff: whole(row, 95)?,
                    allow_held_item_checkout: flag(row, 96)?,
                    barcode_filter: named(row, 97, BarcodeFilter::from_koha)?,
                    can_mark_holds_to_pull_as_lost: named(row, 98, PullLoss::from_koha)?,
                    update_item_when_lost_from_hold_list: whole(row, 99)?,
                    default_pickup: named(row, 100, HoldPickup::from_koha)?,
                    use_discharge: row.get(101)?,
                    default_hold_end: flag(row, 102)?,
                    default_hold_end_after: whole(row, 103)?,
                    default_hold_end_unit: named(row, 104, HoldEndUnit::from_koha)?,
                    holds_for_later_day: flag(row, 105)?,
                    patrons_choose_later_day: flag(row, 106)?,
                    required_hold_days: named(row, 107, RequiredHoldDays::from_name)?,
                    count_holds_days_ahead: whole(row, 108)?,
                    later_day_blocks_renewal: flag(row, 109)?,
                    expired_patron_may_not: row
                        .get::<_, Option<String>>(110)?
                        .as_deref()
                        .map(ExpiredPatronBlocks::from_koha),
                    credits_lower_renewal_debt: flag(row, 111)?,
                    staff_set_automatic_renewal: flag(row, 112)?,
                    renew_when_fine_is_paid: flag(row, 113)?,
                    discharge_on_date_at_once: flag(row, 114)?,
                    pickup_where_on_shelf: flag(row, 115)?,
                    patron_hold_notes: flag(row, 116)?,
                    terminal_holds_wait: flag(row, 117)?,
                    kept_patron_reports: named(row, 118, KeptFor::from_name)?,
                    kept_reports: named(row, 119, KeptFor::from_name)?,
                    allow_hold_policy_override: flag(row, 120)?,
                    pass_expired_hold_on: flag(row, 121)?,
                    print_slip_when_set_aside: flag(row, 122)?,
                    several_titles: flag(row, 123)?,
                    several_items: flag(row, 124)?,
                    hold_fee_mode: named(row, 125, HoldFeeMoment::from_koha)?,
                    title_hold_fee: named(row, 126, TitleHoldFee::from_koha)?,
                    holds_per_item: whole(row, 127)?,
                    offline_oldest_days: whole(row, 128)?,
                    offline_payments: flag(row, 129)?,
                    rental_skips_closed_days: flag(row, 130)?,
                    confirm_rental_fee: flag(row, 131)?,
                    list_asks_debt_once: flag(row, 132)?,
                    on_site_counts_in_limit: flag(row, 133)?,
                    switch_on_site: flag(row, 134)?,
                    on_site_when_blocked: flag(row, 135)?,
                    keep_on_site: flag(row, 136)?,
                    younger_than_audience: named(row, 141, YoungerThanAudience::from_name)?,
                    difference_closed_alone: row.get::<_, Option<i64>>(142)?.map(money_limit),
                    require_cash_session: flag(row, 143)?,
                    ask_previous_loan: named(row, 144, AskPreviousLoan::from_name)?,
                    previous_loan_days: whole(row, 145)?,
                    receipt_numbering: named(row, 146, ReceiptNumbering::from_koha)?,
                    numbered_credits: row
                        .get::<_, Option<String>>(147)?
                        .as_deref()
                        .map(NumberedCredits::from_text),
                    open_receipt_after_payment: flag(row, 148)?,
                    loan_rules_of: named(row, 149, LoanRules::from_koha)?,
                    item_branch: named(row, 150, ItemBranch::from_koha)?,
                    hold_rules_of: named(row, 151, HoldRules::from_koha)?,
                    terminal_lends_held_items: named(row, 152, TerminalHeldItems::from_name)?,
                    terminal_lends_lent_items: flag(row, 153)?,
                    terminal_asks_to_cancel: named(row, 154, TerminalCancellation::from_name)?,
                    terminal_tells_messages: flag(row, 155)?,
                    terminal_tells_location: flag(row, 156)?,
                    patrons_choose_pickup: flag(row, 137)?,
                    return_rules_of: named(row, 157, ReturnRules::from_koha)?,
                    return_at: named(row, 158, ReturnAt::from_koha)?,
                    send_back_at_once: flag(row, 159)?,
                    any_edition: flag(row, 160)?,
                    any_edition_fee_each: flag(row, 161)?,
                    last_borrowers: whole(row, 138)?,
                    last_borrowers_days: whole(row, 139)?,
                    loss_rules_of: named(row, 162, LoanRules::from_koha)?,
                    refund_rules_of: named(row, 163, ReturnRules::from_koha_refund)?,
                    patron_activity: row
                        .get::<_, Option<String>>(140)?
                        .as_deref()
                        .map(Activities::from_koha),
                    opac_renewals_for: named(row, 164, RenewalCounted::from_koha)?,
                    api_renewals_for: named(row, 165, RenewalCounted::from_koha)?,
                    course_end_notice_days: whole(row, 166)?,
                    hold_other_branches: flag(row, 167)?,
                    pull_by: named(row, 168, PullBy::from_name)?,
                    pull_shuffled: flag(row, 169)?,
                    pull_skips_closed: flag(row, 170)?,
                    transfer_late_after_days: whole(row, 171)?,
                    overdue_notice_of: named(row, 172, OverdueNoticeOf::from_koha)?,
                    send_when_cancelled: flag(row, 173)?,
                    allow_renewal_limit_override: flag(row, 174)?,
                    allow_renewal_debt_override: flag(row, 175)?,
                    allow_renewal_on_hold_override: flag(row, 176)?,
                    renewal_exception_passes_rest: flag(row, 177)?,
                    copy_to_guarantors: flag(row, 178)?,
                    tell_waiting_holds_at_checkin: flag(row, 179)?,
                    tell_debt_at_checkin: flag(row, 180)?,
                    confirm_parts: flag(row, 181)?,
                    debts_not_counted: text(row, 182)?.as_deref().map(UncountedDebts::from_text),
                    recall_goes_first: flag(row, 183)?,
                    opening_hours: named(row, 184, ConsiderLibraryHours::from_koha)?,
                    hold_by_volume: flag(row, 185)?,
                    hold_item_in_kit: flag(row, 186)?,
                    own_device_loans: named(row, 187, OwnDeviceLoans::from_name)?,
                    own_device_with_debt: flag(row, 188)?,
                    item_limits: flag(row, 189)?,
                    consent_months: whole(row, 190)?,
                    past_visit_days: whole(row, 191)?,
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

    fn circulation_policy_for(
        &self,
        patron: PatronId,
        desk: BranchId,
    ) -> Result<CirculationPolicy, CirculationDeskError> {
        self.readers()
            .read(|connection| {
                let policy = circulation_policy(connection, &self.circulation)?;
                crate::policy_exceptions::for_patron(connection, &policy, patron, Some(desk))
            })
            .map_err(|e| CirculationDeskError::Unavailable(e.to_string()))
    }
}
