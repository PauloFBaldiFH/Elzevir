// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the rows of each Koha 26.05 table go in the switch
//! (docs/specs/migration/koha-left-behind.md, items 3 to 5).

use serde::{Deserialize, Serialize};

/// The groups of the report, in the order it gives them (item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Group {
    /// Work waiting in Koha, to finish before the switch.
    FinishFirst,
    /// Settings Elzevir has too, which the library makes again.
    SetUpAgain,
    /// Options Koha had on, or off, that Elzevir has the other way (item 6a).
    WorksDifferently,
    /// What this version of Elzevir does not have.
    NotInVersion,
    /// The saved SQL reports.
    SqlReports,
    /// The notice texts of the modules the switch does not read.
    Notices,
    /// The lists of authorised values no step of the switch reads.
    ValueLists,
    /// The additional fields, all of them outside patrons.
    AdditionalFields,
    /// The files kept inside the database.
    Attachments,
    /// The cataloguing frameworks and the rules written over MARC fields.
    Cataloguing,
    /// The plugins.
    Plugins,
    /// Tables Koha 26.05 does not create, such as a plugin's.
    OtherTables,
    /// Columns that stay in Koha of tables that come.
    Columns,
    /// History that stays in Koha for consultation.
    History,
}

impl Group {
    /// Every group, in the order of the report.
    pub const ALL: [Self; 14] = [
        Self::FinishFirst,
        Self::SetUpAgain,
        Self::WorksDifferently,
        Self::NotInVersion,
        Self::SqlReports,
        Self::Notices,
        Self::ValueLists,
        Self::AdditionalFields,
        Self::Attachments,
        Self::Cataloguing,
        Self::Plugins,
        Self::OtherTables,
        Self::Columns,
        Self::History,
    ];
}

