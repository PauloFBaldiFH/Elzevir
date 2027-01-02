// SPDX-License-Identifier: GPL-3.0-or-later
//! The four tables of a whole Koha database that the patron migration reads
//! (docs/specs/migration/koha-patrons.md, item 3).

use std::collections::BTreeMap;

use crate::import::koha_sql::{
    DumpError, DumpProblem, MAX_DATABASE_DUMP_BYTES, MAX_SQL_VALUE_BYTES, Target,
};

/// Most patrons, Items, loans, holds or restrictions read from one dump.
pub const MAX_KOHA_ROWS: usize = 1_000_000;
/// Most rows read from each of the small tables.
const MAX_SMALL_ROWS: usize = 100_000;
/// Most bytes of one news or page text: Koha's editor writes images into the HTML, so a
/// page can be megabytes long (news-and-pages.md, edge case 14). A statement holds at
/// most 16 MiB, so no value is longer.
const MAX_CONTENT_HTML_BYTES: usize = 16 * 1024 * 1024;
/// Most bytes of news and page texts read from one dump, all together.
const MAX_CONTENTS_HTML_BYTES: usize = 256 * 1024 * 1024;
/// Most bytes of one cover or card image: `cover_images.imagefile` and
/// `creator_images.imagefile` are `mediumblob`s (covers.md, item 14).
const MAX_COVER_IMAGE_BYTES: usize = 16 * 1024 * 1024;
/// Most bytes of cover and card images read from one dump, all together.
const MAX_COVER_IMAGES_BYTES: usize = 512 * 1024 * 1024;
/// Most bytes of one file of an invoice, `misc_files.file_content`: more than the packet
/// of Koha's database takes by default (purchase-documents.md, item 12).
const MAX_INVOICE_FILE_BYTES: usize = 64 * 1024 * 1024;
/// Most bytes of the files of invoices, of the documents of agreements, of the reports of
/// usage and of the messages of vendors read from one dump, all together. The bytes past it are left out and counted,
/// and the switch goes on.
const MAX_INVOICE_FILES_BYTES: usize = 512 * 1024 * 1024;

/// The columns kept of `uploaded_files` (deposit.md, item 28).
const UPLOADED_FILES: &[&str] = &[
    "id",
    "hashvalue",
    "filename",
    "dir",
    "filesize",
    "public",
    "permanent",
];

/// The columns kept of `reserves`.
const RESERVES: &[&str] = &[
    "reserve_id",
    "borrowernumber",
    "reservedate",
    "biblionumber",
    "branchcode",
    "priority",
    "found",
    "itemnumber",
    "waitingdate",
    "expirationdate",
    "patron_expiration_date",
    "reservenotes",
    "suspend",
    "suspend_until",
    "item_level_hold",
    "timestamp",
    "hold_group_id",
    "lowestpriority",
    "itemtype",
    "desk_id",
    "item_group_id",
];

/// The columns kept of `old_reserves` (koha-circulation.md, item 18).
const OLD_RESERVES: &[&str] = &[
    "reserve_id",
    "borrowernumber",
    "reservedate",
    "biblionumber",
    "branchcode",
    "found",
    "itemnumber",
    "cancellationdate",
    "cancellation_reason",
    "timestamp",
];

/// The columns kept of `recalls`.
const RECALLS: &[&str] = &[
    "recall_id",
    "patron_id",
    "created_date",
    "biblio_id",
    "pickup_library_id",
    "completed_date",
    "notes",
    "status",
    "timestamp",
    "item_id",
    "waiting_date",
    "expiration_date",
    "item_level",
];

/// The columns kept of `item_bundles`.
const ITEM_BUNDLES: &[&str] = &["item", "host"];

/// The columns kept of `bookings`.
const BOOKINGS: &[&str] = &[
    "booking_id",
    "patron_id",
    "biblio_id",
    "item_id",
    "pickup_library_id",
    "start_date",
    "end_date",
    "creation_date",
    "modification_date",
    "status",
    "cancellation_reason",
];

/// The columns kept of `accountlines`.
const ACCOUNT_LINES: &[&str] = &[
    "accountlines_id",
    "issue_id",
    "borrowernumber",
    "itemnumber",
    "date",
    "amount",
    "credit_type_code",
    "debit_type_code",
    "status",
    "payment_type",
    "credit_number",
    "amountoutstanding",
    "timestamp",
    "branchcode",
    "register_id",
    "description",
    "note",
    "manager_id",
];

/// The columns kept of `cash_registers`.
const CASH_REGISTERS: &[&str] = &[
    "id",
    "name",
    "description",
    "branch",
    "branch_default",
    "starting_float",
    "archived",
];

/// The columns kept of `article_requests`.
const ARTICLE_REQUESTS: &[&str] = &[
    "id",
    "borrowernumber",
    "biblionumber",
    "itemnumber",
    "branchcode",
    "title",
    "author",
    "volume",
    "issue",
    "date",
    "pages",
    "chapters",
    "patron_notes",
    "status",
    "notes",
    "format",
    "urls",
    "cancellation_reason",
    "debit_id",
    "created_on",
    "updated_on",
    "toc_request",
];

/// The columns kept of `illrequests`.
const REQUESTS: &[&str] = &[
    "illrequest_id",
    "borrowernumber",
    "biblio_id",
    "due_date",
    "branchcode",
    "status",
    "status_alias",
    "placed",
    "updated",
    "completed",
    "medium",
    "accessurl",
    "cost",
    "price_paid",
    "notesopac",
    "notesstaff",
    "orderid",
    "backend",
    "batch_id",
];

/// The columns kept of `courses`.
const COURSES: &[&str] = &[
    "course_id",
    "department",
    "course_number",
    "section",
    "course_name",
    "term",
    "staff_note",
    "public_note",
    "students_count",
    "enabled",
];

/// The columns kept of `course_items`.
const COURSE_ITEMS: &[&str] = &[
    "ci_id",
    "itemnumber",
    "biblionumber",
    "itype",
    "itype_enabled",
    "ccode",
    "ccode_enabled",
    "homebranch_enabled",
    "holdingbranch_enabled",
    "location",
    "location_enabled",
    "location_storage",
    "enabled",
];

/// The columns kept of `old_issues`.
const OLD_ISSUES: &[&str] = &[
    "issue_id",
    "borrowernumber",
    "itemnumber",
    "date_due",
    "branchcode",
    "returndate",
    "checkin_library",
    "renewals_count",
    "issuedate",
    "onsite_checkout",
];

/// The columns kept of `repeatable_holidays`.
const REPEATABLE_HOLIDAYS: &[&str] = &[
    "id",
    "branchcode",
    "weekday",
    "day",
    "month",
    "title",
    "description",
];

/// The columns kept of `special_holidays`.
const SPECIAL_HOLIDAYS: &[&str] = &[
    "id",
    "branchcode",
    "day",
    "month",
    "year",
    "isexception",
    "title",
    "description",
];

/// The columns kept of `library_hours`.
const LIBRARY_HOURS: &[&str] = &["library_id", "day", "open_time", "close_time"];

/// The columns kept of `borrower_attribute_types`.
const ATTRIBUTE_TYPES: &[&str] = &[
    "code",
    "description",
    "repeatable",
    "unique_id",
    "is_date",
    "opac_display",
    "opac_editable",
    "staff_searchable",
    "searched_by_default",
    "authorised_value_category",
    "display_checkout",
    "category_code",
    "class",
    "keep_for_pseudonymization",
    "mandatory",
    "opac_mandatory",
];

/// The columns kept of `branches`.
const BRANCHES: &[&str] = &[
    "branchcode",
    "branchname",
    "branchaddress1",
    "branchaddress2",
    "branchaddress3",
    "branchcity",
    "branchstate",
    "branchzip",
    "branchcountry",
    "branchphone",
    "branchemail",
    "branchillemail",
    "branchurl",
    "branchip",
    "public",
    "pickup_location",
];

/// The columns kept of `borrower_message_preferences`.
const MESSAGE_PREFERENCES: &[&str] = &[
    "borrower_message_preference_id",
    "borrowernumber",
    "categorycode",
    "message_attribute_id",
    "days_in_advance",
    "wants_digest",
];

/// The columns kept of `subscription_frequencies` (frequencies-and-patterns.md, item 21).
const SERIAL_FREQUENCIES: &[&str] = &[
    "id",
    "description",
    "displayorder",
    "unit",
    "unitsperissue",
    "issuesperunit",
];

/// The columns of `serial` read (receiving.md, item 24).
const SERIALS: &[&str] = &[
    "serialid",
    "subscriptionid",
    "serialseq",
    "serialseq_x",
    "serialseq_y",
    "serialseq_z",
    "status",
    "planneddate",
    "publisheddate",
    "publisheddatetext",
    "notes",
    "claimdate",
    "claims_count",
    "routingnotes",
];

/// The columns of `subscriptionhistory` read (receiving.md, item 24).
const SUBSCRIPTION_HISTORIES: &[&str] = &[
    "subscriptionid",
    "histstartdate",
    "histenddate",
    "missinglist",
    "recievedlist",
    "opacnote",
    "librariannote",
];

