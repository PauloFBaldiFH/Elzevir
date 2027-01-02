// SPDX-License-Identifier: GPL-3.0-or-later
//! Content digest of a database, to check that a parallel run equals a serial one.
//!
//! Every table is read in a fixed order (by name, then by all columns) and fed to a
//! 64-bit FNV-1a hash with each value's type and length, so `('ab', 'c')` and `('a', 'bc')`
//! differ. FNV is enough here: the digest detects accidental differences, not attacks,
//! and a stable, dependency-free function keeps digests comparable across builds.

use rusqlite::Connection;
use rusqlite::types::ValueRef;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// An audited command as the digest reads it: opening and ending an import say when, which is
/// not content (undoing-an-import.md, item 1), as the column `at` of the log is not.
const AUDITED_COMMAND: &str = "CASE WHEN kind IN ('catalog.open_import', 'catalog.close_import')
          THEN json_remove(command, '$.Catalog.Import.Open.at', '$.Catalog.Import.Close.at')
          ELSE command END";

struct Fnv(u64);

impl Fnv {
    fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
    }

    fn sized(&mut self, tag: u8, bytes: &[u8]) {
        self.bytes(&[tag]);
        self.bytes(&u64::try_from(bytes.len()).unwrap_or(u64::MAX).to_le_bytes());
        self.bytes(bytes);
    }
}