/// Declares the subjects that are only counted, each with its group.
macro_rules! topics {
    ($($group:ident { $($(#[$doc:meta])* $topic:ident,)+ })+) => {
        /// A subject the report only counts, without a name of the library's.
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        pub enum Topic {
            $($($(#[$doc])* $topic,)+)+
        }

        impl Topic {
            /// Every subject, in the order of the report.
            pub const ALL: &'static [Self] = &[$($(Self::$topic,)+)+];

            /// The subject's name, which the texts of the interface are found by.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $($(Self::$topic => stringify!($topic),)+)+
                }
            }

            /// The group the subject is reported in.
            #[must_use]
            pub const fn group(self) -> Group {
                match self {
                    $($(Self::$topic)|+ => Group::$group,)+
                }
            }
        }
    };
}

topics! {
    FinishFirst {
        /// Operations recorded without the server and not yet processed.
        OfflineOperations,
        /// Changes and registrations patrons asked for, waiting for the staff.
        PatronChanges,
        /// Notices written and not sent yet.
        UnsentNotices,
        /// What patrons wrote about the loans they still have.
        LoanNotes,
    }
    SetUpAgain {
        /// The mail servers set on Koha's screens.
        MailServers,
        /// The self-check and gate accounts.
        SipAccounts,
    }
    WorksDifferently {
        /// Holds the staff pinned to the end of the queue.
        HoldsKeptLast,
        /// Patron categories with their own answer for whoever's enrolment ended.
        CategoriesExpired,
        /// Patron categories with their own answer about a title borrowed before.
        CategoriesPreviousLoan,
        /// Patron categories whose new patrons start with their reading history kept.
        CategoriesHistory,
        /// Patron categories with their own rules of passwords.
        CategoriesPasswords,
        /// Item types with their own answer about a title borrowed before.
        ItemTypesPreviousLoan,
        /// Item types with a message at check-in.
        ItemTypesCheckinMessage,
        /// Item types returned by themselves when their time is over.
        ItemTypesReturnedAlone,
        /// Branches whose e-mail is answered at another address.
        BranchesReplyTo,
    }
    NotInVersion {
        /// Interlibrary loan requests.
        InterlibraryLoans,
        /// Recalls of checked out Items.
        Recalls,
        /// Items booked for a date.
        Bookings,
        /// Requests for a copy of an article.
        ArticleRequests,
        /// Patron clubs.
        Clubs,
        /// Curbside pickup appointments.
        CurbsidePickups,
        /// Patrons served at home.
        Housebound,
        /// Agreements, licences, packages and usage of electronic resources.
        ElectronicResources,
        /// Trains and treatments of the preservation module.
        Preservation,
        /// Stock rotation plans.
        StockRotation,
        /// Collections that travel between branches.
        RotatingCollections,
        /// Kinds of charge and of credit the library made.
        ChargeTypes,
        /// Lists of patrons.
        PatronLists,
        /// Messages left on patron records at the desk.
        PatronMessages,
        /// Tags patrons gave to titles.
        Tags,
        /// Comments patrons wrote about titles.
        Comments,
        /// Stars patrons gave to titles.
        Ratings,
        /// What was answered to the catalog concerns (record-reports.md, item 21).
        CatalogConcerns,
        /// Problems reported from a page of the OPAC.
        ProblemReports,
        /// Groups of Items inside a record.
        ItemGroups,
        /// Items lent together as one.
        ItemBundles,
        /// Accounts for orders by EDIFACT or files with vendors.
        VendorExchange,
        /// Addresses and passwords of vendors' sites.
        VendorSites,
        /// Problems noted about vendors.
        VendorIssues,
        /// People told when an order line arrives.
        OrderWatchers,
        /// Desks inside a branch.
        Desks,
        /// Groups of branches.
        /// Values, item types and patron categories limited to some branches.
        BranchLimits,
        /// Limits and costs that decide where Items float or come from.
        TransferCosts,
        /// Which checkouts and check-ins send no message.
        SilencedMessages,
        /// Cities offered when an address is typed.
        Cities,
        /// Quotes of the day.
        Quotes,
        /// Translations of the library's own descriptions.
        Translations,
        /// Columns and order set for Koha's tables.
        TableSettings,
        /// Fields added to the item search.
        ItemSearchFields,
        /// Repositories records are harvested from.
        OaiHarvest,
        /// Keys and accounts of other services: API, sign-in, SMS and e-books.
        ServiceAccounts,
    }
    SqlReports {
        /// Definitions of the guided reports.
        ReportDefinitions,
    }
    Attachments {
        /// Files attached to patron records.
        PatronFiles,
        /// Patron photographs.
        PatronPhotos,
    }
    Cataloguing {
        /// Templates that change MARC records in batches.
        MarcTemplates,
        /// Macros of the advanced editor.
        EditorMacros,
        /// Templates of the item form.
        ItemTemplates,
        /// Rules that find a record already in the catalog.
        MatchingRules,
        /// Rules of which source may replace a field.
        OverlayRules,
        /// Import profiles.
        ImportProfiles,
        /// CSV export profiles.
        ExportProfiles,
        /// Sources of records the library made.
        RecordSources,
    }
    History {
        /// Deleted bibliographic records.
        DeletedRecords,
        /// Deleted Items.
        DeletedItems,
        /// Deleted authorities.
        DeletedAuthorities,
        /// Deleted patrons.
        DeletedPatrons,
        /// Return claims already resolved.
        ResolvedReturnClaims,
        /// The log of what the staff did.
        ActionLog,
        /// Notices sent, failed or deleted.
        SentNotices,
        /// Events of the statistics other than local uses.
        Statistics,
        /// Each renewal, one by one.
        Renewals,
        /// Transfers received or cancelled.
        EndedTransfers,
        /// Import batches.
        ImportBatches,
        /// Results stored of scheduled reports.
        ReportResults,
        /// Searches patrons and staff made.
        SearchHistory,
        /// The last patron who had each Item.
        LastBorrowers,
        /// Circulation without the patron's identity.
        PseudonymizedCirculation,
        /// Consents of the kinds a plugin added.
        PatronConsents,
        /// Messages exchanged with vendors by EDIFACT.
        VendorMessages,
        /// Clicks on links of the OPAC.
        LinkClicks,
    }
}

/// Where the rows of a table go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// A step of the switch reads the table, and its own report says what it left out.
    Switch,
    /// Koha's own workings: nothing the library made.
    Koha,
    /// Details of a subject counted by another table.
    Detail,
    /// Every row counts to the subject.
    Counted(Topic),
    /// Some rows or their names are read.
    Read(Table),
}

/// The tables whose columns are read (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Table {
    Reports,
    AuthorisedValues,
    AttributeTypes,
    AdditionalFields,
    AdditionalFieldValues,
    Letters,
    PluginData,
    PluginMethods,
    Frameworks,
    FrameworkFields,
    FrameworkSubfields,
    CreditTypes,
    DebitTypes,
    RecordSources,
    OverlayRules,
    MessageQueue,
    ReturnClaims,
    Consents,
    Statistics,
    Transfers,
    Branches,
    Categories,
    ItemTypes,
    Loans,
    Holds,
    Preferences,
}

/// Where the rows of `table` go, or `None` for a table Koha 26.05 does not create.
/// `tests::every_table_of_koha_has_a_place` compares the names with Koha's own list.
#[expect(clippy::too_many_lines, reason = "one line for each group of tables")]
pub(super) fn place(table: &str) -> Option<Place> {
    let counted = Place::Counted;
    Some(match table {
        // Read by `import-koha-prefs`, the catalog import or `migrate-koha`.
        "account_offsets"
        | "accountlines"
        | "additional_contents"
        | "additional_contents_localizations"
        | "alert"
        | "aqbasket"
        | "aqbasketgroups"
        | "aqbasketusers"
        | "aqbookseller_aliases"
        | "aqbooksellers"
        | "aqbudgetborrowers"
        | "aqbudgetperiods"
        | "aqbudgets"
        | "aqbudgets_planning"
        | "aqcontacts"
        | "aqcontract"
        | "aqinvoice_adjustments"
        | "aqinvoices"
        | "aqorders"
        | "aqorders_claims"
        | "aqorders_items"
        | "aqorders_transfers"
        | "auth_header"
        | "biblio_metadata"
        | "borrower_attribute_types_branches"
        | "borrower_attributes"
        | "borrower_debarments"
        | "borrower_message_preferences"
        | "borrower_message_transport_preferences"
        | "borrower_relationships"
        | "borrowers"
        | "branch_transfer_limits"
        | "library_groups"
        | "circulation_rules"
        | "class_sources"
        | "class_split_rules"
        | "cover_images"
        | "course_instructors"
        | "illbatches"
        | "illbatch_statuses"
        | "illcomments"
        | "illrequestattributes"
        | "illrequests"
        | "course_items"
        | "course_reserves"
        | "courses"
        | "creator_batches"
        | "creator_images"
        | "creator_layouts"
        | "cash_register_actions"
        | "cash_registers"
        | "creator_templates"
        | "currency"
        | "discharges"
        | "hold_cancellation_requests"
        | "items"
        | "library_hours"
        | "message_attributes"
        | "misc_files"
        | "oai_sets"
        | "oai_sets_descriptions"
        | "oai_sets_mappings"
        | "old_issues"
        | "old_reserves"
        | "overduerules"
        | "overduerules_transport_types"
        | "printers_profile"
        | "repeatable_holidays"
        // A group is told by its holds, and its target by the one set aside.
        | "hold_groups"
        | "hold_groups_target_holds"
        | "restriction_types"
        | "search_filters"
        | "serial"
        | "serialitems"
        | "special_holidays"
        | "subscription"
        | "subscription_frequencies"
        | "subscription_numberpatterns"
        | "subscriptionhistory"
        | "subscriptionroutinglist"
        | "suggestions"
        | "tickets"
        | "uploaded_files"
        | "user_permissions"
        | "virtualshelfcontents"
        | "virtualshelfshares"
        | "virtualshelves"
        | "z3950servers"
        | "z3950servers_branches" => Place::Switch,

        "borrower_attribute_types" => Place::Read(Table::AttributeTypes),
        "authorised_values" => Place::Read(Table::AuthorisedValues),
        "letter" => Place::Read(Table::Letters),
        "statistics" => Place::Read(Table::Statistics),
        "branchtransfers" => Place::Read(Table::Transfers),
        "saved_sql" => Place::Read(Table::Reports),
        "additional_fields" => Place::Read(Table::AdditionalFields),
        "additional_field_values" => Place::Read(Table::AdditionalFieldValues),
        "plugin_data" => Place::Read(Table::PluginData),
        "plugin_methods" => Place::Read(Table::PluginMethods),
        "biblio_framework" => Place::Read(Table::Frameworks),
        "marc_tag_structure" => Place::Read(Table::FrameworkFields),
        "marc_subfield_structure" => Place::Read(Table::FrameworkSubfields),
        "account_credit_types" => Place::Read(Table::CreditTypes),
        "account_debit_types" => Place::Read(Table::DebitTypes),
        "record_sources" => Place::Read(Table::RecordSources),
        "marc_overlay_rules" => Place::Read(Table::OverlayRules),
        "message_queue" => Place::Read(Table::MessageQueue),
        "return_claims" => Place::Read(Table::ReturnClaims),
        // A step reads each of these too; here only the options it does not bring (item 6a).
        "branches" => Place::Read(Table::Branches),
        "categories" => Place::Read(Table::Categories),
        "itemtypes" => Place::Read(Table::ItemTypes),
        "issues" => Place::Read(Table::Loans),
        "reserves" => Place::Read(Table::Holds),
        "systempreferences" => Place::Read(Table::Preferences),

        // Koha's own workings, its shipped lists and what it computes from other tables.
        "audio_alerts"
        | "auth_subfield_structure"
        | "auth_tag_structure"
        | "auth_types"
        | "authorised_value_categories"
        | "background_jobs"
        | "biblio"
        | "biblio_metadata_errors"
        | "biblioitems"
        | "borrower_password_recovery"
        | "browser"
        | "class_sort_rules"
        | "hold_fill_targets"
        | "keyboard_shortcuts"
        | "language_descriptions"
        | "language_rfc4646_to_iso639"
        | "language_script_bidi"
        | "language_script_mapping"
        | "language_subtag_registry"
        | "message_transport_types"
        | "message_transports"
        | "need_merge_authorities"
        | "oauth_access_tokens"
        | "permissions"
        | "search_field"
        | "oai_sets_biblios"
        | "search_marc_map"
        | "search_marc_to_field"
        | "sessions"
        | "social_data"
        | "tmp_holdsqueue"
        | "userflags"
        | "zebraqueue" => Place::Koha,

        // Details of a subject whose own table is counted below.
        "account_credit_types_branches"
        | "account_debit_types_branches"
        | "club_enrollment_fields"
        | "club_enrollments"
        | "club_fields"
        | "club_holds"
        | "club_holds_to_patron_holds"
        | "club_template_enrollment_fields"
        | "club_template_fields"
        | "club_templates"
        | "collections_tracking"
        | "curbside_pickup_issues"
        | "curbside_pickup_opening_slots"
        | "curbside_pickup_policy"
        | "deletedbiblio_metadata"
        | "deletedbiblioitems"
        | "edifact_errors"
        | "erm_agreement_licenses"
        | "erm_agreement_periods"
        | "erm_agreement_relationships"
        | "erm_counter_files"
        | "erm_counter_logs"
        | "erm_default_usage_reports"
        | "erm_documents"
        | "erm_eholdings_packages_agreements"
        | "erm_eholdings_resources"
        | "erm_usage_databases"
        | "erm_usage_items"
        | "erm_usage_mus"
        | "erm_usage_platforms"
        | "erm_usage_titles"
        | "erm_usage_yus"
        | "erm_user_roles"
        | "housebound_role"
        | "housebound_visit"
        | "identity_provider_domains"
        | "import_auths"
        | "import_biblios"
        | "import_items"
        | "import_oai_authorities"
        | "import_oai_biblios"
        | "import_record_matches"
        | "import_records"
        | "iso18626_messages"
        | "iso18626_requesting_agencies"
        | "item_group_items"
        | "library_smtp_servers"
        | "marc_modification_template_actions"
        | "matchchecks"
        | "matcher_matchpoints"
        | "matchpoint_component_norms"
        | "matchpoint_components"
        | "matchpoints"
        | "patron_list_patrons"
        | "preservation_processing_attributes"
        | "preservation_processing_attributes_items"
        | "preservation_trains_items"
        | "pseudonymized_metadata_values"
        | "sip_account_custom_item_fields"
        | "sip_account_custom_patron_fields"
        | "sip_account_item_fields"
        | "sip_account_patron_attributes"
        | "sip_account_screen_msg_regexs"
        | "sip_account_sort_bin_mappings"
        | "sip_account_system_preference_overrides"
        | "sip_institutions"
        | "sip_system_preference_overrides"
        | "stockrotationitems"
        | "stockrotationstages"
        | "tags"
        | "tags_approval"
        | "tags_index" => Place::Detail,

        "pending_offline_operations" => counted(Topic::OfflineOperations),
        "borrower_modifications" => counted(Topic::PatronChanges),

        "smtp_servers" => counted(Topic::MailServers),
        "sip_accounts" => counted(Topic::SipAccounts),

        "iso18626_requests" => counted(Topic::InterlibraryLoans),
        "recalls" => counted(Topic::Recalls),
        "bookings" => counted(Topic::Bookings),
        "article_requests" => counted(Topic::ArticleRequests),
        "clubs" => counted(Topic::Clubs),
        "curbside_pickups" => counted(Topic::CurbsidePickups),
        "housebound_profile" => counted(Topic::Housebound),
        "erm_agreements"
        | "erm_licenses"
        | "erm_eholdings_packages"
        | "erm_eholdings_titles"
        | "erm_usage_data_providers" => counted(Topic::ElectronicResources),
        "preservation_processings" | "preservation_trains" => counted(Topic::Preservation),
        "stockrotationrotas" => counted(Topic::StockRotation),
        "collections" => counted(Topic::RotatingCollections),
        "patron_lists" => counted(Topic::PatronLists),
        "messages" => counted(Topic::PatronMessages),
        "tags_all" => counted(Topic::Tags),
        "reviews" => counted(Topic::Comments),
        "ratings" => counted(Topic::Ratings),
        "ticket_updates" => counted(Topic::CatalogConcerns),
        "problem_reports" => counted(Topic::ProblemReports),
        "item_groups" => counted(Topic::ItemGroups),
        "item_bundles" => counted(Topic::ItemBundles),
        "edifact_ean" | "file_transports" | "marc_order_accounts" | "vendor_edi_accounts" => {
            counted(Topic::VendorExchange)
        }
        "aqbookseller_interfaces" => counted(Topic::VendorSites),
        "aqbookseller_issues" => counted(Topic::VendorIssues),
        "aqorder_users" => counted(Topic::OrderWatchers),
        "desks" => counted(Topic::Desks),
        "authorised_values_branches" | "categories_branches" | "itemtypes_branches" => {
            counted(Topic::BranchLimits)
        }
        "library_float_limits" | "transport_cost" => counted(Topic::TransferCosts),
        "item_circulation_alert_preferences" => counted(Topic::SilencedMessages),
        "cities" => counted(Topic::Cities),
        "quotes" => counted(Topic::Quotes),
        "localization" => counted(Topic::Translations),
        "columns_settings" | "tables_settings" => counted(Topic::TableSettings),
        "items_search_fields" => counted(Topic::ItemSearchFields),
        "oai_servers" => counted(Topic::OaiHarvest),
        "api_keys" | "branches_overdrive" | "identity_providers" | "sms_providers" => {
            counted(Topic::ServiceAccounts)
        }

        "reports_dictionary" => counted(Topic::ReportDefinitions),

        "borrower_files" => counted(Topic::PatronFiles),
        "patronimage" => counted(Topic::PatronPhotos),

        "marc_modification_templates" => counted(Topic::MarcTemplates),
        "advanced_editor_macros" => counted(Topic::EditorMacros),
        "item_editor_templates" => counted(Topic::ItemTemplates),
        "marc_matchers" => counted(Topic::MatchingRules),
        "import_batch_profiles" => counted(Topic::ImportProfiles),
        "export_format" => counted(Topic::ExportProfiles),

        "deletedbiblio" => counted(Topic::DeletedRecords),
        "deleteditems" => counted(Topic::DeletedItems),
        "deletedauth_header" => counted(Topic::DeletedAuthorities),
        "deletedborrowers" => counted(Topic::DeletedPatrons),
        "action_logs" => counted(Topic::ActionLog),
        "checkout_renewals" => counted(Topic::Renewals),
        "import_batches" => counted(Topic::ImportBatches),
        "saved_reports" => counted(Topic::ReportResults),
        "search_history" => counted(Topic::SearchHistory),
        "items_last_borrower" => counted(Topic::LastBorrowers),
        "pseudonymized_transactions" => counted(Topic::PseudonymizedCirculation),
        "patron_consent" => Place::Read(Table::Consents),
        "edifact_messages" => counted(Topic::VendorMessages),
        "linktracker" => counted(Topic::LinkClicks),
        _ => return None,
    })
}
