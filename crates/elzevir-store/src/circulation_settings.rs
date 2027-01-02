// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices on SQLite (ADR 0021, item 4;
//! docs/specs/operations/policy-choices.md, items 12 to 16): one row of
//! `circulation_settings`, written through the writer. Each choice has its own statement,
//! chosen by an exhaustive match, so a choice added to the registry does not compile until
//! it says which column it writes.

use elzevir_app::audit_entities::{AuditEntity, CIRCULATION_SETTINGS};
use elzevir_app::circulation_settings::{
    Choice, ChoiceException, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    CirculationSettingsError, CirculationSettingsRefusal, CirculationSettingsStore, Impact,
    LoggedChange, Policies, PolicyLevel, PolicyRows,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_data::policy_choice::ChoiceDomain;
use elzevir_domain::account::DebitType;
use elzevir_domain::catalog::Money;
use elzevir_domain::hold_queue::HoldsPerItem;
use elzevir_domain::opac_policy::{OpacPolicy, SignInWith};
use elzevir_domain::policy::{CirculationFile, CirculationPolicy, CirculationRow, MoneyLimit};
use elzevir_domain::registration_mail::RegistrationMail;
use elzevir_domain::renewal::OverduesBlockRenewing;
use elzevir_domain::staff_policy::{SecondFactorUse, StaffPolicy};
use elzevir_domain::suggestion::SuggestionMail;
use elzevir_domain::symbology::CardCode;
use elzevir_domain::technical_policy::TechnicalPolicy;
use elzevir_domain::uncounted_debts::UncountedDebts;
use rusqlite::{Connection, params};

use crate::accounts::counts_to_loans;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// The value `choice`'s column holds: `NULL` empties it.
pub(crate) fn stored(choice: Choice, value: Option<ChoiceValue>) -> rusqlite::types::Value {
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
        // `check` has kept the text to what its form reads.
        Some(ChoiceValue::Text(text)) => Value::Text(text),
    }
}