/// The columns kept of `search_filters` (advanced-search.md, item 57).
/// The columns of `subscription` read (subscriptions.md, items 25 and 26).
const SUBSCRIPTIONS: &[&str] = &[
    "subscriptionid",
    "biblionumber",
    "branchcode",
    "location",
    "ccode",
    "serialsadditems",
    "callnumber",
    "notes",
    "internalnotes",
    "periodicity",
    "numberpattern",
    "locale",
    "lastvalue1",
    "lastvalue2",
    "lastvalue3",
    "innerloop1",
    "innerloop2",
    "innerloop3",
    "countissuesperunit",
    "firstacquidate",
    "startdate",
    "numberlength",
    "weeklength",
    "monthlength",
    "enddate",
    "graceperiod",
    "irregularity",
    "skip_serialseq",
    "closed",
    "aqbooksellerid",
    "cost",
    "aqbudgetid",
    "letter",
    "distributedto",
    "manualhistory",
    "staffdisplaycount",
    "opacdisplaycount",
    "itemtype",
    "previousitemtype",
    "published_on_template",
    "preselect_issues_in_collections_table",
    "reneweddate",
    "mana_id",
];

const SEARCH_FILTERS: &[&str] = &[
    "search_filter_id",
    "name",
    "query",
    "limits",
    "opac",
    "staff_client",
];

/// The table a kept row came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Table {
    Branches,
    Categories,
    Borrowers,
    Debarments,
    Messages,
    /// `restriction_types`, for the names of the restrictions (koha-patrons.md, item 14a).
    RestrictionTypes,
    /// `patron_consent` (privacy-policy-consent.md, item 13).
    PolicyAnswers,
    /// `discharges` (docs/specs/circulation/discharge.md, item 25).
    Discharges,
    Items,
    Issues,
    Reserves,
    /// `hold_cancellation_requests` (koha-circulation.md, item 5a).
    HoldCancellationRequests,
    AccountLines,
    AccountOffsets,
    /// `account_credit_types`.
    CreditTypes,
    /// `account_debit_types`, for the debts that do not count to the limit (koha-cutover.md,
    /// item 11c).
    DebitTypes,
    /// `stockrotationrotas` (rotation.md, item 25).
    Rotations,
    /// `stockrotationstages` (the same item).
    RotationStages,
    /// `stockrotationitems` (the same item).
    RotationItems,
    /// `housebound_profile` (home-delivery.md, item 18).
    HomeProfiles,
    /// `housebound_role` (the same item).
    HomeHelpers,
    /// `housebound_visit` (the same item).
    HomeVisits,
    /// `vendor_edi_accounts` (edifact.md, item 100).
    EdiAccounts,
    /// `edifact_ean` (item 103).
    OwnEdiCodes,
    /// `file_transports` (item 104).
    FileServers,
    /// `marc_order_accounts` (order-files.md, item 13).
    MarcOrderAccounts,
    /// `edifact_messages` (item 107).
    EdiMessages,
    /// `library_float_limits` (rotation.md, item 26).
    ItemLimits,
    /// `account_debit_types_branches`, which sell each article (sales.md, item 23).
    DebitTypeBranches,
    /// `marc_overlay_rules`: which fields an import may change (record-matching.md, item 25).
    OverlayRules,
    /// `cash_registers` (cash-register.md, item 44).
    CashRegisters,
    /// `cash_register_actions`, the cash-ups.
    CashRegisterActions,
    /// `article_requests` (article-copies.md, item 26).
    ArticleRequests,
    /// `illrequests` (interlibrary-loan.md, item 87).
    Requests,
    /// `illrequestattributes`, what was asked for.
    RequestAttributes,
    /// `illcomments`.
    RequestComments,
    /// `illbatches`, read for their names.
    RequestBatches,
    /// `illbatch_statuses`, the names of where a batch is.
    RequestBatchStatuses,
    /// `erm_agreements` (electronic-resources.md, section 11).
    OnlineAgreements,
    /// `erm_agreement_periods`.
    OnlinePeriods,
    /// `erm_agreement_licenses`, which licence each agreement is under.
    OnlineAgreementLicenses,
    /// `erm_licenses`.
    OnlineLicenses,
    /// `erm_user_roles`, who looks after an agreement or a licence.
    OnlinePeople,
    /// `erm_agreement_relationships`.
    OnlineRelations,
    /// `erm_documents`.
    OnlineDocuments,
    /// `erm_eholdings_packages`.
    OnlinePackages,
    /// `erm_eholdings_packages_agreements`.
    OnlinePackageAgreements,
    /// `erm_eholdings_titles`.
    OnlineTitles,
    /// `erm_eholdings_resources`, the packages each title is in.
    OnlineTitlePackages,
    /// `erm_usage_data_providers`; neither its keys nor who asks are read.
    OnlineUsageProviders,
    /// `erm_counter_files`, the reports of usage as they were sent.
    OnlineCounterFiles,
    /// `courses` (course-reserves.md, item 28).
    Courses,
    /// `course_instructors`, who teaches each one.
    CourseInstructors,
    /// `course_items`, what a course changes about an Item.
    CourseItems,
    /// `course_reserves`, what each course has.
    CourseReserves,
    OldIssues,
    /// `old_reserves` (koha-circulation.md, item 18).
    OldReserves,
    /// `recalls` (koha-circulation.md, item 24).
    Recalls,
    /// `item_groups` (volume-holds.md, item 16).
    ItemGroups,
    /// `item_group_items`.
    ItemGroupItems,
    /// `item_bundles` (koha-circulation.md, item 35).
    ItemBundles,
    /// `bookings` (koha-circulation.md, item 30).
    Bookings,
    /// `statistics`, only its `localuse` rows (koha-circulation.md, item 22).
    Statistics,
    /// `circulation_rules` (troca-do-koha.md, item 7a).
    Rules,
    /// `repeatable_holidays` (troca-do-koha.md, item 7b).
    RepeatableHolidays,
    /// `special_holidays` (troca-do-koha.md, item 7b).
    SpecialHolidays,
    /// `library_hours` (koha-cutover.md, item 7b.1).
    LibraryHours,
    /// `borrower_attribute_types` (patron-attributes.md, item 16).
    AttributeTypes,
    /// `borrower_attribute_types_branches`, only counted.
    AttributeTypeBranches,
    /// `borrower_attributes`.
    Attributes,
    /// `authorised_values`, for the options of the attribute types and the names of the
    /// item statuses and of the groups of reports.
    AuthorisedValues,
    /// `currency`, for the SIP2 currency (patron-attributes.md, item 20).
    Currencies,
    /// `message_attributes`, for the names of the messages (due-notices.md, item 16).
    MessageAttributes,
    /// `borrower_message_preferences`.
    MessagePreferences,
    /// `borrower_message_transport_preferences`.
    MessageTransports,
    /// `branch_transfer_limits` (transfers.md, item 14).
    TransferLimits,
    /// `library_groups` (branch-groups.md, item 19).
    BranchGroups,
    /// `desks` (branch-desks.md, item 16).
    Desks,
    /// `itemtypes`, for the default replacement cost (lost-items.md, item 4a) and the fees of
    /// loans (koha-cutover.md, item 7e).
    ItemTypes,
    /// `overduerules` (koha-cutover.md, item 7d).
    OverdueRules,
    /// `overduerules_transport_types`, how each level goes out.
    OverdueTransports,
    /// `systempreferences`, only the two that say how the transfer limits apply.
    Preferences,
    /// `class_sources`, for the call number split of label layouts (labels.md, item 77).
    ClassSources,
    /// `class_split_rules`, for the same.
    ClassSplitRules,
    /// `branchtransfers`, only the open ones (transfers.md, item 17).
    Transfers,
    /// `return_claims`, only the open ones (return-claims.md, item 30).
    ReturnClaims,
    /// `user_permissions`, the staff's sub-permissions (staff-profiles.md, item 16).
    UserPermissions,
    /// `borrower_relationships`, the links of guarantees to guarantors (guarantors.md,
    /// item 15).
    Relationships,
    /// `additional_contents`, the news, pages and HTML blocks (news-and-pages.md,
    /// item 20).
    Contents,
    /// `additional_contents_localizations`, their titles and texts.
    ContentTexts,
    /// `cover_images`, the local covers (covers.md, item 14).
    CoverImages,
    /// `uploaded_files`, the files Koha keeps outside the database (deposit.md, item 28).
    UploadedFiles,
    /// `misc_files`, the files of invoices (purchase-documents.md, item 12).
    InvoiceFiles,
    /// `additional_fields` (purchase-fields.md, item 16).
    AdditionalFields,
    /// `additional_field_values`.
    AdditionalFieldValues,
    /// `subscription_frequencies` (frequencies-and-patterns.md, item 21).
    SerialFrequencies,
    /// `subscription_numberpatterns` (frequencies-and-patterns.md, item 21).
    SerialPatterns,
    /// `subscription`, the serial subscriptions (subscriptions.md, item 25).
    Subscriptions,
    /// `serial`, the issues of the subscriptions (receiving.md, item 24).
    Serials,
    /// `serialitems`, the Items of the issues.
    SerialItems,
    /// `subscriptionhistory`, the received and missing lists.
    SubscriptionHistories,
    /// `alert`, the patrons' new-issue alert requests (history-and-alerts.md, item 30).
    SerialAlerts,
    /// `subscriptionroutinglist`, the patrons of each routing list
    /// (docs/specs/serials/routing-lists.md, item 20).
    RoutingLists,
    /// `suggestions`, the purchase suggestions (suggestions.md, item 29).
    Suggestions,
    /// `tickets` (record-reports.md, item 19).
    Tickets,
    /// `search_filters`, the saved search filters (advanced-search.md, item 57).
    SearchFilters,
    /// `oai_sets`, the OAI-PMH sets (oai-pmh.md, item 11j).
    OaiSets,
    /// `oai_sets_descriptions`, the paragraphs of each set.
    OaiSetDescriptions,
    /// `oai_sets_mappings`, the rules of each set.
    OaiSetMappings,
    /// `oai_servers`, the repositories to harvest (oai-harvesting.md, item 21).
    HarvestServers,
    /// `z3950servers` (copy-cataloging.md, item 9).
    RecordServers,
    /// `z3950servers_branches`, only for whether a server has rows there.
    RecordServerBranches,
    /// `identity_providers` (institutional-login.md, item 45).
    IdentityProviders,
    /// `identity_provider_domains`, whom each provider let in.
    IdentityProviderDomains,
    /// `aqbudgetperiods`, the budgets (budgets.md, item 22).
    Budgets,
    /// `aqbudgets`, the funds.
    Funds,
    /// `aqbudgetborrowers`, the users of each fund.
    FundUsers,
    /// `aqbudgets_planning`, only counted.
    FundPlanning,
    /// `aqbooksellers`, the vendors (vendors.md, item 13).
    Vendors,
    /// `aqcontacts`, their contacts.
    VendorContacts,
    /// `aqbookseller_aliases`, their other names (vendors.md, item 25.4).
    VendorAliases,
    /// `aqcontract`, their contracts (vendors.md, item 25.6).
    Contracts,
    /// `aqinvoices`, the vendors' invoices (receiving.md, item 21).
    Invoices,
    /// `aqinvoice_adjustments`, the invoices' adjustments.
    InvoiceAdjustments,
    /// `letter`, only the acquisitions modules' (koha-cutover.md, item 9d).
    Letters,
    /// `aqbasket`, the baskets of orders (orders.md, item 27).
    Baskets,
    /// `aqbasketusers`, the users of each basket.
    BasketUsers,
    /// `aqbasketgroups`, the basket groups.
    BasketGroups,
    /// `aqorders`, the order lines (orders.md, item 27).
    OrderLines,
    /// `aqorders_items`, the Items each line made.
    OrderItems,
    /// `aqorders_transfers`, the lines moved to another basket.
    OrderTransfers,
    /// `aqorders_claims`, the claims of late lines (late-orders.md, item 15).
    OrderClaims,
    /// `creator_templates`, the label and card templates (labels.md, item 27).
    PrintTemplates,
    /// `printers_profile`, the printer profiles.
    PrintProfiles,
    /// `creator_layouts`, the label and card layouts (labels.md, item 50).
    LabelLayouts,
    /// `creator_batches`, the label and card batches (labels.md, item 67).
    LabelBatches,
    /// `creator_images`, the images of card layouts (patron-cards.md, item 28).
    LibraryImages,
    /// `virtualshelves`, the lists (lists.md, item 30).
    Lists,
    /// `virtualshelfcontents`, their titles.
    ListEntries,
    /// `virtualshelfshares`, the patrons a private list is shared with.
    ListShares,
}