/// The digest of every table, as 16 hex digits.
pub(crate) fn database(connection: &Connection) -> Result<String, crate::StoreError> {
    let mut hash = Fnv(FNV_OFFSET);
    for table in tables(connection)? {
        // Optional authority content participates only once present, keeping historical I1 fixtures stable.
        if (table.starts_with("authority_")
            || table.starts_with("instance_contribution")
            || table.starts_with("instance_place")
            || matches!(table.as_str(), "agent_notes" | "subject_notes"))
            && !connection.query_row(
                &format!(
                    "SELECT EXISTS(SELECT 1 FROM \"{}\")",
                    table.replace('"', "\"\"")
                ),
                [],
                |row| row.get::<_, bool>(0),
            )?
        {
            continue;
        }
        hash.sized(b'T', table.as_bytes());
        // The same for what an authority record says its heading is for (authorities.md, item
        // 81): a catalog in which none says it keeps the digest it had.
        let without_uses = table == "authority_nodes"
            && !connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM authority_nodes WHERE heading_use IS NOT NULL)",
                [],
                |row| row.get::<_, bool>(0),
            )?;
        let columns: Vec<String> = column_names(connection, &table)?
            .into_iter()
            // When a command ran is not content: two runs of the same import differ in it.
            // Nor is when an Item was last seen on the shelf (catalogo/inventario.md), or
            // when its statuses last changed (circulacao/lost-items.md), or whether a branch is
            // offered to who registers on the OPAC (opac/patron-account.md, item 41), or where it
            // hears about requests (circulation/interlibrary-loan.md, item 99).
            .filter(|column| {
                !(without_uses && column == "heading_use"
                    || table == "audit_log" && column == "at"
                    || table == "branches"
                        && matches!(column.as_str(), "registration_offered" | "requests_email")
                    || table == "items"
                        && matches!(
                            column.as_str(),
                            "last_seen" | "lost_on" | "damaged_on" | "withdrawn_on"
                        ))
            })
            .collect();
        let list = columns
            .iter()
            .map(|column| {
                if table == "audit_log" && column == "command" {
                    AUDITED_COMMAND.to_owned()
                } else {
                    format!("\"{column}\"")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        // Table and column names come from our own schema, never from input; quoting
        // them is all an identifier needs (parameters cannot name tables).
        let sql = format!("SELECT {list} FROM \"{table}\" ORDER BY {list}");
        let mut statement = connection.prepare(&sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            for column in 0..columns.len() {
                value(&mut hash, row.get_ref(column)?);
            }
        }
    }
    Ok(format!("{:016x}", hash.0))
}

fn tables(connection: &Connection) -> Result<Vec<String>, rusqlite::Error> {
    let mut statement = connection.prepare(
        // The team's saved lists, notice board, news and pages, the library's appearance, the patrons, their restrictions, accounts, holds and notices, the circulation rules,
        // the calendars, the loans and the transfers are not catalog content: a new table of theirs must not move the digest of an import.
        // The OAI-PMH datestamps follow the clock, not the records; the Koha keys are patrons'.
        // Report definitions, revisions and branch grants, staff profiles, and each account's own navigation, are staff configuration.
        // Covers are pictures kept beside the records, which no import brings.
        // The serial frequencies and numbering patterns are the library's settings, and its
        // subscriptions and their issues are the library's own work, which no import brings.
        // Purchase suggestions are readers' requests, and currencies, vendors and donors are the
        // library's acquisitions settings.
        // Lists of Instances are the library's and its readers' own choices.
        // Sheets, printer adjustments, label designs and batches are the library's printing
        // settings.
        // The catalog settings and the branches' barcode prefixes say how the library numbers
        // its barcodes; the prefixes the Koha switch fills must not move an import's digest.
        // What the bin keeps is the library's own history, which no import brings.
        // The availability and suggestion notes are working tables, empty once each command
        // commits.
        // The pairs marked "Not the same" are a cataloger's decisions about the list of
        // likely duplicates, not catalog data.
        // The search-only terms of authorities are the library's own words for its readers,
        // and the identifiers it gave or took away are its corrections of what came.
        // The control numbers, host keys, host links and link keys only index the statements, which the
        // digest already covers.
        // The capture confirmations record a reviewer's decisions, and the capture scope is a
        // random per-database value, so either would make two equal imports differ.
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT GLOB 'repo_*' AND name NOT GLOB 'patron_field*' AND name NOT GLOB 'patron_names*'
           AND name NOT IN ('report_definitions', 'report_revisions', 'report_favorites', 'report_categories', 'report_shares', 'report_destinations', 'report_account_mail', 'report_recipients', 'report_sent_empty', 'report_deliveries', 'report_schedules', 'report_scheduled_results', 'report_addresses', 'report_keys', 'report_answers', 'report_pins', 'report_results', 'report_result_lines', 'report_result_patrons', 'report_groups', 'report_branch_grants', 'staff_profiles', 'staff_profile_permissions', 'staff_profile_members', 'disabled_staff', 'emergency_staff', 'sign_in_providers', 'staff_sign_in_providers', 'patron_sign_in_providers', 'patron_sign_in_links', 'staff_sign_in_links', 'staff_link_invitations', 'staff_second_factors', 'staff_recovery_codes', 'profiles_with_second_factor', 'system_accounts', 'system_keys', 'system_calls', 'system_call_patrons', 'system_requests', 'submissions', 'submission_files', 'submission_decisions', 'staff_reach', 'staff_reach_branches', 'staff_navigation', 'staff_pins', 'staff_hub_order', 'staff_preferences', 'staff_list_views', 'staff_list_hidden_columns', 'saved_lists', 'saved_list_families', 'saved_searches', 'change_templates', 'patrons', 'staff_search_combinations',
                            'patron_categories', 'patron_origins', 'circulation_rules', 'circulation_exceptions',
                            'calendar_weekly', 'calendar_annual', 'calendar_dates', 'opening_hours',
                            'loans', 'offline_files', 'offline_lines', 'returned_loans', 'item_last_borrowers', 'loan_renewals', 'desk_exceptions', 'opac_sign_ins', 'local_uses', 'movement_receipts', 'transfers', 'transfer_limits', 'policy_loss_charges', 'desk_status_rules', 'statuses_without_holds', 'statuses_read_here', 'shelf_rules', 'items_in_passing', 'items_without_renewal',
                            'patron_restrictions', 'patron_messages', 'patron_batch_rows', 'restriction_types', 'account_lines', 'account_offsets', 'receipt_series', 'courses', 'course_offerings', 'course_instructors', 'course_item_rules', 'item_temporary_places', 'course_entries', 'partner_libraries', 'partner_systems', 'interlibrary_messages', 'interlibrary_requests', 'article_copies', 'koha_article_copy_keys', 'interlibrary_arrivals', 'interlibrary_sendings', 'interlibrary_asks', 'interlibrary_comments', 'interlibrary_batches', 'interlibrary_terms', 'interlibrary_charges', 'patron_payment_methods', 'cash_registers', 'cash_sessions', 'cash_counts', 'cash_movements', 'cash_session_lines',
                            'holds', 'hold_requests', 'hold_request_exclusions', 'ended_holds', 'booking_policies', 'booking_items', 'bookings', 'ended_bookings', 'overdue_notice_rules',
                            'notices', 'notice_items', 'notice_suggestions', 'notice_serial_issues', 'notice_cancelled_holds', 'notice_payments', 'notice_payment_lines', 'notice_placed_holds', 'notice_loan_notes', 'notice_requests', 'notice_bookings', 'notice_works', 'koha_booking_keys', 'loan_notes', 'daily_runs', 'task_runs', 'write_refusals', 'release_photographs', 'release_entries', 'staff_changes_seen',
                            'hold_notice_preferences', 'due_notice_preferences', 'notice_texts', 'notice_short_texts',
                            'notice_text_translations', 'notice_short_text_translations',
                            'telegram_links', 'telegram_offset', 'patron_relationships', 'patron_guarantors',
                            'patron_password_recovery', 'patron_registration_requests', 'patron_former_cards', 'patron_detail_requests', 'patron_erasure_requests', 'patron_policy_answers', 'patron_search_keepers', 'patron_searches',
                            'board_notes', 'contents', 'content_images', 'content_versions', 'content_translations', 'missed_searches', 'missed_search_noise', 'record_reports', 'page_problems', 'appearance', 'library_style', 'library_style_versions', 'page_former_slugs',
                            'item_status_names', 'return_claims', 'patron_discharges', 'hold_cancellation_reasons', 'hold_cancellation_requests',
                            'instance_datestamps', 'sip_terminals', 'self_service_stations', 'edi_connections', 'edi_own_codes', 'edi_files', 'edi_messages', 'edi_orders', 'order_line_vendor_says', 'order_line_vendor_refs', 'edi_outcomes', 'edi_faults', 'edi_servers', 'edi_order_rules', 'home_delivery_profiles', 'home_delivery_helpers', 'home_delivery_visits', 'home_delivery_visit_helpers', 'sale_articles', 'sale_article_branches', 'sales', 'sale_lines', 'rotations', 'rotation_stages', 'rotation_items', 'item_limits', 'self_service_acts', 'self_service_several', 'sip_terminal_entry', 'sip_sort_rules', 'oai_sets', 'module_settings', 'oai_set_records', 'oai_sets_read', 'harvest_sources', 'harvest_runs', 'harvest_records', 'koha_keys', 'koha_external_id_type', 'covers', 'cover_lookups', 'cover_links', 'cover_searches',
                            'capture_confirmations', 'capture_institution', 'capture_settings', 'ai_center', 'ai_own_keys',
                            'source_servers', 'source_server_fields', 'source_server_logins', 'source_server_own_network', 'source_server_marks', 'source_server_entry', 'source_server_health', 'source_server_days', 'server_discovery', 'discovered_servers', 'lone_work_changes',
                            'serial_frequencies', 'serial_patterns', 'serial_pattern_counters',
                            'subscriptions', 'subscription_renewals', 'subscription_batch_rows', 'subscription_irregular', 'serial_issues', 'subscription_history',
                            'suggestions', 'suggestion_mails', 'registration_mails', 'technical_settings', 'library_profile_applications', 'suggestion_reasons', 'hold_designations', 'hold_pull_order', 'branch_desks', 'branch_groups', 'branch_group_members', 'items_not_found', 'missing_pieces', 'kit_items', 'shipments', 'shipment_items', 'designation_changes', 'availability_changes', 'opac_item_rules', 'opac_settings', 'opac_exempt_categories', 'opac_copy_changes', 'opac_record_changes', 'suggestion_changes', 'branch_notice_texts', 'branch_notice_short_texts',
                            'authority_distinct', 'agent_search_terms', 'subject_search_terms', 'agent_own_identifiers', 'subject_own_identifiers', 'authority_withdrawn_identifiers', 'currencies', 'koha_currencies', 'vendors', 'vendor_contacts', 'subscription_vendors', 'vendor_purchasing', 'vendor_payment_methods', 'vendor_other_names', 'vendor_contact_acquisitions', 'payment_methods', 'vendor_contracts', 'online_agreements', 'online_agreement_periods', 'online_agreement_terms', 'online_agreement_people', 'online_agreement_relations', 'online_platforms', 'online_packages', 'online_package_agreements', 'online_titles', 'online_title_lists', 'online_title_rows', 'online_package_audiences', 'online_shown_packages', 'online_package_categories', 'online_package_branches', 'online_open_instances', 'online_usage_titles', 'online_usage_loads', 'online_usage_months', 'online_usage', 'online_package_payments', 'baskets', 'basket_users', 'order_lines', 'order_line_suggestions', 'order_line_items', 'basket_order_mails', 'order_cancel_reasons', 'order_sheet_models', 'purchase_files', 'purchase_fields', 'purchase_field_options', 'purchase_field_values', 'order_line_cancellations', 'basket_groups', 'basket_group_baskets', 'order_line_transfers', 'order_line_claims', 'invoices', 'invoice_adjustments', 'adjustment_reasons', 'order_line_receipts', 'order_line_subscriptions', 'vendor_changes', 'order_line_changes', 'invoice_changes', 'order_line_branches',
                            'quality_rules', 'quality_settings', 'quality_misses', 'instances_to_catalog', 'record_defaults', 'form_templates', 'form_template_uses', 'form_template_sections', 'form_template_fields', 'instance_form_templates', 'value_lists', 'value_list_values', 'patron_field_categories', 'patron_templates', 'patron_template_sections', 'patron_template_fields', 'order_arrivals', 'donors', 'gift_entries', 'gift_titles', 'item_sources',
                            'record_lists', 'record_list_entries', 'record_list_sharees',
                            'record_list_invitations',
                            'print_sheets', 'printer_adjustments', 'label_designs',
                            'author_table_versions', 'author_table_events',
                            'branches_not_public', 'branches_without_pickup', 'inventory_sessions', 'inventory_readings', 'label_batches', 'label_batch_entries', 'label_print_defaults', 'print_images', 'catalog_settings', 'call_number_profiles', 'circulation_settings', 'opac_account_settings', 'staff_settings', 'desk_exception_reasons', 'branch_barcode_prefixes', 'branch_work_networks', 'branch_new_item_places', 'card_designs', 'card_printed_fields', 'card_batches', 'card_batch_entries', 'card_print_defaults',
                            'budgets', 'funds', 'fund_users', 'suggestion_costs',
                            'control_numbers', 'host_keys', 'instance_hosts',
                            'part_keys', 'instance_parts', 'work_link_keys', 'instance_link_keys', 'import_catalog_cursors', 'recipe_confirmations', 'recipe_confirmation_changes', 'import_activities', 'import_source_rows', 'deleted_items',
                            'deleted_instances', 'deleted_works', 'deleted_hubs', 'deleted_instance_files', 'operation_batches', 'record_batches', 'record_batch_rows', 'import_batches', 'import_batch_rows', 'import_batch_made', 'call_batches', 'call_batch_rows', 'kept_call_numbers', 'spine_labels', 'record_merges', 'records_apart', 'authority_merge_undo', 'authority_merge_works', 'authority_merge_instances', 'last_renamings', 'last_saves', 'serial_alerts', 'routing_lists', 'routing_list_patrons')
         ORDER BY name",
    )?;
    statement
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()
}

fn column_names(connection: &Connection, table: &str) -> Result<Vec<String>, rusqlite::Error> {
    let mut statement =
        connection.prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")?;
    statement
        .query_map([table], |row| row.get(0))?
        .collect::<Result<_, _>>()
}

fn value(hash: &mut Fnv, value: ValueRef<'_>) {
    match value {
        ValueRef::Null => hash.bytes(b"N"),
        ValueRef::Integer(number) => {
            hash.bytes(b"I");
            hash.bytes(&number.to_le_bytes());
        }
        ValueRef::Real(number) => {
            hash.bytes(b"R");
            hash.bytes(&number.to_bits().to_le_bytes());
        }
        ValueRef::Text(text) => hash.sized(b'S', text),
        ValueRef::Blob(blob) => hash.sized(b'B', blob),
    }
}