/// The row's table of a choice, by its domain (ADR 0021, item 4).
const fn table(domain: ChoiceDomain) -> &'static str {
    match domain {
        ChoiceDomain::Circulation => "circulation_settings",
        ChoiceDomain::Opac => "opac_account_settings",
        ChoiceDomain::Catalog => "catalog_settings",
        ChoiceDomain::Staff => "staff_settings",
        ChoiceDomain::Technical => "technical_settings",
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
        ChoiceKey::AllowRenewalLimitOverride => "allow_renewal_limit_override",
        ChoiceKey::AllowRenewalDebtOverride => "allow_renewal_debt_override",
        ChoiceKey::AllowRenewalOnHoldOverride => "allow_renewal_on_hold_override",
        ChoiceKey::RenewalExceptionPassesRest => "renewal_exception_passes_rest",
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
        ChoiceKey::OverdueNoticeOf => "overdue_notice_of",
        ChoiceKey::NoticeTextsAtSessionBranch => "notice_texts_at_session_branch",
        ChoiceKey::LateAfterDays => "late_after_days",
        ChoiceKey::PullShuffled => "pull_shuffled",
        ChoiceKey::PullSkipsClosed => "pull_skips_closed",
        ChoiceKey::SendWhenCancelled => "send_when_cancelled",
        ChoiceKey::PullBy => "pull_by",
        ChoiceKey::HoldOtherBranches => "hold_other_branches",
        ChoiceKey::ReturnRulesOf => "return_rules_of",
        ChoiceKey::LossRulesOf => "loss_rules_of",
        ChoiceKey::RefundRulesOf => "refund_rules_of",
        ChoiceKey::OpacRenewalsFor => "opac_renewals_for",
        ChoiceKey::ApiRenewalsFor => "api_renewals_for",
        ChoiceKey::ReturnAt => "return_at",
        ChoiceKey::SendBackAtOnce => "send_back_at_once",
        ChoiceKey::PatronsChoosePickup => "patrons_choose_pickup",
        ChoiceKey::SeveralItems => "several_items",
        ChoiceKey::CourseEndNoticeDays => "course_end_notice_days",
        ChoiceKey::ConsentMonths => "consent_months",
        ChoiceKey::PastVisitDays => "past_visit_days",
        ChoiceKey::OfflineOldestDays => "offline_oldest_days",
        ChoiceKey::OfflinePayments => "offline_payments",
        ChoiceKey::OpeningHours => "opening_hours",
        ChoiceKey::HoldByVolume => "hold_by_volume",
        ChoiceKey::ItemLimits => "item_limits",
        ChoiceKey::HoldItemInKit => "hold_item_in_kit",
        ChoiceKey::RecallGoesFirst => "recall_goes_first",
        ChoiceKey::DifferenceClosedAlone => "difference_closed_alone",
        ChoiceKey::RequireCashSession => "require_cash_session",
        ChoiceKey::ReceiptNumbering => "receipt_numbering",
        ChoiceKey::NumberedCredits => "numbered_credits",
        ChoiceKey::DebtsNotCounted => "debts_not_counted",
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
        ChoiceKey::PublicReadingLists => "public_reading_lists",
        ChoiceKey::ReadingListInstructors => "reading_list_instructors",
        ChoiceKey::PatronAccounts => "patron_accounts",
        ChoiceKey::Renewals => "renewals",
        ChoiceKey::HoldRequests => "hold_requests",
        ChoiceKey::SentWorkKinds => "sent_work_kinds",
        ChoiceKey::SentEmbargoMonths => "sent_embargo_months",
        ChoiceKey::SentFileMegabytes => "sent_file_megabytes",
        ChoiceKey::SentOnlyPdf => "sent_only_pdf",
        ChoiceKey::SentDeclaration => "sent_declaration",
        ChoiceKey::ApprovedAtOnce => "approved_at_once",
        ChoiceKey::OverLimitWaits => "over_limit_waits",
        ChoiceKey::RequestMails => "request_mails",
        ChoiceKey::RequestMailAddress => "request_mail_address",
        ChoiceKey::LoanTerms => "loan_terms",
        ChoiceKey::LoanTermsAnswers => "loan_terms_answers",
        ChoiceKey::CopyTerms => "copy_terms",
        ChoiceKey::CopyTermsAnswers => "copy_terms_answers",
        ChoiceKey::CopiesWanted => "copies_wanted",
        ChoiceKey::CopiesWantedOfTitle => "copies_wanted_of_title",
        ChoiceKey::CopiesWantedOfItem => "copies_wanted_of_item",
        ChoiceKey::CopiesFormats => "copies_formats",
        ChoiceKey::CopiesFollowHost => "copies_follow_host",
        ChoiceKey::CopiesLink => "copies_link",
        ChoiceKey::StatusNames => "status_names",
        ChoiceKey::OthersSuggestions => "others_suggestions",
        ChoiceKey::VisitorSuggestions => "visitor_suggestions",
        ChoiceKey::NewSuggestionMail => "new_suggestion_mail",
        ChoiceKey::CreateItems => "create_items",
        ChoiceKey::FundValuesIncludeTax => "fund_values_include_tax",
        ChoiceKey::PriceRounding => "price_rounding",
        ChoiceKey::OrdersFrom => "orders_from",
        ChoiceKey::OrdersReplyTo => "orders_reply_to",
        ChoiceKey::OrderColumns => "order_columns",
        ChoiceKey::OrderText => "order_text",
        ChoiceKey::UniqueInventoryNumber => "unique_inventory_number",
        ChoiceKey::ExistingHeadingsOnly => "existing_headings_only",
        ChoiceKey::CarryNotes => "carry_notes",
        ChoiceKey::ConsiderHeadingUse => "consider_heading_use",
        ChoiceKey::ShowHeadingUse => "show_heading_use",
        ChoiceKey::AuthorityHierarchy => "authority_hierarchy",
        ChoiceKey::RelatedTermsInSearch => "related_terms_in_search",
        ChoiceKey::ContentWarningField => "content_warning_field",
        ChoiceKey::CallNumberFrom => "call_number_from",
        ChoiceKey::KohaItemPrices => "koha_item_prices",
        ChoiceKey::FieldHelpAddress => "field_help_address",
        ChoiceKey::PlayerSites => "player_sites",
        ChoiceKey::ImportProtected => "import_protected",
        ChoiceKey::ImportFills => "import_fills",
        ChoiceKey::ImportJoins => "import_joins",
        ChoiceKey::ImportKeepsMissing => "import_keeps_missing",
        ChoiceKey::CopyLeavesEmpty => "copy_leaves_empty",
        ChoiceKey::OnlineNoticeDays => "online_notice_days",
        ChoiceKey::StaffApiCallDays => "staff_api_call_days",
        ChoiceKey::PreviousIssueLoanable => "previous_issue_loanable",
        ChoiceKey::RenewalAddsSuggestion => "renewal_adds_suggestion",
        ChoiceKey::RoutingLists => "routing_lists",
        ChoiceKey::RoutingAddsHolds => "routing_adds_holds",
        ChoiceKey::StaffIssueCount => "staff_issue_count",
        ChoiceKey::OpacIssueCount => "opac_issue_count",
        ChoiceKey::ClaimsFrom => "claims_from",
        ChoiceKey::ClaimsReplyTo => "claims_reply_to",
        ChoiceKey::PurchaseSuggestions => "purchase_suggestions",
        ChoiceKey::SuggestionAuthor => "suggestion_author",
        ChoiceKey::SuggestionPublisher => "suggestion_publisher",
        ChoiceKey::SuggestionPlace => "suggestion_place",
        ChoiceKey::SuggestionSeries => "suggestion_series",
        ChoiceKey::SuggestionIsbn => "suggestion_isbn",
        ChoiceKey::SuggestionYear => "suggestion_year",
        ChoiceKey::SuggestionQuantity => "suggestion_quantity",
        ChoiceKey::SuggestionFormat => "suggestion_format",
        ChoiceKey::SuggestionReason => "suggestion_reason",
        ChoiceKey::SuggestionNote => "suggestion_note",
        ChoiceKey::SuggestionBranch => "suggestion_branch",
        ChoiceKey::MaxOpenSuggestions => "max_open_suggestions",
        ChoiceKey::MaxTotalSuggestions => "max_total_suggestions",
        ChoiceKey::SuggestionPeriodDays => "suggestion_period_days",
        ChoiceKey::SuggestionMailAddress => "suggestion_mail_address",
        ChoiceKey::SignInWith => "sign_in_with",
        ChoiceKey::LibraryNetworks => "library_networks",
        ChoiceKey::HiddenRecordsNetworks => "hidden_records_networks",
        ChoiceKey::AuthorInformation => "author_information",
        ChoiceKey::HiddenNotes => "hidden_notes",
        ChoiceKey::PasswordReset => "password_reset",
        ChoiceKey::ListSharing => "list_sharing",
        ChoiceKey::SelfRegistration => "self_registration",
        ChoiceKey::SelfRegistrationVerify => "self_registration_verify",
        ChoiceKey::SelfRegistrationWaitingDays => "self_registration_waiting_days",
        ChoiceKey::ResultsShow => "results_show",
        ChoiceKey::SelfRegistrationUniqueEmail => "self_registration_unique_email",
        ChoiceKey::RegistrationMail => "registration_mail",
        ChoiceKey::RegistrationMailAddress => "registration_mail_address",
        ChoiceKey::BranchPages => "branch_pages",
        ChoiceKey::NewsOfAnyBranch => "news_of_any_branch",
        ChoiceKey::PlaceLooksAt => "place_looks_at",
        ChoiceKey::OwnBranchFirst => "own_branch_first",
        ChoiceKey::CopiesShow => "copies_show",
        ChoiceKey::BranchFacets => "branch_facets",
        ChoiceKey::VirtualCard => "virtual_card",
        ChoiceKey::VirtualCardCode => "virtual_card_code",
        ChoiceKey::Savings => "savings",
        ChoiceKey::ProtectSystemAccounts => "protect_system_accounts",
        ChoiceKey::RecordSignIns => "record_sign_ins",
        ChoiceKey::WrongPasswordsBeforeWait => "wrong_passwords_before_wait",
        ChoiceKey::StaffByInstitutionOnly => "staff_by_institution_only",
        ChoiceKey::SecondFactor => "second_factor",
        ChoiceKey::SecondFactorAfterInstitution => "second_factor_after_institution",
        ChoiceKey::PatronsByInstitutionOnly => "patrons_by_institution_only",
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
        ChoiceKey::BrowseResults => "browse_results",
        ChoiceKey::LastPatrons => "last_patrons",
        ChoiceKey::PatronSuggestions => "patron_suggestions",
        ChoiceKey::HidePatronContacts => "hide_patron_contacts",
        ChoiceKey::StaffSeeHistory => "staff_see_history",
        ChoiceKey::StaffSearchOrder => "staff_search_order",
        ChoiceKey::PartOrder => "part_order",
        ChoiceKey::OrganizationCode => "organization_code",
        ChoiceKey::OpacSearchOrder => "opac_search_order",
        ChoiceKey::OverduesBlockCheckout => "overdues_block_checkout",
        ChoiceKey::AskPreviousLoan => "ask_previous_loan",
        ChoiceKey::PreviousLoanDays => "previous_loan_days",
        ChoiceKey::YoungerThanAudience => "younger_than_audience",
        ChoiceKey::TerminalLendsHeldItems => "terminal_lends_held_items",
        ChoiceKey::OwnDeviceLoans => "own_device_loans",
        ChoiceKey::OwnDeviceWithDebt => "own_device_with_debt",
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
        ChoiceKey::CopyToGuarantors => "copy_to_guarantors",
        ChoiceKey::TellWaitingHoldsAtCheckin => "tell_waiting_holds_at_checkin",
        ChoiceKey::TellDebtAtCheckin => "tell_debt_at_checkin",
        ChoiceKey::ConfirmParts => "confirm_parts",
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
        ChoiceKey::AnyEdition => "any_edition",
        ChoiceKey::AnyEditionFeeEach => "any_edition_fee_each",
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
        ChoiceKey::LastBorrowers => "last_borrowers",
        ChoiceKey::LastBorrowersDays => "last_borrowers_days",
        ChoiceKey::PatronActivity => "patron_activity",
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

/// What the choice's column holds, as [`stored`] writes it.
pub(crate) fn saved_value(
    connection: &Connection,
    choice: Choice,
) -> rusqlite::Result<rusqlite::types::Value> {
    // The table and the column are names from above, never text from outside.
    let sql = format!(
        "SELECT {} FROM {} WHERE id = 1",
        column(choice.0),
        table(choice.0.info().domain)
    );
    connection.query_row(&sql, [], |row| row.get(0))
}

/// Writes `value` into the choice's column; with `row_version`, only if the row is still
/// at that version. Says whether the row changed.
pub(crate) fn write(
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
    let stored = stored(choice, value);
    let written = connection.execute(&sql, params![stored, row_version])? == 1;
    if written
        && choice.0 == ChoiceKey::HiddenRecordsNetworks
        && stored != rusqlite::types::Value::Null
    {
        crate::opac_rules::flagged_again(connection)?;
    }
    Ok(written)
}

/// Applies a circulation choices command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CirculationSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    command.check().map_err(refused)?;
    let connection = tx.connection();
    let searched = crate::authority_relatives::searched(connection).map_err(StoreError::from)?;
    match command {
        CirculationSettingsCommand::Save {
            choice,
            value,
            row_version,
            ..
        } => {
            if choice.0 == ChoiceKey::StaffByInstitutionOnly
                && *value == ChoiceValue::Boolean(true)
                && !crate::staff_accounts::is_way_in(connection, None)?
            {
                return Err(refused(CirculationSettingsRefusal::NoEmergencyAccess));
            }
            if !write(connection, *choice, Some(value.clone()), Some(*row_version))? {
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
            crate::library_profiles::forget_origin(connection)?;
            for (choice, value) in values {
                write(connection, *choice, Some(value.clone()), None)?;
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
                if !write(connection, *choice, Some(value.clone()), version)? {
                    return Err(refused(CirculationSettingsRefusal::Stale));
                }
            }
        }
        CirculationSettingsCommand::SaveException {
            choice,
            level,
            value,
            row_version,
            ..
        } => {
            let kept = Some(stored(*choice, Some(value.clone())));
            crate::policy_exceptions::change(connection, (*choice, *level), kept, *row_version)?
                .map_err(refused)?;
        }
        CirculationSettingsCommand::RemoveException {
            choice,
            level,
            row_version,
            ..
        } => {
            crate::policy_exceptions::change(connection, (*choice, *level), None, *row_version)?
                .map_err(refused)?;
        }
        CirculationSettingsCommand::ApplyProfile {
            profile,
            changes,
            origin,
            at,
            ..
        } => {
            crate::library_profiles::apply(connection, (*profile, *origin), changes, *at)?;
        }
        CirculationSettingsCommand::UndoProfile {
            application,
            profile,
            changes,
            at,
            ..
        } => {
            crate::library_profiles::undo(connection, (*application, *profile), changes, *at)?;
        }
        CirculationSettingsCommand::ExceptionReason(change) => {
            crate::desk_exceptions::change(connection, change)?
                .map_err(CirculationSettingsRefusal::ExceptionReason)
                .map_err(refused)?;
        }
    }
    if crate::authority_relatives::searched(connection).map_err(StoreError::from)? != searched {
        crate::authority_relatives::search_changed(tx)?;
    }
    Ok(WriteOutput::CirculationSettings)
}

pub(crate) fn refused(refusal: CirculationSettingsRefusal) -> CommandFailed<WriteRefusal> {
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
        let due: jiff::Zoned =
            elzevir_domain::moment::stored(&due).map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    error.into(),
                )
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
    /// The debits alone, but those of the kinds that do not count (Koha:
    /// `Koha::Account::non_issues_charges`, for `noissuescharge`).
    Debits(UncountedDebts),
}