/// The columns of `creator_templates` kept: all of them (labels.md, item 27).
const PRINT_TEMPLATES: &[&str] = &[
    "template_id",
    "profile_id",
    "template_code",
    "template_desc",
    "page_width",
    "page_height",
    "label_width",
    "label_height",
    "top_text_margin",
    "left_text_margin",
    "top_margin",
    "left_margin",
    "cols",
    "rows",
    "col_gap",
    "row_gap",
    "units",
    "creator",
];

/// The columns of `printers_profile` kept: all of them.
const PRINT_PROFILES: &[&str] = &[
    "profile_id",
    "printer_name",
    "template_id",
    "paper_bin",
    "offset_horz",
    "offset_vert",
    "creep_horz",
    "creep_vert",
    "units",
    "creator",
];

/// The columns of `creator_layouts` the switch reads (labels.md, item 50): `units` and
/// `start_label` are not brought, and `layout_xml` is the card layouts' (patron-cards.md,
/// item 29), whose unit it holds.
const LABEL_LAYOUTS: &[&str] = &[
    "layout_id",
    "barcode_type",
    "printing_type",
    "layout_name",
    "guidebox",
    "oblique_title",
    "font",
    "font_size",
    "scale_width",
    "scale_height",
    "callnum_split",
    "text_justify",
    "format_string",
    "layout_xml",
    "creator",
];

/// The columns of `creator_batches` the switch reads (labels.md, item 67): `branch_code` is
/// not brought, and `borrower_number` is the card batches' (patron-cards.md, item 47).
const LABEL_BATCHES: &[&str] = &[
    "label_id",
    "batch_id",
    "description",
    "item_number",
    "borrower_number",
    "timestamp",
    "creator",
];

/// The columns of `aqbudgetperiods` kept: all of them (budgets.md, item 22).
const BUDGETS: &[&str] = &[
    "budget_period_id",
    "budget_period_startdate",
    "budget_period_enddate",
    "budget_period_active",
    "budget_period_description",
    "budget_period_total",
    "budget_period_locked",
    "sort1_authcat",
    "sort2_authcat",
];

/// The columns of `aqbudgets` kept: all but `timestamp` (budgets.md, item 22).
const FUNDS: &[&str] = &[
    "budget_id",
    "budget_parent_id",
    "budget_code",
    "budget_name",
    "budget_branchcode",
    "budget_amount",
    "budget_encumb",
    "budget_expend",
    "budget_notes",
    "budget_period_id",
    "sort1_authcat",
    "sort2_authcat",
    "budget_owner_id",
    "budget_permission",
];

/// The columns of `aqbooksellers` read: what the registry holds, and what it holds from
/// task 11.2 on, to count (vendors.md, item 13).
/// The columns of `virtualshelves` kept (lists.md, items 31 to 34). The
/// `allow_change_from_*` flags other than `others` say what staff may do, which the
/// permission of item 8 decides here.
const LISTS: &[&str] = &[
    "shelfnumber",
    "shelfname",
    "owner",
    "public",
    "sortfield",
    "lastmodified",
    "created_on",
    "allow_change_from_others",
];

const VENDORS: &[&str] = &[
    "id",
    "name",
    "notes",
    "active",
    "address1",
    "address2",
    "address3",
    "address4",
    "phone",
    "accountnumber",
    "type",
    "postal",
    "url",
    "listprice",
    "invoiceprice",
    "gstreg",
    "listincgst",
    "invoiceincgst",
    "tax_rate",
    "discount",
    "fax",
    "deliverytime",
    "external_id",
    "payment_method",
];

/// The columns of `aqbasket` read: all but `booksellerinvoicenumber`, which Koha leaves
/// empty (orders.md, item 27).
const BASKETS: &[&str] = &[
    "basketno",
    "basketname",
    "note",
    "booksellernote",
    "contractnumber",
    "creationdate",
    "closedate",
    "booksellerid",
    "authorisedby",
    "basketgroupid",
    "deliveryplace",
    "billingplace",
    "branch",
    "is_standing",
    "create_items",
];

/// The columns of `aqbasketgroups` read: all of them (orders.md, item 27).
const BASKET_GROUPS: &[&str] = &[
    "id",
    "name",
    "closed",
    "booksellerid",
    "deliveryplace",
    "freedeliveryplace",
    "deliverycomment",
    "billingplace",
];

/// The columns of `aqorders` the order lines' switch reads (orders.md, item 27). The
/// receipt columns come with the receipts' switch (receiving.md, item 21), `sort1` and
/// `sort2` only to count them.
const ORDER_LINES: &[&str] = &[
    "ordernumber",
    "basketno",
    "biblionumber",
    "deleted_biblionumber",
    "entrydate",
    "created_by",
    "budget_id",
    "currency",
    "quantity",
    "quantityreceived",
    "orderstatus",
    "listprice",
    "discount",
    "tax_rate_on_ordering",
    "tax_value_on_ordering",
    "rrp",
    "rrp_tax_excluded",
    "rrp_tax_included",
    "replacementprice",
    "ecost",
    "ecost_tax_excluded",
    "ecost_tax_included",
    "unitprice",
    "unitprice_tax_excluded",
    "unitprice_tax_included",
    "uncertainprice",
    "order_internalnote",
    "order_vendornote",
    "suppliers_report",
    "suppliers_reference_number",
    "suppliers_reference_qualifier",
    "line_item_id",
    "estimated_delivery_date",
    "datecancellationprinted",
    "cancellationreason",
    "subscriptionid",
    "sort1",
    "sort2",
    // The receipt columns (receiving.md, item 21).
    "datereceived",
    "invoiceid",
    "parent_ordernumber",
    "tax_rate_on_receiving",
    "tax_value_on_receiving",
    "invoice_unitprice",
    "invoice_currency",
];

/// The columns of `aqcontacts` read: all of them (vendors.md, item 13).
const VENDOR_CONTACTS: &[&str] = &[
    "id",
    "name",
    "position",
    "phone",
    "altphone",
    "fax",
    "email",
    "notes",
    "orderacquisition",
    "claimacquisition",
    "claimissues",
    "acqprimary",
    "serialsprimary",
    "booksellerid",
];

/// The columns of `currency` kept: all but `timestamp` (budgets.md, item 7).
const CURRENCY: &[&str] = &[
    "currency",
    "symbol",
    "isocode",
    "rate",
    "active",
    "archived",
    "p_sep_by_space",
    "p_cs_precedes",
];

/// The columns of `suggestions` kept (suggestions.md, item 29). `date`, Koha's timestamp
/// of the row, says nothing `lastmodificationdate` does not.
const SUGGESTIONS: &[&str] = &[
    "suggestionid",
    "suggestedby",
    "suggesteddate",
    "managedby",
    "manageddate",
    "acceptedby",
    "accepteddate",
    "rejectedby",
    "rejecteddate",
    "lastmodificationby",
    "lastmodificationdate",
    "status",
    "archived",
    "note",
    "staff_note",
    "author",
    "title",
    "copyrightdate",
    "publishercode",
    "volumedesc",
    "publicationyear",
    "place",
    "isbn",
    "biblionumber",
    "reason",
    "patronreason",
    "budgetid",
    "branchcode",
    "collectiontitle",
    "itemtype",
    "quantity",
    "currency",
    "price",
    "total",
];

