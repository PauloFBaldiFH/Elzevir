// SPDX-License-Identifier: GPL-3.0-or-later
//! Where each column goes that the switch does not keep, of the tables it reads
//! (docs/specs/migration/koha-left-behind.md, items 5a and 5b). A table that has a place
//! may still lose a column; `tests::every_column_of_a_table_the_switch_reads_has_a_place`
//! compares these names with Koha's own.

/// Why a column is not among those the step of its table keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fate {
    /// Another reading of the dump takes it: the catalog or the preferences.
    ReadElsewhere,
    /// Koha's own workings: a key, a moment of the row, something it computes from other
    /// tables or no longer uses. Nothing the library wrote.
    OfKoha,
    /// It stays in Koha: the report counts the rows that say something in it.
    StaysThere,
}
use Fate::{OfKoha, ReadElsewhere, StaysThere};

/// The columns of the tables the switch reads that no step of the migration keeps, in
/// small letters as the dump is read.
pub(super) const COLUMNS: &[(&str, Fate, &[&str])] = &[
    ("account_credit_types", OfKoha, &["is_system"]),
    (
        "account_credit_types",
        StaysThere,
        &["description", "can_be_added_manually", "archived"],
    ),
    ("account_debit_types", OfKoha, &["is_system"]),
    ("account_debit_types", StaysThere, &["can_be_invoiced"]),
    ("accountlines", OfKoha, &["interface"]),
    ("accountlines", StaysThere, &["old_issue_id"]),
    ("additional_contents", OfKoha, &["code", "updated_on"]),
    ("additional_contents_localizations", OfKoha, &["updated_on"]),
    (
        "additional_fields",
        StaysThere,
        &["marcfield", "marcfield_mode"],
    ),
    ("aqbasket", StaysThere, &["booksellerinvoicenumber"]),
    ("aqbudgets", OfKoha, &["timestamp"]),
    (
        "aqbudgets_planning",
        StaysThere,
        &[
            "budget_id",
            "budget_period_id",
            "estimated_amount",
            "authcat",
            "authvalue",
            "display",
        ],
    ),
    ("aqinvoice_adjustments", OfKoha, &["timestamp"]),
    (
        "aqorders",
        OfKoha,
        &["timestamp", "tax_rate_bak", "tax_value_bak"],
    ),
    (
        "aqorders",
        StaysThere,
        &["freight", "budgetdate", "sort1_authcat", "sort2_authcat"],
    ),
    ("aqorders_items", OfKoha, &["timestamp"]),
    ("authorised_values", StaysThere, &["imageurl"]),
    // Which branches each attribute type is of is said by the step that reads the types.
    (
        "borrower_attribute_types_branches",
        StaysThere,
        &["b_branchcode"],
    ),
    (
        "borrower_debarments",
        OfKoha,
        &["borrower_debarment_id", "updated"],
    ),
    ("borrower_debarments", StaysThere, &["manager_id"]),
    // Computed from the restrictions, which come.
    (
        "borrowers",
        OfKoha,
        &[
            "debarred",
            "debarredcomment",
            "updated_on",
            "overdrive_auth_token",
            "anonymized",
        ],
    ),
    // The login of a staff account takes it.
    ("borrowers", ReadElsewhere, &["userid"]),
    (
        "borrowers",
        StaysThere,
        &[
            "middle_name",
            "title",
            "othernames",
            "initials",
            "pronouns",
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
            "date_renewed",
            "contacttitle",
            "sex",
            "secret",
            "auth_method",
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
            "sms_provider_id",
            "checkprevcheckout",
            "primary_contact_method",
            "protected",
        ],
    ),
    // Koha says that it does not use it.
    ("branches", OfKoha, &["issuing"]),
    (
        "branches",
        StaysThere,
        &[
            "branchfax",
            "branchreplyto",
            "branchreturnpath",
            "branchnotes",
            "geolocation",
            "marcorgcode",
            "opacuserjs",
            "opacusercss",
        ],
    ),
    // Only of the open transfers, which have no reason to have been cancelled.
    ("branchtransfers", OfKoha, &["cancellation_reason"]),
    ("branchtransfers", StaysThere, &["comments"]),
    (
        "categories",
        StaysThere,
        &[
            "hidelostitems",
            "blockexpiredpatronopacactions",
            "default_privacy",
            "checkprevcheckout",
            "can_place_ill_in_opac",
            "reset_password",
            "change_password",
            "min_password_length",
            "require_strong_password",
            "force_password_reset_when_set_by_staff",
            "exclude_from_local_holds_priority",
        ],
    ),
    // Koha ships them, and only how each splits a call number is read.
    (
        "class_sources",
        OfKoha,
        &["description", "used", "class_sort_rule"],
    ),
    ("class_split_rules", OfKoha, &["description"]),
    ("class_split_rules", StaysThere, &["split_regex"]),
    // What the Item had before the course, which the catalog reads.
    (
        "course_items",
        ReadElsewhere,
        &["itype_storage", "ccode_storage", "homebranch_storage"],
    ),
    ("course_items", OfKoha, &["timestamp"]),
    (
        "course_items",
        StaysThere,
        &["homebranch", "holdingbranch", "holdingbranch_storage"],
    ),
    ("course_reserves", OfKoha, &["cr_id", "timestamp"]),
    ("courses", OfKoha, &["timestamp"]),
    ("item_group_items", OfKoha, &["item_group_items_id"]),
    ("item_groups", ReadElsewhere, &["biblio_id"]),
    ("item_groups", OfKoha, &["created_on", "updated_on"]),
    ("item_groups", StaysThere, &["display_order"]),
    // The status says the first; the second is written and read nowhere.
    ("recalls", OfKoha, &["completed", "priority"]),
    (
        "cover_images",
        OfKoha,
        &["mimetype", "thumbnail", "timestamp"],
    ),
    ("creator_batches", StaysThere, &["branch_code"]),
    ("creator_layouts", StaysThere, &["start_label", "units"]),
    ("currency", OfKoha, &["timestamp"]),
    (
        "hold_cancellation_requests",
        OfKoha,
        &["hold_cancellation_request_id"],
    ),
    // How the patron came to the service may tell why; the library reads it in Koha
    // (home-delivery.md, item 18).
    ("edifact_ean", StaysThere, &["description"]),
    ("edifact_messages", OfKoha, &["vendor_id"]),
    ("file_transports", OfKoha, &["status", "debug"]),
    (
        "file_transports",
        StaysThere,
        &["name", "password", "key_file"],
    ),
    (
        "marc_order_accounts",
        OfKoha,
        &[
            "overlay_action",
            "nomatch_action",
            "item_action",
            "parse_items",
            "record_type",
            "encoding",
        ],
    ),
    ("vendor_edi_accounts", OfKoha, &["last_activity"]),
    ("housebound_profile", StaysThere, &["referral"]),
    (
        "identity_provider_domains",
        OfKoha,
        &["identity_provider_domain_id"],
    ),
    (
        "identity_provider_domains",
        StaysThere,
        &["default_library_id", "default_category_id"],
    ),
    (
        "identity_providers",
        StaysThere,
        &["protocol", "mapping", "icon_url"],
    ),
    ("illbatch_statuses", OfKoha, &["id", "is_system"]),
    ("erm_agreement_licenses", OfKoha, &["agreement_license_id"]),
    ("erm_agreement_periods", OfKoha, &["agreement_period_id"]),
    ("erm_counter_files", OfKoha, &["type"]),
    ("erm_documents", OfKoha, &["file_type"]),
    ("erm_eholdings_packages", OfKoha, &["created_on"]),
    ("erm_eholdings_resources", OfKoha, &["resource_id"]),
    (
        "erm_eholdings_resources",
        StaysThere,
        &["vendor_id", "proxy"],
    ),
    (
        "erm_eholdings_titles",
        StaysThere,
        &[
            "date_monograph_published_print",
            "date_monograph_published_online",
            "monograph_volume",
            "first_editor",
            "parent_publication_title_id",
            "preceding_publication_title_id",
        ],
    ),
    ("erm_licenses", StaysThere, &["vendor_id"]),
    (
        "erm_usage_data_providers",
        OfKoha,
        &["active", "method", "service_type", "report_release"],
    ),
    (
        "erm_usage_data_providers",
        StaysThere,
        &[
            "aggregator",
            "customer_id",
            "requestor_id",
            "api_key",
            "requestor_name",
            "requestor_email",
            "report_types",
            "service_platform",
        ],
    ),
    ("erm_user_roles", OfKoha, &["user_role_id"]),
    ("illbatches", StaysThere, &["backend"]),
    ("illcomments", OfKoha, &["illcomment_id"]),
    ("illrequestattributes", OfKoha, &["backend", "readonly"]),
    (
        "illrequests",
        StaysThere,
        &["managedby", "deleted_biblio_id", "replied"],
    ),
    // A loan that goes on has neither.
    (
        "issues",
        OfKoha,
        &["returndate", "checkin_library", "timestamp"],
    ),
    (
        "issues",
        StaysThere,
        &[
            "issuer_id",
            "booking_id",
            "unseen_renewals",
            "note",
            "notedate",
            "noteseen",
        ],
    ),
    (
        "items",
        ReadElsewhere,
        &[
            "dateaccessioned",
            "homebranch",
            "holdingbranch",
            "price",
            "replacementprice",
            "notforloan",
            "itemcallnumber",
            "restricted",
            "itemnotes",
            "itemnotes_nonpublic",
            "enumchron",
            "copynumber",
            "stocknumber",
            "materials",
        ],
    ),
    // Counted by Koha from the loans and the holds, or computed from another column.
    (
        "items",
        OfKoha,
        &[
            "biblioitemnumber",
            "issues",
            "renewals",
            "reserves",
            "timestamp",
            "deleted_on",
            "onloan",
            "cn_sort",
        ],
    ),
    (
        "items",
        StaysThere,
        &[
            "booksellerid",
            "replacementpricedate",
            "datelastborrowed",
            "datelastseen",
            "stack",
            "coded_location_qualifier",
            "uri",
            "more_subfields_xml",
            "new_status",
            "exclude_from_local_holds_priority",
        ],
    ),
    ("itemtypes", ReadElsewhere, &["notforloan"]),
    (
        "itemtypes",
        StaysThere,
        &[
            "imageurl",
            "summary",
            "checkinmsg",
            "checkinmsgtype",
            "sip_media_type",
            "hideinopac",
            "searchcategory",
            "automatic_checkin",
            "checkprevcheckout",
        ],
    ),
    ("letter", OfKoha, &["name", "updated_on"]),
    ("letter", StaysThere, &["style"]),
    ("library_groups", OfKoha, &["created_on", "updated_on"]),
    ("library_groups", StaysThere, &["description"]),
    ("message_attributes", OfKoha, &["takes_days"]),
    ("messages", OfKoha, &["message_id"]),
    ("misc_files", OfKoha, &["file_type"]),
    // The history of what was returned and of the holds that ended comes only as far as the
    // reports of the Elzevir use it.
    (
        "old_issues",
        OfKoha,
        &[
            "issuer_id",
            "booking_id",
            "lastreneweddate",
            "unseen_renewals",
            "auto_renew",
            "auto_renew_error",
            "timestamp",
            "notedate",
            "noteseen",
        ],
    ),
    ("old_issues", StaysThere, &["note"]),
    (
        "old_reserves",
        OfKoha,
        &[
            "deleted_biblionumber",
            "item_group_id",
            "desk_id",
            "notificationdate",
            "reminderdate",
            "priority",
            "waitingdate",
            "expirationdate",
            "patron_expiration_date",
            "lowestpriority",
            "suspend",
            "suspend_until",
            "itemtype",
            "item_level_hold",
            "non_priority",
            "hold_group_id",
        ],
    ),
    ("old_reserves", StaysThere, &["reservenotes"]),
    ("overduerules_transport_types", OfKoha, &["id"]),
    ("patron_consent", OfKoha, &["id"]),
    // A hold that goes on was not cancelled, and Koha does not use its two dates.
    (
        "reserves",
        OfKoha,
        &[
            "deleted_biblionumber",
            "notificationdate",
            "reminderdate",
            "cancellationdate",
            "cancellation_reason",
        ],
    ),
    ("reserves", StaysThere, &["non_priority"]),
    (
        "restriction_types",
        StaysThere,
        &["is_default", "fee_limit"],
    ),
    (
        "return_claims",
        OfKoha,
        &["updated_on", "resolved_on", "resolved_by"],
    ),
    ("return_claims", StaysThere, &["created_by", "updated_by"]),
    ("serial", OfKoha, &["biblionumber"]),
    // The rows are counted whole, but for the uses in the library, which come.
    (
        "statistics",
        OfKoha,
        &[
            "value",
            "other",
            "illrequest_id",
            "itemtype",
            "location",
            "borrowernumber",
            "ccode",
            "categorycode",
            "interface",
        ],
    ),
    (
        "subscription",
        StaysThere,
        &["librarian", "status", "lastbranch"],
    ),
    ("subscriptionhistory", OfKoha, &["biblionumber"]),
    ("suggestions", OfKoha, &["date"]),
    (
        "systempreferences",
        OfKoha,
        &["options", "explanation", "type"],
    ),
    (
        "tickets",
        StaysThere,
        &["source", "status", "assignee_id", "resolver_id"],
    ),
    ("uploaded_files", OfKoha, &["dtcreated"]),
    (
        "uploaded_files",
        StaysThere,
        &["uploadcategorycode", "owner"],
    ),
    (
        "virtualshelves",
        StaysThere,
        &[
            "allow_change_from_owner",
            "allow_change_from_staff",
            "allow_change_from_permitted_staff",
        ],
    ),
    // Which branches see each server is said by the step that reads the servers.
    ("z3950servers_branches", StaysThere, &["branchcode"]),
];