/// How many patrons owe, as `owing` measures it, more than `limit` (none when there is
/// no limit). Read-only.
fn patrons_over(connection: &Connection, owing: Owing, limit: MoneyLimit) -> rusqlite::Result<u64> {
    let Some(Money(limit)) = limit.amount() else {
        return Ok(0);
    };
    let count = |row: &rusqlite::Row<'_>| row.get::<_, i64>(0);
    let over = match owing {
        Owing::Balance => connection.query_row(
            "SELECT count(*) FROM (SELECT patron_id FROM account_lines
                                    GROUP BY patron_id HAVING sum(outstanding) > ?1)",
            [limit],
            count,
        ),
        // A category with a limit of its own does not follow this one (item 112).
        Owing::Debits(spared) => connection.query_row(
            concat!(
                "SELECT count(*) FROM (
                     SELECT patron_id FROM account_lines JOIN patrons ON patrons.id = patron_id
                      WHERE category_id NOT IN (
                            SELECT category_id FROM circulation_exceptions
                             WHERE choice = 'circulation.debt.checkout_debt_limit'
                               AND category_id IS NOT NULL)
                        AND ",
                counts_to_loans!(),
                " GROUP BY patron_id HAVING sum(outstanding) > ?1)"
            ),
            params![limit, spared.between_commas()],
            count,
        ),
    };
    over.map(|n| u64::try_from(n).unwrap_or(0))
}