/// The columns of `subscription_numberpatterns` kept: all of them, since each says how an
/// issue is numbered (frequencies-and-patterns.md, item 23).
const SERIAL_PATTERNS: &[&str] = &[
    "id",
    "label",
    "displayorder",
    "description",
    "numberingmethod",
    "label1",
    "add1",
    "every1",
    "whenmorethan1",
    "setto1",
    "numbering1",
    "label2",
    "add2",
    "every2",
    "whenmorethan2",
    "setto2",
    "numbering2",
    "label3",
    "add3",
    "every3",
    "whenmorethan3",
    "setto3",
    "numbering3",
];

/// The columns of `z3950servers` read, which are all of them. `userid` and `password` only
/// say that the server needs them (copy-cataloging.md, item 9g).
pub(super) const RECORD_SERVERS: &[&str] = &[
    "id",
    "host",
    "port",
    "db",
    "userid",
    "password",
    "servername",
    "checked",
    "rank",
    "syntax",
    "timeout",
    "servertype",
    "encoding",
    "recordtype",
    "sru_options",
    "sru_fields",
    "add_xslt",
    "attributes",
];

/// The columns of `branchtransfers` kept (transfers.md, item 17).
const TRANSFERS: &[&str] = &[
    "branchtransfer_id",
    "itemnumber",
    "daterequested",
    "datesent",
    "frombranch",
    "tobranch",
    "datearrived",
    "datecancelled",
    "reason",
];

/// Whether the transfer `cells` tell was made by a rotation.
fn rotated(cells: &[(&str, Option<Vec<u8>>)]) -> bool {
    cells.iter().any(|(column, value)| {
        *column == "reason" && value.as_deref() == Some(b"StockrotationAdvance".as_slice())
    })
}

/// The preferences the switch reads from `systempreferences`; the others are
/// `import-koha-prefs`' (transfers.md, item 14; guarantors.md, item 15;
/// staff-profiles.md, item 41).
pub(super) const READ_PREFERENCES: &[&str] = &[
    "OAI-PMH:HarvestEmailReport",
    "UseBranchTransferLimits",
    "StockRotation",
    "HouseboundModule",
    "EDIFACT",
    "EdifactInvoiceImport",
    "EdifactLSL",
    "EdifactLSQ",
    "BranchTransferLimitsType",
    "StaticHoldsQueueWeight",
    "ChildNeedsGuarantor",
    "borrowerRelationship",
    "NoIssuesChargeGuarantees",
    "NoIssuesChargeGuarantorsWithGuarantees",
    "LocalCoverImages",
    "OPACLocalCoverImages",
    "DefaultClassificationSource",
    "SpecifyDueDate",
    "finesMode",
    "useDaysMode",
    "ReservesMaxPickUpDelay",
    "TranslateNotices",
    "UseCashRegisters",
    "EnablePointOfSale",
    "UseCourseReserves",
    "UseRecalls",
    "EnableBooking",
    "BundleNotLoanValue",
    "BundleLostValue",
    "RecallsMaxPickUpDelay",
    "ERMModule",
    "ILLModule",
    "ArticleRequests",
    "UseCirculationDesks",
    "EnableItemGroups",
    "EnableItemGroupHolds",
    "ILLPartnerCode",
    "ILLHiddenRequestStatuses",
    "ILLModuleDisclaimerByType",
    "ExpireReservesMaxPickUpDelayCharge",
    "DefaultLongOverduePatronCategories",
    "DefaultLongOverdueSkipPatronCategories",
    "OPACHoldsIfAvailableAtPickupExceptions",
    "PatronSelfRegistration",
    "PatronSelfRegistrationDefaultCategory",
    "PatronSelfRegistrationLibraryList",
    "suggestionPatronCategoryExceptions",
    "useDefaultReplacementCost",
    "ProcessingFeeNote",
    "UpdateNotForLoanStatusOnCheckin",
    "UpdateNotForLoanStatusOnCheckout",
    "SkipHoldTrapOnNotForLoanValue",
    "Reference_NFL_Statuses",
    "UpdateItemLocationOnCheckin",
    "UpdateItemLocationOnCheckout",
    "SIP2SortBinMapping",
    "AllowHoldPolicyOverride",
    "AllowRenewalLimitOverride",
    "AllowFineOverrideRenewing",
    "AllowRenewalOnHoldOverride",
    "ItemsDeniedRenewal",
    "IndependentBranches",
    "FailedLoginAttempts",
];