/// What Koha writes by itself in a column that is not empty, zero or `NULL`: a row with it
/// says nothing of the library's.
const USUAL: &[(&str, &str, &str)] = &[
    ("account_credit_types", "can_be_added_manually", "1"),
    ("additional_fields", "marcfield_mode", "get"),
    (
        "categories",
        "blockexpiredpatronopacactions",
        "follow_syspref_BlockExpiredPatronOpacActions",
    ),
    ("borrowers", "auth_method", "password"),
    ("borrowers", "checkprevcheckout", "inherit"),
    ("categories", "can_place_ill_in_opac", "1"),
    ("categories", "checkprevcheckout", "inherit"),
    ("categories", "default_privacy", "default"),
    ("itemtypes", "checkinmsgtype", "message"),
    ("itemtypes", "checkprevcheckout", "inherit"),
    ("virtualshelves", "allow_change_from_owner", "1"),
];

/// Where `column` of `table` goes, when no step of the migration keeps it.
#[cfg(test)]
pub(super) fn fate(table: &str, column: &str) -> Option<Fate> {
    COLUMNS
        .iter()
        .find(|(name, _, columns)| *name == table && columns.contains(&column))
        .map(|(_, fate, _)| *fate)
}

/// The columns of `table` whose rows are counted.
pub(super) fn counted(table: &str) -> Option<(&'static str, &'static [&'static str])> {
    COLUMNS
        .iter()
        .find(|(name, fate, _)| *name == table && *fate == StaysThere)
        .map(|(name, _, columns)| (*name, *columns))
}

/// Whether `value` says something in `column` of `table`: not empty, not zero, and not what
/// Koha writes by itself.
pub(super) fn says_something(table: &str, column: &str, value: Option<&[u8]>) -> bool {
    let Some(value) = value.map(<[u8]>::trim_ascii) else {
        return false;
    };
    let zero = value
        .iter()
        .all(|byte| matches!(byte, b'0' | b'.' | b'-' | b':' | b' '));
    !zero
        && !USUAL.iter().any(|(of, name, usual)| {
            *of == table && *name == column && usual.as_bytes().eq_ignore_ascii_case(value)
        })
}