/// The patrons over the limit of loans now, and with `value` for `choice`: the limit itself, or
/// the kinds of debt that do not count to it. `None` for a value of another type, which `check`
/// refuses before any write.
fn loan_debt_impact(
    connection: &Connection,
    policy: &CirculationPolicy,
    choice: ChoiceKey,
    value: &ChoiceValue,
) -> rusqlite::Result<Option<Impact>> {
    let limit = policy.checkout_debt_limit().value;
    let spared = policy.debts_not_counted().value;
    let (limit_after, spared_after) = match (choice, value) {
        (ChoiceKey::CheckoutDebtLimit, ChoiceValue::MoneyLimit(after)) => (*after, spared),
        (ChoiceKey::DebtsNotCounted, ChoiceValue::OptionSet(kinds)) => {
            (limit, UncountedDebts::from_text(&kinds.names().join(",")))
        }
        _ => return Ok(None),
    };
    Ok(Some(Impact::PatronsOverLimit {
        now: patrons_over(connection, Owing::Debits(spared), limit)?,
        after: patrons_over(connection, Owing::Debits(spared_after), limit_after)?,
    }))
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

/// How many card numbers `kind` cannot carry (docs/specs/opac/virtual-card.md, item 7).
fn cards_without_code(connection: &Connection, kind: CardCode) -> rusqlite::Result<Impact> {
    let mut statement =
        connection.prepare("SELECT cardnumber FROM patrons WHERE anonymized_at IS NULL")?;
    let mut rows = statement.query([])?;
    let (mut patrons, mut all) = (0, 0);
    while let Some(row) = rows.next()? {
        all += 1;
        if kind.draw(&row.get::<_, String>(0)?).is_none() {
            patrons += 1;
        }
    }
    Ok(Impact::CardsWithoutCode { patrons, all })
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
    #[expect(clippy::too_many_lines, reason = "one arm for each choice")]
    fn other_impact(
        &self,
        connection: &Connection,
        choice: ChoiceKey,
        value: ChoiceValue,
        at: &jiff::Zoned,
    ) -> rusqlite::Result<Option<Impact>> {
        match (choice, value.clone()) {
            (ChoiceKey::PatronChangesPickup, ChoiceValue::OptionSet(statuses)) => {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let in_force = policy.patron_changes_pickup().value;
                crate::hold_pickup::impact(connection, in_force, statuses).map(Some)
            }
            (ChoiceKey::PatronsChoosePickup, ChoiceValue::Boolean(false)) => {
                crate::hold_pickup::elsewhere(connection).map(Some)
            }
            (ChoiceKey::HoldsPerItem, ChoiceValue::WholeNumber(after)) => {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                let after = HoldsPerItem::chosen(after);
                crate::hold_queue::impact(connection, policy.long_queue(), after).map(Some)
            }
            (ChoiceKey::NotifyBorrowerDeparture, ChoiceValue::WholeNumber(days)) => {
                departure_impact(connection, &self.circulation, at.date(), days).map(Some)
            }
            (ChoiceKey::LastBorrowers, ChoiceValue::WholeNumber(kept)) => {
                crate::last_borrowers::number_impact(connection, kept).map(Some)
            }
            (ChoiceKey::LastBorrowersDays, ChoiceValue::WholeNumber(days)) => {
                crate::last_borrowers::period_impact(connection, at.date(), days).map(Some)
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
            (ChoiceKey::VirtualCard, ChoiceValue::Boolean(true)) => {
                let kind = crate::policy::opac_row(connection)?.virtual_card_code;
                cards_without_code(connection, kind.unwrap_or_default()).map(Some)
            }
            (ChoiceKey::VirtualCardCode, ChoiceValue::Option(name)) => {
                let kind = CardCode::from_koha(name.0).unwrap_or_default();
                cards_without_code(connection, kind).map(Some)
            }
            (ChoiceKey::LibraryNetworks, ChoiceValue::Text(text)) => {
                let pages: i64 = connection.query_row(
                    "SELECT count(*) FROM contents WHERE restricted = 1",
                    [],
                    |row| row.get(0),
                )?;
                Ok(Some(Impact::RestrictedPages {
                    pages: pages.unsigned_abs(),
                    nowhere: text.is_empty(),
                }))
            }
            (ChoiceKey::NewSuggestionMail, ChoiceValue::Option(name))
                if name.0 == SuggestionMail::Branch.name() =>
            {
                crate::hold_placed_notices::impact(connection).map(Some)
            }
            (ChoiceKey::RegistrationMail, ChoiceValue::Option(name))
                if name.0 == RegistrationMail::Branch.name() =>
            {
                crate::hold_placed_notices::impact(connection).map(Some)
            }
            (ChoiceKey::RequestMails, ChoiceValue::OptionSet(_)) => {
                crate::interlibrary::mail_impact(connection)
            }
            (ChoiceKey::CreateItems, _) => {
                let baskets: i64 = connection.query_row(
                    "SELECT count(*) FROM baskets
                     WHERE closed_on IS NULL AND items_made IS NULL",
                    [],
                    |row| row.get(0),
                )?;
                Ok(Some(Impact::BasketsWithoutMoment {
                    baskets: baskets.unsigned_abs(),
                }))
            }
            (ChoiceKey::UniqueInventoryNumber, ChoiceValue::Boolean(true)) => {
                crate::cataloging_rules::shared_numbers(connection)
                    .map(|items| Some(Impact::SharedInventoryNumbers { items }))
            }
            (ChoiceKey::ExistingHeadingsOnly, ChoiceValue::Boolean(true)) => {
                Ok(Some(Impact::NewHeadings))
            }
            (ChoiceKey::RoutingLists, ChoiceValue::Boolean(false)) => {
                let lists: i64 =
                    connection
                        .query_row("SELECT count(*) FROM routing_lists", [], |row| row.get(0))?;
                Ok(Some(Impact::RoutingListsHidden {
                    lists: lists.unsigned_abs(),
                }))
            }
            (ChoiceKey::FundValuesIncludeTax | ChoiceKey::PriceRounding, _) => {
                let funds: i64 = connection.query_row(
                    "SELECT count(*) FROM funds
                     WHERE budget_id IN (SELECT id FROM budgets WHERE active = 1)",
                    [],
                    |row| row.get(0),
                )?;
                Ok(Some(Impact::FundsInUse {
                    funds: funds.unsigned_abs(),
                }))
            }
            (ChoiceKey::PurchaseSuggestions, ChoiceValue::Boolean(false)) => {
                let waiting: i64 = connection.query_row(
                    "SELECT count(*) FROM suggestions
                     WHERE status = 'pending' AND patron_id IS NOT NULL",
                    [],
                    |row| row.get(0),
                )?;
                Ok(Some(Impact::WaitingSuggestions {
                    suggestions: waiting.unsigned_abs(),
                }))
            }
            (ChoiceKey::MaxOpenSuggestions, ChoiceValue::WholeNumber(limit)) if limit > 0 => {
                let patrons: i64 = connection.query_row(
                    "SELECT count(*) FROM
                        (SELECT 1 FROM suggestions
                         WHERE status = 'pending' AND patron_id IS NOT NULL
                         GROUP BY patron_id HAVING count(*) >= ?1)",
                    [limit],
                    |row| row.get(0),
                )?;
                Ok(Some(Impact::PatronsAtSuggestionLimit {
                    patrons: patrons.unsigned_abs(),
                }))
            }
            (ChoiceKey::OthersSuggestions, ChoiceValue::Boolean(true)) => {
                let titles: i64 =
                    connection
                        .query_row("SELECT count(*) FROM suggestions", [], |row| row.get(0))?;
                Ok(Some(Impact::SuggestedTitles {
                    titles: titles.unsigned_abs(),
                }))
            }
            (ChoiceKey::StaffByInstitutionOnly, ChoiceValue::Boolean(true)) => {
                crate::staff_links::passwords_that_end(connection).map(Some)
            }
            (ChoiceKey::PatronsByInstitutionOnly, ChoiceValue::Boolean(true)) => {
                crate::patron_links::passwords_that_end(connection).map(Some)
            }
            (ChoiceKey::SecondFactor, ChoiceValue::Option(name)) => {
                let chosen = SecondFactorUse::from_name(name.0).unwrap_or_default();
                crate::second_factor::impact(connection, chosen).map(Some)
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
                    technical: crate::policy::technical_row(connection)?,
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
            technical: TechnicalPolicy::resolve(&self.technical, &rows.technical),
        }
    }

    fn impact(
        &self,
        choice: ChoiceKey,
        value: ChoiceValue,
        at: &jiff::Zoned,
    ) -> Result<Option<Impact>, CirculationSettingsError> {
        match (choice, value.clone()) {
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
            (
                key @ (ChoiceKey::CheckoutDebtLimit | ChoiceKey::DebtsNotCounted),
                value @ (ChoiceValue::MoneyLimit(_) | ChoiceValue::OptionSet(_)),
            ) => self
                .readers()
                .read(|connection| {
                    let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                    loan_debt_impact(connection, &policy, key, &value)
                })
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

    fn exceptions(&self) -> Result<Vec<ChoiceException>, CirculationSettingsError> {
        self.readers()
            .read(crate::policy_exceptions::all)
            .map_err(|e| unavailable(&e))
    }

    fn exception_impact(
        &self,
        choice: ChoiceKey,
        level: PolicyLevel,
        value: ChoiceValue,
    ) -> Result<Option<Impact>, CirculationSettingsError> {
        let (ChoiceKey::CheckoutDebtLimit, ChoiceValue::MoneyLimit(after)) = (choice, value) else {
            return Ok(None);
        };
        self.readers()
            .read(|connection| {
                let policy = crate::policy::circulation_policy(connection, &self.circulation)?;
                crate::policy_exceptions::debt_impact(connection, &policy, level, after)
            })
            .map(Some)
            .map_err(|e| unavailable(&e))
    }

    fn exception_reasons(
        &self,
    ) -> Result<Vec<elzevir_app::desk_exceptions::ExceptionReason>, CirculationSettingsError> {
        self.readers()
            .read(crate::desk_exceptions::all)
            .map_err(|e| unavailable(&e))
    }

    fn profile_applications(
        &self,
    ) -> Result<Vec<elzevir_app::library_profiles::ProfileApplication>, CirculationSettingsError>
    {
        self.readers()
            .read(crate::library_profiles::read)
            .map_err(|e| unavailable(&e))
    }

    fn open_fines(
        &self,
    ) -> Result<elzevir_app::library_profiles::OpenFines, CirculationSettingsError> {
        self.readers()
            .read(crate::library_profiles::open_fines)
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