impl Table {
    /// The columns kept, lowercase as the grammar reads them.
    #[expect(clippy::too_many_lines, reason = "one arm for each Koha table read")]
    pub(super) const fn columns(self) -> &'static [&'static str] {
        match self {
            Self::Branches => BRANCHES,
            Self::Categories => &[
                "categorycode",
                "description",
                "enrolmentperiod",
                "enrolmentperioddate",
                "enrolmentfee",
                "category_type",
                "can_be_guarantee",
                "overduenoticerequired",
                "noissuescharge",
                "noissueschargeguarantees",
                "noissueschargeguarantorswithguarantees",
                "enforce_expiry_notice",
                "dateofbirthrequired",
                "upperagelimit",
                "self_renewal_enabled",
                "self_renewal_availability_start",
                "self_renewal_if_expired",
                "self_renewal_fines_block",
                "self_renewal_information_message",
                "self_renewal_failure_message",
                "password_expiry_days",
            ],
            Self::Borrowers => BORROWER_COLUMNS,
            Self::Debarments => &["borrowernumber", "type", "expiration", "created", "comment"],
            Self::RestrictionTypes => &["code", "display_text", "is_system", "lift_after_payment"],
            Self::PolicyAnswers => &["borrowernumber", "type", "given_on", "refused_on"],
            Self::Discharges => &["discharge_id", "borrower", "needed", "validated"],
            Self::Messages => &[
                "borrowernumber",
                "branchcode",
                "message_type",
                "message",
                "message_date",
                "manager_id",
                "patron_read_date",
            ],
            Self::Items => &[
                "itemnumber",
                "biblionumber",
                "barcode",
                "itemlost",
                "itemlost_on",
                "damaged",
                "damaged_on",
                "withdrawn",
                "withdrawn_on",
                "localuse",
                "cn_source",
                "location",
                "permanent_location",
                "itype",
                "ccode",
                "bookable",
            ],
            Self::Issues => &[
                "issue_id",
                "borrowernumber",
                "itemnumber",
                "date_due",
                "branchcode",
                "issuedate",
                "lastreneweddate",
                "renewals_count",
                "onsite_checkout",
                "auto_renew",
                "auto_renew_error",
            ],
            Self::Reserves => RESERVES,
            Self::HoldCancellationRequests => &["hold_id", "creation_date"],
            Self::AccountLines => ACCOUNT_LINES,
            Self::CreditTypes => &["code", "credit_number_enabled"],
            Self::DebitTypes => &[
                "code",
                "description",
                "restricts_checkouts",
                "can_be_sold",
                "default_amount",
                "archived",
            ],
            Self::DebitTypeBranches => &["debit_type_code", "branchcode"],
            Self::Rotations => &["rota_id", "title", "description", "cyclical", "active"],
            Self::RotationStages => &[
                "stage_id",
                "position",
                "rota_id",
                "branchcode_id",
                "duration",
            ],
            Self::RotationItems => &["itemnumber_id", "stage_id", "indemand", "fresh"],
            Self::ItemLimits => &["branchcode", "itemtype", "float_limit"],
            Self::HomeProfiles => &[
                "borrowernumber",
                "day",
                "frequency",
                "fav_itemtypes",
                "fav_subjects",
                "fav_authors",
                "notes",
            ],
            Self::HomeHelpers => &[
                "borrowernumber_id",
                "housebound_chooser",
                "housebound_deliverer",
            ],
            Self::EdiAccounts => EDI_ACCOUNTS,
            Self::OwnEdiCodes => &["ee_id", "branchcode", "ean", "id_code_qualifier"],
            Self::FileServers => FILE_SERVERS,
            Self::MarcOrderAccounts => MARC_ORDER_ACCOUNTS,
            Self::EdiMessages => EDI_MESSAGES,
            Self::HomeVisits => &[
                "id",
                "borrowernumber",
                "appointment_date",
                "day_segment",
                "chooser_brwnumber",
                "deliverer_brwnumber",
            ],
            Self::OverlayRules => &[
                "id", "tag", "module", "filter", "add", "append", "remove", "delete",
            ],
            Self::CashRegisters => CASH_REGISTERS,
            Self::CashRegisterActions => &[
                "id",
                "code",
                "register_id",
                "manager_id",
                "amount",
                "timestamp",
            ],
            Self::Requests => REQUESTS,
            Self::ArticleRequests => ARTICLE_REQUESTS,
            Self::RequestAttributes => &["illrequest_id", "type", "value"],
            Self::RequestComments => &["illrequest_id", "borrowernumber", "comment", "timestamp"],
            Self::OnlineAgreements => &[
                "agreement_id",
                "vendor_id",
                "name",
                "description",
                "status",
                "closure_reason",
                "is_perpetual",
                "renewal_priority",
                "license_info",
            ],
            Self::OnlinePeriods => &[
                "agreement_id",
                "started_on",
                "ended_on",
                "cancellation_deadline",
                "notes",
            ],
            Self::OnlineAgreementLicenses => &[
                "agreement_id",
                "license_id",
                "status",
                "physical_location",
                "notes",
                "uri",
            ],
            Self::OnlineLicenses => &[
                "license_id",
                "name",
                "description",
                "type",
                "status",
                "started_on",
                "ended_on",
            ],
            Self::OnlinePeople => &["agreement_id", "license_id", "user_id", "role"],
            Self::OnlineRelations => &[
                "agreement_id",
                "related_agreement_id",
                "relationship",
                "notes",
            ],
            Self::OnlineDocuments => &[
                "document_id",
                "agreement_id",
                "license_id",
                "file_name",
                "file_description",
                "file_content",
                "uploaded_on",
                "physical_location",
                "uri",
                "notes",
            ],
            Self::OnlinePackages => &[
                "package_id",
                "vendor_id",
                "name",
                "external_id",
                "provider",
                "package_type",
                "content_type",
                "notes",
            ],
            Self::OnlinePackageAgreements => &["package_id", "agreement_id"],
            Self::OnlineTitles => &[
                "title_id",
                "biblio_id",
                "publication_title",
                "external_id",
                "print_identifier",
                "online_identifier",
                "date_first_issue_online",
                "num_first_vol_online",
                "num_first_issue_online",
                "date_last_issue_online",
                "num_last_vol_online",
                "num_last_issue_online",
                "title_url",
                "first_author",
                "embargo_info",
                "coverage_depth",
                "notes",
                "publisher_name",
                "publication_type",
                "monograph_edition",
                "access_type",
            ],
            Self::OnlineTitlePackages => &["title_id", "package_id", "started_on", "ended_on"],
            Self::OnlineUsageProviders => &[
                "erm_usage_data_provider_id",
                "name",
                "description",
                "service_url",
            ],
            Self::OnlineCounterFiles => &[
                "erm_counter_files_id",
                "usage_data_provider_id",
                "filename",
                "file_content",
                "date_uploaded",
            ],
            Self::RequestBatches => &[
                "ill_batch_id",
                "name",
                "patron_id",
                "library_id",
                "status_code",
            ],
            Self::RequestBatchStatuses => &["code", "name"],
            Self::Courses => COURSES,
            Self::CourseInstructors => &["course_id", "borrowernumber"],
            Self::CourseItems => COURSE_ITEMS,
            Self::CourseReserves => &["course_id", "ci_id", "staff_note", "public_note"],
            Self::OldIssues => OLD_ISSUES,
            Self::OldReserves => OLD_RESERVES,
            Self::Recalls => RECALLS,
            Self::Bookings => BOOKINGS,
            Self::ItemBundles => ITEM_BUNDLES,
            Self::ItemGroups => &["item_group_id", "description"],
            Self::ItemGroupItems => &["item_group_id", "item_id"],
            Self::Statistics => &["datetime", "branch", "type", "itemnumber"],
            Self::Rules => &[
                "id",
                "branchcode",
                "categorycode",
                "itemtype",
                "rule_name",
                "rule_value",
            ],
            Self::RepeatableHolidays => REPEATABLE_HOLIDAYS,
            Self::LibraryHours => LIBRARY_HOURS,
            Self::AttributeTypes => ATTRIBUTE_TYPES,
            Self::AttributeTypeBranches => &["bat_code"],
            Self::Attributes => &["id", "borrowernumber", "code", "attribute"],
            Self::AuthorisedValues => &["id", "category", "authorised_value", "lib", "lib_opac"],
            Self::Currencies => CURRENCY,
            Self::MessageAttributes => &["message_attribute_id", "message_name"],
            Self::MessagePreferences => MESSAGE_PREFERENCES,
            Self::MessageTransports => {
                &["borrower_message_preference_id", "message_transport_type"]
            }
            Self::SpecialHolidays => SPECIAL_HOLIDAYS,
            Self::Desks => &["desk_id", "desk_name", "branchcode"],
            Self::BranchGroups => &[
                "id",
                "parent_id",
                "branchcode",
                "title",
                "ft_hide_patron_info",
                "ft_limit_item_editing",
                "ft_search_groups_opac",
                "ft_search_groups_staff",
                "ft_local_hold_group",
                "ft_local_float_group",
            ],
            Self::TransferLimits => &["limitid", "tobranch", "frombranch", "itemtype", "ccode"],
            Self::ItemTypes => &[
                "itemtype",
                "parent_type",
                "description",
                "defaultreplacecost",
                "rentalcharge",
                "rentalcharge_daily",
                "rentalcharge_daily_calendar",
                "rentalcharge_hourly",
                "rentalcharge_hourly_calendar",
                "bookable",
            ],
            Self::OverdueRules => &[
                "overduerules_id",
                "branchcode",
                "categorycode",
                "delay1",
                "letter1",
                "debarred1",
                "delay2",
                "letter2",
                "debarred2",
                "delay3",
                "letter3",
                "debarred3",
            ],
            Self::OverdueTransports => {
                &["overduerules_id", "letternumber", "message_transport_type"]
            }
            Self::Preferences => &["variable", "value"],
            Self::Transfers => TRANSFERS,
            Self::ReturnClaims => &[
                "id",
                "itemnumber",
                "issue_id",
                "borrowernumber",
                "notes",
                "created_on",
                "resolution",
            ],
            Self::UserPermissions => &["borrowernumber", "module_bit", "code"],
            Self::Relationships => &["id", "guarantor_id", "guarantee_id", "relationship"],
            Self::Contents => &[
                "id",
                "category",
                "location",
                "branchcode",
                "published_on",
                "expirationdate",
                "number",
                "borrowernumber",
            ],
            Self::ContentTexts => &["id", "additional_content_id", "title", "content", "lang"],
            Self::CoverImages => &["imagenumber", "biblionumber", "itemnumber", "imagefile"],
            Self::UploadedFiles => UPLOADED_FILES,
            Self::SerialFrequencies => SERIAL_FREQUENCIES,
            Self::SerialPatterns => SERIAL_PATTERNS,
            Self::Subscriptions => SUBSCRIPTIONS,
            Self::Serials => SERIALS,
            Self::SerialItems => &["itemnumber", "serialid"],
            Self::SubscriptionHistories => SUBSCRIPTION_HISTORIES,
            Self::SerialAlerts => &["alertid", "borrowernumber", "type", "externalid"],
            Self::RoutingLists => &["routingid", "borrowernumber", "ranking", "subscriptionid"],
            Self::Suggestions => SUGGESTIONS,
            Self::Tickets => &[
                "id",
                "reporter_id",
                "reported_date",
                "title",
                "body",
                "resolved_date",
                "biblio_id",
            ],
            Self::SearchFilters => SEARCH_FILTERS,
            Self::OaiSets => &["id", "spec", "name"],
            Self::OaiSetDescriptions => &["set_id", "description"],
            Self::OaiSetMappings => &[
                "set_id",
                "rule_order",
                "rule_operator",
                "marcfield",
                "marcsubfield",
                "operator",
                "marcvalue",
            ],
            Self::HarvestServers => &[
                "oai_server_id",
                "endpoint",
                "oai_set",
                "servername",
                "dataformat",
                "recordtype",
                "add_xslt",
            ],
            Self::RecordServers => RECORD_SERVERS,
            Self::RecordServerBranches => &["server_id"],
            Self::IdentityProviders => &[
                "identity_provider_id",
                "code",
                "description",
                "config",
                "matchpoint",
            ],
            Self::IdentityProviderDomains => &[
                "identity_provider_id",
                "domain",
                "allow_opac",
                "allow_staff",
                "auto_register_opac",
                "auto_register_staff",
                "update_on_auth",
            ],
            Self::Budgets => BUDGETS,
            Self::Funds => FUNDS,
            Self::FundUsers => &["budget_id", "borrowernumber"],
            Self::FundPlanning => &["plan_id"],
            Self::Vendors => VENDORS,
            Self::VendorContacts => VENDOR_CONTACTS,
            Self::VendorAliases => &["vendor_alias_id", "vendor_id", "alias"],
            Self::Contracts => &[
                "contractnumber",
                "contractstartdate",
                "contractenddate",
                "contractname",
                "contractdescription",
                "booksellerid",
            ],
            Self::InvoiceFiles => &[
                "file_id",
                "table_tag",
                "record_id",
                "file_name",
                "file_description",
                "file_content",
                "date_uploaded",
            ],
            Self::AdditionalFields => &[
                "id",
                "tablename",
                "name",
                "authorised_value_category",
                "searchable",
                "repeatable",
            ],
            Self::AdditionalFieldValues => {
                &["id", "field_id", "record_table", "record_id", "value"]
            }
            Self::Invoices => &[
                "invoiceid",
                "invoicenumber",
                "booksellerid",
                "shipmentdate",
                "billingdate",
                "closedate",
                "shipmentcost",
                "shipmentcost_budgetid",
                "message_id",
            ],
            Self::Letters => &[
                "id",
                "module",
                "code",
                "branchcode",
                "is_html",
                "title",
                "content",
                "message_transport_type",
                "lang",
            ],
            Self::InvoiceAdjustments => &[
                "adjustment_id",
                "invoiceid",
                "adjustment",
                "reason",
                "note",
                "budget_id",
                "encumber_open",
            ],
            Self::Baskets => BASKETS,
            Self::BasketUsers => &["basketno", "borrowernumber"],
            Self::BasketGroups => BASKET_GROUPS,
            Self::OrderLines => ORDER_LINES,
            Self::OrderItems => &["ordernumber", "itemnumber"],
            Self::OrderTransfers => &["ordernumber_from", "ordernumber_to", "timestamp"],
            Self::OrderClaims => &["id", "ordernumber", "claimed_on"],
            Self::PrintTemplates => PRINT_TEMPLATES,
            Self::PrintProfiles => PRINT_PROFILES,
            Self::LabelLayouts => LABEL_LAYOUTS,
            Self::ClassSources => &["cn_source", "class_split_rule"],
            Self::ClassSplitRules => &["class_split_rule", "split_routine"],
            Self::LabelBatches => LABEL_BATCHES,
            Self::LibraryImages => &["image_id", "image_name", "imagefile"],
            Self::Lists => LISTS,
            Self::ListEntries => &["shelfnumber", "biblionumber", "dateadded", "borrowernumber"],
            Self::ListShares => &[
                "id",
                "shelfnumber",
                "borrowernumber",
                "invitekey",
                "sharedate",
            ],
            Self::AccountOffsets => &[
                "id",
                "credit_id",
                "debit_id",
                "type",
                "amount",
                "created_on",
            ],
        }
    }

    /// Whether the table is one of the small ones, which read fewer rows at most.
    const fn is_small(self) -> bool {
        matches!(
            self,
            Self::Branches
                | Self::Categories
                | Self::BranchGroups
                | Self::Desks
                | Self::Rules
                | Self::OverdueRules
                | Self::OverdueTransports
                | Self::RepeatableHolidays
                | Self::LibraryHours
                | Self::AttributeTypes
                | Self::AttributeTypeBranches
                | Self::AuthorisedValues
                | Self::Currencies
                | Self::ItemTypes
                | Self::MessageAttributes
                | Self::Preferences
                | Self::Contents
                | Self::ContentTexts
                | Self::CoverImages
                | Self::UploadedFiles
                | Self::SerialFrequencies
                | Self::SerialPatterns
                | Self::Subscriptions
                | Self::SearchFilters
                | Self::OaiSets
                | Self::OaiSetDescriptions
                | Self::OaiSetMappings
                | Self::HarvestServers
                | Self::RecordServers
                | Self::RecordServerBranches
                | Self::IdentityProviders
                | Self::IdentityProviderDomains
                | Self::Budgets
                | Self::Funds
                | Self::Vendors
                | Self::VendorContacts
                | Self::VendorAliases
                | Self::Contracts
                | Self::AdditionalFields
                | Self::Letters
                | Self::BasketGroups
                | Self::PrintTemplates
                | Self::PrintProfiles
                | Self::LabelLayouts
                | Self::ClassSources
                | Self::ClassSplitRules
                | Self::LibraryImages
                | Self::OnlineAgreements
                | Self::OnlinePeriods
                | Self::OnlineAgreementLicenses
                | Self::OnlineLicenses
                | Self::OnlinePeople
                | Self::OnlineRelations
                | Self::OnlineDocuments
                | Self::OnlinePackages
                | Self::OnlinePackageAgreements
                | Self::OnlineUsageProviders
                | Self::OnlineCounterFiles
        )
    }

    /// The column a row cannot do without.
    #[expect(clippy::too_many_lines, reason = "one arm for each Koha table read")]
    const fn key(self) -> &'static str {
        match self {
            Self::Desks => "desk_id",
            Self::OwnEdiCodes => "ee_id",
            Self::FileServers => "file_transport_id",
            Self::Branches => "branchcode",
            Self::Categories => "categorycode",
            Self::Borrowers
            | Self::HomeProfiles
            | Self::Debarments
            | Self::Messages
            | Self::PolicyAnswers
            | Self::UserPermissions => "borrowernumber",
            Self::Discharges => "discharge_id",
            Self::Items | Self::SerialItems => "itemnumber",
            Self::Issues | Self::OldIssues => "issue_id",
            Self::Reserves | Self::OldReserves => "reserve_id",
            Self::HoldCancellationRequests => "hold_id",
            Self::Recalls => "recall_id",
            Self::Bookings => "booking_id",
            Self::ItemBundles => "item",
            Self::ItemGroups => "item_group_id",
            Self::ItemGroupItems => "item_id",
            Self::Statistics => "type",
            Self::TransferLimits => "limitid",
            Self::ItemTypes | Self::ItemLimits => "itemtype",
            Self::OverdueRules | Self::OverdueTransports => "overduerules_id",
            Self::Preferences => "variable",
            Self::Transfers => "branchtransfer_id",
            Self::AccountLines => "accountlines_id",
            Self::AttributeTypes
            | Self::RestrictionTypes
            | Self::CreditTypes
            | Self::DebitTypes
            | Self::RequestBatchStatuses => "code",
            Self::AttributeTypeBranches => "bat_code",
            Self::DebitTypeBranches => "debit_type_code",
            Self::Rotations => "rota_id",
            Self::RotationStages => "stage_id",
            Self::RotationItems => "itemnumber_id",
            Self::HomeHelpers => "borrowernumber_id",
            Self::Currencies => "currency",
            Self::MessageAttributes => "message_attribute_id",
            Self::CoverImages => "imagenumber",
            Self::Suggestions => "suggestionid",
            Self::Subscriptions | Self::SubscriptionHistories => "subscriptionid",
            Self::Serials => "serialid",
            Self::SerialAlerts => "alertid",
            Self::RoutingLists => "routingid",
            Self::SearchFilters => "search_filter_id",
            Self::OaiSetDescriptions | Self::OaiSetMappings => "set_id",
            Self::HarvestServers => "endpoint",
            Self::RecordServers => "servername",
            Self::RecordServerBranches => "server_id",
            Self::IdentityProviders | Self::IdentityProviderDomains => "identity_provider_id",
            Self::Budgets => "budget_period_id",
            Self::LibraryHours => "library_id",
            Self::Funds | Self::FundUsers => "budget_id",
            Self::FundPlanning => "plan_id",
            Self::VendorAliases => "vendor_alias_id",
            Self::Contracts => "contractnumber",
            Self::InvoiceFiles => "file_id",
            Self::Invoices => "invoiceid",
            Self::InvoiceAdjustments => "adjustment_id",
            Self::Baskets | Self::BasketUsers => "basketno",
            Self::OrderLines | Self::OrderItems | Self::OrderClaims => "ordernumber",
            Self::OrderTransfers => "ordernumber_to",
            Self::PrintTemplates => "template_id",
            Self::PrintProfiles => "profile_id",
            Self::LabelLayouts => "layout_id",
            Self::ClassSources => "cn_source",
            Self::ClassSplitRules => "class_split_rule",
            Self::LabelBatches => "label_id",
            Self::LibraryImages => "image_id",
            Self::Lists | Self::ListEntries => "shelfnumber",
            Self::Requests | Self::RequestAttributes | Self::RequestComments => "illrequest_id",
            Self::RequestBatches => "ill_batch_id",
            Self::OnlineAgreements | Self::OnlinePeriods | Self::OnlineAgreementLicenses => {
                "agreement_id"
            }
            Self::OnlineLicenses => "license_id",
            Self::OnlinePeople => "user_id",
            Self::OnlineRelations => "related_agreement_id",
            Self::OnlineDocuments => "document_id",
            Self::OnlinePackages | Self::OnlinePackageAgreements => "package_id",
            Self::OnlineTitles | Self::OnlineTitlePackages => "title_id",
            Self::OnlineUsageProviders => "erm_usage_data_provider_id",
            Self::OnlineCounterFiles => "erm_counter_files_id",
            Self::Courses | Self::CourseInstructors => "course_id",
            Self::CourseItems | Self::CourseReserves => "ci_id",
            Self::MessagePreferences | Self::MessageTransports => "borrower_message_preference_id",
            Self::AccountOffsets
            | Self::CashRegisters
            | Self::CashRegisterActions
            | Self::Attributes
            | Self::Relationships
            | Self::Contents
            | Self::ContentTexts
            | Self::AuthorisedValues
            | Self::Rules
            | Self::RepeatableHolidays
            | Self::SpecialHolidays
            | Self::SerialFrequencies
            | Self::SerialPatterns
            | Self::UploadedFiles
            | Self::Vendors
            | Self::VendorContacts
            | Self::BasketGroups
            | Self::ListShares
            | Self::ReturnClaims
            | Self::AdditionalFields
            | Self::AdditionalFieldValues
            | Self::OaiSets
            | Self::Letters
            | Self::BranchGroups
            | Self::OverlayRules
            | Self::ArticleRequests
            | Self::HomeVisits
            | Self::EdiAccounts
            | Self::MarcOrderAccounts
            | Self::EdiMessages
            | Self::Tickets => "id",
        }
    }
}

/// The columns of `vendor_edi_accounts` the migration reads (edifact.md, item 101).
const EDI_ACCOUNTS: &[&str] = &[
    "id",
    "description",
    "vendor_id",
    "san",
    "standard",
    "id_code_qualifier",
    "quotes_enabled",
    "invoices_enabled",
    "orders_enabled",
    "responses_enabled",
    "auto_orders",
    "shipment_budget",
    "plugin",
    "file_transport_id",
    "po_is_basketname",
];

/// Those of `marc_order_accounts` (order-files.md, item 13).
const MARC_ORDER_ACCOUNTS: &[&str] = &[
    "id",
    "description",
    "vendor_id",
    "budget_id",
    "download_directory",
    "matcher_id",
    "match_field",
    "match_value",
    "basket_name_field",
];

/// Those of `edifact_messages` (item 107).
const EDI_MESSAGES: &[&str] = &[
    "id",
    "message_type",
    "transfer_date",
    "edi_acct",
    "status",
    "basketno",
    "raw_msg",
    "filename",
    "deleted",
];

/// Those of `file_transports` (item 104): never the password nor the key.
const FILE_SERVERS: &[&str] = &[
    "file_transport_id",
    "host",
    "port",
    "transport",
    "passive",
    "user_name",
    "auth_mode",
    "download_directory",
    "upload_directory",
];

/// The columns of `borrowers` the migration reads.
const BORROWER_COLUMNS: &[&str] = &[
    "borrowernumber",
    "cardnumber",
    "surname",
    "firstname",
    "preferred_name",
    "dateofbirth",
    "email",
    "emailpro",
    "phone",
    "mobile",
    "smsalertnumber",
    "phonepro",
    "streettype",
    "address",
    "streetnumber",
    "address2",
    "city",
    "state",
    "zipcode",
    "country",
    "branchcode",
    "categorycode",
    "dateenrolled",
    "dateexpiry",
    "borrowernotes",
    "privacy",
    "flags",
    "password",
    "password_expiration_date",
    "autorenew_checkouts",
    "lastseen",
    "lang",
    "contactname",
    "contactfirstname",
    "relationship",
    "privacy_guarantor_checkouts",
    "privacy_guarantor_fines",
    "gonenoaddress",
    "lost",
    "login_attempts",
];

/// Columns of `borrowers` the Elzevir does not keep, counted for the report when filled
/// (item 17). Koha 26.05 `kohastructure.sql`.
pub const LEFT_OUT_COLUMNS: &[&str] = &[
    "title",
    "othernames",
    "initials",
    "pronouns",
    "middle_name",
    "fax",
    "b_streetnumber",
    "b_streettype",
    "b_address",
    "b_address2",
    "b_city",
    "b_state",
    "b_zipcode",
    "b_country",
    "b_email",
    "b_phone",
    "contacttitle",
    "sex",
    "opacnote",
    "contactnote",
    "sort1",
    "sort2",
    "altcontactfirstname",
    "altcontactsurname",
    "altcontactaddress1",
    "altcontactaddress2",
    "altcontactaddress3",
    "altcontactstate",
    "altcontactzipcode",
    "altcontactcountry",
    "altcontactphone",
    "userid",
];

/// One row: the kept columns and their values, `None` for SQL `NULL`.
pub(super) type Row = Vec<(&'static str, Option<Vec<u8>>)>;

/// What the dump had in the four tables.
#[derive(Default)]
pub(super) struct KohaTables {
    pub(super) rows: BTreeMap<Table, Vec<Row>>,
    /// For each column of [`LEFT_OUT_COLUMNS`], how many patrons had it filled.
    pub(super) left_out: BTreeMap<&'static str, usize>,
    /// Whether the dump declares `borrowers`, even empty.
    declares_patrons: bool,
    /// Bytes of news and page texts kept so far.
    contents_html: usize,
    /// Bytes of cover images kept so far.
    cover_images: usize,
    /// Bytes of files of invoices, documents of agreements, and reports of usage kept so far.
    invoice_files: usize,
}

impl KohaTables {
    /// Counts the image of `cells` to the most images one dump may have.
    fn count_image(&mut self, offset: u64, cells: &Row) -> Result<(), DumpError> {
        let bytes = cells
            .iter()
            .find(|(column, _)| *column == "imagefile")
            .and_then(|(_, value)| value.as_ref().map(Vec::len))
            .unwrap_or(0);
        self.cover_images = self.cover_images.saturating_add(bytes);
        if self.cover_images > MAX_COVER_IMAGES_BYTES {
            return Err(DumpError {
                offset,
                problem: DumpProblem::Limit("bytes of images"),
            });
        }
        Ok(())
    }

    /// Drops the bytes of a file once all of them pass the most one dump
    /// brings; the row stays, to be counted.
    fn spare(&mut self, cells: &mut Row) {
        for (_, value) in cells
            .iter_mut()
            .filter(|(column, _)| ["file_content", "raw_msg"].contains(column))
        {
            let kept = self
                .invoice_files
                .saturating_add(value.as_ref().map_or(0, Vec::len));
            if kept > MAX_INVOICE_FILES_BYTES {
                *value = None;
            } else {
                self.invoice_files = kept;
            }
        }
    }
}

/// Whether the row of `systempreferences` is of a preference the switch reads.
fn is_read_preference(cells: &Row) -> bool {
    cells.iter().any(|(column, value)| {
        *column == "variable"
            && (value.as_deref())
                .is_some_and(|name| READ_PREFERENCES.iter().any(|read| read.as_bytes() == name))
    })
}

/// Whether the value of an additional field is said to be of something other than a basket or
/// an invoice.
fn of_no_purchase(cells: &[(&str, Option<Vec<u8>>)]) -> bool {
    cells.iter().any(|(column, value)| {
        *column == "record_table"
            && (value.as_deref())
                .is_some_and(|value| !matches!(value, b"" | b"aqbasket" | b"aqinvoices"))
    })
}

/// The table of Koha's acquisitions that a name stands for: those whose name starts with `aq`.
fn acquisitions_table(name: &str) -> Option<Table> {
    Some(match name {
        "aqbudgetperiods" => Table::Budgets,
        "aqbudgets" => Table::Funds,
        "aqbudgetborrowers" => Table::FundUsers,
        "aqbudgets_planning" => Table::FundPlanning,
        "aqbooksellers" => Table::Vendors,
        "aqcontacts" => Table::VendorContacts,
        "aqbookseller_aliases" => Table::VendorAliases,
        "aqcontract" => Table::Contracts,
        "aqinvoices" => Table::Invoices,
        "aqinvoice_adjustments" => Table::InvoiceAdjustments,
        "aqbasket" => Table::Baskets,
        "aqbasketusers" => Table::BasketUsers,
        "aqbasketgroups" => Table::BasketGroups,
        "aqorders" => Table::OrderLines,
        "aqorders_items" => Table::OrderItems,
        "aqorders_transfers" => Table::OrderTransfers,
        "aqorders_claims" => Table::OrderClaims,
        _ => return None,
    })
}

/// The tables of Koha's electronic resources: those whose name starts with `erm_`.
fn online_table(name: &str) -> Option<Table> {
    Some(match name {
        "erm_agreements" => Table::OnlineAgreements,
        "erm_agreement_periods" => Table::OnlinePeriods,
        "erm_agreement_licenses" => Table::OnlineAgreementLicenses,
        "erm_licenses" => Table::OnlineLicenses,
        "erm_user_roles" => Table::OnlinePeople,
        "erm_agreement_relationships" => Table::OnlineRelations,
        "erm_documents" => Table::OnlineDocuments,
        "erm_eholdings_packages" => Table::OnlinePackages,
        "erm_eholdings_packages_agreements" => Table::OnlinePackageAgreements,
        "erm_eholdings_titles" => Table::OnlineTitles,
        "erm_eholdings_resources" => Table::OnlineTitlePackages,
        "erm_usage_data_providers" => Table::OnlineUsageProviders,
        "erm_counter_files" => Table::OnlineCounterFiles,
        _ => return None,
    })
}

/// The tables of the modules that are off in a new library.
fn module_table(name: &str) -> Option<Table> {
    match name {
        "illrequests" => Some(Table::Requests),
        "article_requests" => Some(Table::ArticleRequests),
        "illrequestattributes" => Some(Table::RequestAttributes),
        "illcomments" => Some(Table::RequestComments),
        "illbatches" => Some(Table::RequestBatches),
        "illbatch_statuses" => Some(Table::RequestBatchStatuses),
        "recalls" => Some(Table::Recalls),
        "stockrotationrotas" => Some(Table::Rotations),
        "stockrotationstages" => Some(Table::RotationStages),
        "stockrotationitems" => Some(Table::RotationItems),
        "library_float_limits" => Some(Table::ItemLimits),
        "housebound_profile" => Some(Table::HomeProfiles),
        "housebound_role" => Some(Table::HomeHelpers),
        "housebound_visit" => Some(Table::HomeVisits),
        "vendor_edi_accounts" => Some(Table::EdiAccounts),
        "edifact_ean" => Some(Table::OwnEdiCodes),
        "file_transports" => Some(Table::FileServers),
        "marc_order_accounts" => Some(Table::MarcOrderAccounts),
        "edifact_messages" => Some(Table::EdiMessages),
        "bookings" => Some(Table::Bookings),
        "item_bundles" => Some(Table::ItemBundles),
        "item_groups" => Some(Table::ItemGroups),
        "item_group_items" => Some(Table::ItemGroupItems),
        "courses" => Some(Table::Courses),
        "course_instructors" => Some(Table::CourseInstructors),
        "course_items" => Some(Table::CourseItems),
        "course_reserves" => Some(Table::CourseReserves),
        _ => online_table(name),
    }
}

/// The columns of Koha's `name` that some step of the migration keeps, `None` when no step
/// reads the table.
#[cfg(test)]
pub(crate) fn kept_columns(name: &str) -> Option<&'static [&'static str]> {
    KohaTables::default()
        .table(name, false)
        .ok()?
        .map(Table::columns)
}

impl Target for KohaTables {
    type Table = Table;
    type Column = &'static str;
    const WHOLE_DATABASE: bool = true;
    const MAX_BYTES: u64 = MAX_DATABASE_DUMP_BYTES;

    fn table(&mut self, name: &str, declared: bool) -> Result<Option<Table>, DumpProblem> {
        self.declares_patrons |= declared && name == "borrowers";
        Ok(match name {
            "branches" => Some(Table::Branches),
            "categories" => Some(Table::Categories),
            "borrowers" => Some(Table::Borrowers),
            "borrower_debarments" => Some(Table::Debarments),
            "messages" => Some(Table::Messages),
            "restriction_types" => Some(Table::RestrictionTypes),
            "patron_consent" => Some(Table::PolicyAnswers),
            "discharges" => Some(Table::Discharges),
            "items" => Some(Table::Items),
            "issues" => Some(Table::Issues),
            "reserves" => Some(Table::Reserves),
            "hold_cancellation_requests" => Some(Table::HoldCancellationRequests),
            "accountlines" => Some(Table::AccountLines),
            "account_offsets" => Some(Table::AccountOffsets),
            "account_credit_types" => Some(Table::CreditTypes),
            "account_debit_types" => Some(Table::DebitTypes),
            "account_debit_types_branches" => Some(Table::DebitTypeBranches),
            "marc_overlay_rules" => Some(Table::OverlayRules),
            "cash_registers" => Some(Table::CashRegisters),
            "cash_register_actions" => Some(Table::CashRegisterActions),
            "old_issues" => Some(Table::OldIssues),
            "old_reserves" => Some(Table::OldReserves),
            "statistics" => Some(Table::Statistics),
            "branch_transfer_limits" => Some(Table::TransferLimits),
            "library_groups" => Some(Table::BranchGroups),
            "desks" => Some(Table::Desks),
            "itemtypes" => Some(Table::ItemTypes),
            "overduerules" => Some(Table::OverdueRules),
            "overduerules_transport_types" => Some(Table::OverdueTransports),
            "systempreferences" => Some(Table::Preferences),
            "branchtransfers" => Some(Table::Transfers),
            "return_claims" => Some(Table::ReturnClaims),
            "user_permissions" => Some(Table::UserPermissions),
            "borrower_relationships" => Some(Table::Relationships),
            "additional_contents" => Some(Table::Contents),
            "additional_contents_localizations" => Some(Table::ContentTexts),
            "cover_images" => Some(Table::CoverImages),
            "uploaded_files" => Some(Table::UploadedFiles),
            "subscription_frequencies" => Some(Table::SerialFrequencies),
            "subscription_numberpatterns" => Some(Table::SerialPatterns),
            "subscription" => Some(Table::Subscriptions),
            "serial" => Some(Table::Serials),
            "serialitems" => Some(Table::SerialItems),
            "subscriptionhistory" => Some(Table::SubscriptionHistories),
            "alert" => Some(Table::SerialAlerts),
            "subscriptionroutinglist" => Some(Table::RoutingLists),
            "suggestions" => Some(Table::Suggestions),
            "tickets" => Some(Table::Tickets),
            "search_filters" => Some(Table::SearchFilters),
            "oai_sets" => Some(Table::OaiSets),
            "oai_sets_descriptions" => Some(Table::OaiSetDescriptions),
            "oai_sets_mappings" => Some(Table::OaiSetMappings),
            "oai_servers" => Some(Table::HarvestServers),
            "z3950servers" => Some(Table::RecordServers),
            "z3950servers_branches" => Some(Table::RecordServerBranches),
            "identity_providers" => Some(Table::IdentityProviders),
            "identity_provider_domains" => Some(Table::IdentityProviderDomains),
            "misc_files" => Some(Table::InvoiceFiles),
            "additional_fields" => Some(Table::AdditionalFields),
            "additional_field_values" => Some(Table::AdditionalFieldValues),
            "letter" => Some(Table::Letters),
            "creator_templates" => Some(Table::PrintTemplates),
            "printers_profile" => Some(Table::PrintProfiles),
            "creator_layouts" => Some(Table::LabelLayouts),
            "class_sources" => Some(Table::ClassSources),
            "class_split_rules" => Some(Table::ClassSplitRules),
            "creator_batches" => Some(Table::LabelBatches),
            "creator_images" => Some(Table::LibraryImages),
            "virtualshelves" => Some(Table::Lists),
            "virtualshelfcontents" => Some(Table::ListEntries),
            "virtualshelfshares" => Some(Table::ListShares),
            "circulation_rules" => Some(Table::Rules),
            "repeatable_holidays" => Some(Table::RepeatableHolidays),
            "special_holidays" => Some(Table::SpecialHolidays),
            "library_hours" => Some(Table::LibraryHours),
            "borrower_attribute_types" => Some(Table::AttributeTypes),
            "borrower_attribute_types_branches" => Some(Table::AttributeTypeBranches),
            "borrower_attributes" => Some(Table::Attributes),
            "authorised_values" => Some(Table::AuthorisedValues),
            "currency" => Some(Table::Currencies),
            "message_attributes" => Some(Table::MessageAttributes),
            "borrower_message_preferences" => Some(Table::MessagePreferences),
            "borrower_message_transport_preferences" => Some(Table::MessageTransports),
            other => acquisitions_table(other).or_else(|| module_table(other)),
        })
    }

    fn column(&self, table: Table, name: &str) -> Option<&'static str> {
        let left_out: &[&'static str] = if table == Table::Borrowers {
            LEFT_OUT_COLUMNS
        } else {
            &[]
        };
        table
            .columns()
            .iter()
            .chain(left_out)
            .find(|column| **column == name)
            .copied()
    }

    fn max_value_bytes(&self, column: &'static str) -> usize {
        // Of the kept columns, only `additional_contents_localizations` has `content`, and
        // `imagefile` is the image of `cover_images` or `creator_images`.
        match column {
            "content" => MAX_CONTENT_HTML_BYTES,
            "imagefile" => MAX_COVER_IMAGE_BYTES,
            "file_content" | "raw_msg" => MAX_INVOICE_FILE_BYTES,
            _ => MAX_SQL_VALUE_BYTES,
        }
    }

    fn has_keys(&self, table: Table, layout: &[Option<&'static str>]) -> bool {
        layout.contains(&Some(table.key()))
    }

    fn push(&mut self, table: Table, offset: u64, mut cells: Row) -> Result<(), DumpError> {
        // Of the additional fields' values only those of purchases come; the rest never
        // counts to the limit. An older Koha does not say the table.
        if table == Table::AdditionalFieldValues && of_no_purchase(&cells) {
            return Ok(());
        }
        // Of `statistics` only the in-house uses come; the rest never counts to the limit.
        if table == Table::Statistics
            && !cells
                .iter()
                .any(|(column, value)| *column == "type" && value.as_deref() == Some(b"localuse"))
        {
            return Ok(());
        }
        // Of `systempreferences` only the transfer limits' come.
        if table == Table::Preferences && !is_read_preference(&cells) {
            return Ok(());
        }
        // Of `letter` only the acquisitions modules' and that of a cancelled hold come: the
        // other notices are not switched.
        if table == Table::Letters {
            let field = |name: &str| {
                cells
                    .iter()
                    .find(|(column, _)| *column == name)
                    .and_then(|(_, value)| value.as_deref())
                    .unwrap_or_default()
            };
            if !super::letters::is_read(field("module"), field("code")) {
                return Ok(());
            }
        }
        // Of `branchtransfers` only the open ones come: the others are history the Elzevir
        // does not keep, but for the last day a rotation moved an Item (rotation.md, item 25).
        let says =
            |name: &str| (cells.iter()).any(|(column, value)| *column == name && value.is_some());
        if table == Table::Transfers
            && (says("datearrived") || says("datecancelled"))
            && !(says("datearrived") && rotated(&cells))
        {
            return Ok(());
        }
        // A settled return claim stays in Koha.
        if table == Table::ReturnClaims
            && cells.iter().any(|(column, value)| {
                *column == "resolution" && value.as_ref().is_some_and(|code| !code.is_empty())
            })
        {
            return Ok(());
        }
        if table == Table::ContentTexts {
            let bytes: usize = cells
                .iter()
                .filter_map(|(_, value)| value.as_ref().map(Vec::len))
                .sum();
            self.contents_html = self.contents_html.saturating_add(bytes);
            if self.contents_html > MAX_CONTENTS_HTML_BYTES {
                return Err(DumpError {
                    offset,
                    problem: DumpProblem::Limit("bytes of news and pages"),
                });
            }
        }
        if matches!(table, Table::CoverImages | Table::LibraryImages) {
            self.count_image(offset, &cells)?;
        }
        if matches!(
            table,
            Table::InvoiceFiles
                | Table::OnlineDocuments
                | Table::OnlineCounterFiles
                | Table::EdiMessages
        ) {
            self.spare(&mut cells);
        }
        let rows = self.rows.entry(table).or_default();
        let most = if table.is_small() {
            MAX_SMALL_ROWS
        } else {
            MAX_KOHA_ROWS
        };
        if rows.len() == most {
            return Err(DumpError {
                offset,
                problem: DumpProblem::Limit("rows of one table"),
            });
        }
        let mut kept = Vec::with_capacity(cells.len());
        for (column, value) in cells {
            // Only `borrowers` has left-out columns, and `title` is kept elsewhere.
            if table == Table::Borrowers && LEFT_OUT_COLUMNS.contains(&column) {
                if value
                    .as_deref()
                    .is_some_and(|value| !matches!(value.trim_ascii(), b"" | b"0"))
                {
                    *self.left_out.entry(column).or_default() += 1;
                }
                // The patron does not keep `userid`, but a staff account takes it as its
                // login (staff-profiles.md, item 19).
                if column == "userid" {
                    kept.push((column, value));
                }
            } else {
                kept.push((column, value));
            }
        }
        rows.push(kept);
        Ok(())
    }

    fn finish(&self, _any: bool) -> Result<(), DumpProblem> {
        if self.declares_patrons {
            Ok(())
        } else {
            Err(DumpProblem::MissingPatrons)
        }
    }
}
