// SPDX-License-Identifier: GPL-3.0-or-later
//! Snapshot artifacts never open another writer on the active database.

use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig, inspect_snapshot};

#[test]
fn online_snapshot_is_consistent_and_never_replaces_existing_files() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("live.db");
    let store = ElzevirStore::open(&source, &StoreConfig::default(), ElzevirHandler).unwrap();
    let image = root.path().join("snapshot.db");
    let report = store.readers().snapshot(&image).unwrap();
    assert!(report.schema_version > 0);
    assert_eq!(
        inspect_snapshot(&image).unwrap().schema_version,
        report.schema_version
    );
    let bytes = std::fs::read(&image).unwrap();
    assert!(store.readers().snapshot(&image).is_err());
    assert_eq!(std::fs::read(&image).unwrap(), bytes);
    assert!(store.readers().snapshot(&source).is_err());
    assert!(!image.with_extension("db-wal").exists());
    store.shutdown().unwrap();
}

#[test]
fn verification_refuses_foreign_images_without_modifying_them() {
    let root = tempfile::tempdir().unwrap();
    let image = root.path().join("foreign.db");
    std::fs::write(&image, "user content").unwrap();
    assert!(inspect_snapshot(&image).is_err());
    assert_eq!(std::fs::read_to_string(&image).unwrap(), "user content");
}

#[test]
fn interrupted_snapshot_leaves_no_image_and_the_live_pool_remains_usable() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("live.db");
    let store = ElzevirStore::open(&source, &StoreConfig::default(), ElzevirHandler).unwrap();
    let image = root.path().join("cancelled.db");
    assert!(
        store
            .readers()
            .snapshot_controlled(&image, std::sync::Arc::new(|| true))
            .is_err()
    );
    assert!(!image.exists());
    store
        .readers()
        .snapshot(&root.path().join("valid.db"))
        .unwrap();
    store.shutdown().unwrap();
}

#[test]
fn a_copy_ends_however_much_is_recorded_while_it_is_made() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("live.db");
    let store = ElzevirStore::open(&source, &StoreConfig::default(), ElzevirHandler).unwrap();
    let desk = rusqlite::Connection::open(&source).unwrap();
    desk.execute_batch("CREATE TABLE fixture (n INTEGER)")
        .unwrap();
    let desk = std::sync::Mutex::new(desk);
    let recorded = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = std::sync::Arc::clone(&recorded);
    // Asked before each piece of the copy: something is recorded between any two of them.
    let busy_desk = move || {
        let desk = desk.lock().unwrap();
        desk.execute("INSERT INTO fixture VALUES (1)", []).unwrap();
        count.fetch_add(1, std::sync::atomic::Ordering::Relaxed) > 5_000
    };
    let image = root.path().join("snapshot.db");
    store
        .readers()
        .snapshot_controlled(&image, std::sync::Arc::new(busy_desk))
        .unwrap();
    assert!(recorded.load(std::sync::atomic::Ordering::Relaxed) > 3);
    let copy = rusqlite::Connection::open(image).unwrap();
    let copied: i64 = copy
        .query_row("SELECT COUNT(*) FROM fixture", [], |row| row.get(0))
        .unwrap();
    assert!(
        copied <= 2,
        "the copy is of the moment it started: {copied}"
    );
    store.shutdown().unwrap();
}

#[test]
fn online_snapshot_reads_committed_data_during_a_wal_write() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("live.db");
    let store = ElzevirStore::open(&source, &StoreConfig::default(), ElzevirHandler).unwrap();
    let mut writer = rusqlite::Connection::open(source).unwrap();
    assert_eq!(
        writer
            .query_row("PRAGMA journal_mode", [], |row| row.get::<_, String>(0))
            .unwrap(),
        "wal"
    );
    writer
        .execute_batch("CREATE TABLE fixture(n INTEGER); INSERT INTO fixture VALUES(1)")
        .unwrap();
    let tx = writer.transaction().unwrap();
    tx.execute("UPDATE fixture SET n=2", []).unwrap();
    let image = root.path().join("snapshot.db");
    store.readers().snapshot(&image).unwrap();
    tx.commit().unwrap();
    let copy = rusqlite::Connection::open(image).unwrap();
    assert_eq!(
        copy.query_row("SELECT n FROM fixture", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        writer
            .query_row("SELECT n FROM fixture", [], |row| row.get::<_, i64>(0))
            .unwrap(),
        2
    );
    store.shutdown().unwrap();
}

#[test]
fn inventory_report_migration_and_snapshot_keep_private_revisions() {
    use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
    use elzevir_app::reports::{ReportReader, studio::Draft};
    use elzevir_app::staff::Permission;

    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("library.db");
    let open = |p: &std::path::Path| {
        ElzevirStore::open(p, &StoreConfig::default(), ElzevirHandler).unwrap()
    };
    let store = open(&path);
    let WriteOutput::StaffCreated(owner) = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "synthetic".into(),
            password_hash: "unused-test-hash".into(),
            permissions: [Permission::StaffInterface, Permission::ReportStudio].into(),
        }))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("expected owner")
    };
    let fixed = store.collection().unwrap();
    store.shutdown().unwrap();
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch(
            "DROP TABLE subscription_batch_rows; DROP TABLE record_defaults; DROP TABLE instances_to_catalog; DROP TABLE quality_misses; DROP TABLE quality_rules; DROP TABLE quality_settings; DROP TRIGGER opac_rules_item_changed; DROP TRIGGER opac_rules_item_added; DROP TRIGGER opac_rules_item_moved; DROP TRIGGER opac_rules_item_removed; DROP TRIGGER opac_rules_item_removing; DROP TRIGGER opac_rules_deposit_changed; DROP TRIGGER opac_rules_branch_removed; DROP TRIGGER opac_rules_sublocation_removed; DROP TRIGGER opac_rules_collection_removed; DROP TRIGGER opac_rules_policy_removed; DROP VIEW opac_hidden_instances; DROP TABLE module_settings; DROP VIEW opac_hidden_items; DROP TABLE opac_copy_changes; DROP TABLE opac_record_changes; DROP TABLE opac_settings; DROP TABLE opac_exempt_categories; DROP TABLE opac_item_rules; DROP TABLE disabled_staff; DROP TABLE staff_profile_members; DROP TABLE staff_profile_permissions;
             DROP TABLE staff_profiles; DROP TABLE transfer_limits;
             DROP TABLE local_uses;
             DROP INDEX ended_holds_by_patron;
             DROP TABLE hold_cancellation_reasons;
             ALTER TABLE ended_holds DROP COLUMN cancellation_reason;
             ALTER TABLE account_lines DROP COLUMN note;
             ALTER TABLE notice_items DROP COLUMN renewal;
             ALTER TABLE loans DROP COLUMN auto_renew;
             ALTER TABLE loans DROP COLUMN auto_renew_result;
             ALTER TABLE patrons DROP COLUMN auto_renew;
             ALTER TABLE patrons DROP COLUMN guarantor_sees_checkouts;
             DROP TABLE capture_confirmations; DROP TABLE capture_institution; ALTER TABLE patrons DROP COLUMN guarantor_sees_fines;
             ALTER TABLE patron_categories DROP COLUMN guarantees_limit;
             ALTER TABLE patron_categories DROP COLUMN family_limit;
             DROP TABLE patron_guarantors; DROP TABLE patron_relationships;
             ALTER TABLE patron_categories DROP COLUMN guarantee;
             ALTER TABLE patron_categories DROP COLUMN may_guarantee;
             DROP TABLE telegram_offset; DROP TABLE telegram_links; DROP TABLE patron_password_recovery;
             DROP TABLE patron_registration_requests; DROP TABLE patron_former_cards; DROP TABLE patron_detail_requests; DROP TABLE patron_erasure_requests; DROP TABLE patron_policy_answers; DROP TRIGGER authority_index_edition_moved; DROP VIEW authority_uses; DROP TABLE instance_contribution_identifiers; DROP TABLE instance_contributions; DROP TRIGGER authority_index_edition_place_moved; DROP VIEW subject_uses; DROP TABLE instance_place_identifiers; DROP TABLE instance_places;
             DROP TRIGGER authority_index_agent_added; DROP TRIGGER authority_index_agent_renamed; DROP TRIGGER authority_index_agent_removed; DROP TRIGGER authority_index_subject_added; DROP TRIGGER authority_index_subject_renamed; DROP TRIGGER authority_index_subject_removed; DROP TRIGGER authority_index_agent_variant_added; DROP TRIGGER authority_index_agent_variant_changed; DROP TRIGGER authority_index_agent_variant_removed; DROP TRIGGER authority_index_subject_variant_added; DROP TRIGGER authority_index_subject_variant_changed; DROP TRIGGER authority_index_subject_variant_removed; DROP TRIGGER authority_index_record_variant_added; DROP TRIGGER authority_index_record_variant_changed; DROP TRIGGER authority_index_record_variant_removed; DROP TRIGGER authority_index_record_moved; DROP TRIGGER authority_index_contribution_added; DROP TRIGGER authority_index_contribution_changed; DROP TRIGGER authority_index_contribution_removed; DROP TRIGGER authority_index_work_subject_added; DROP TRIGGER authority_index_work_subject_changed; DROP TRIGGER authority_index_work_subject_removed; DROP TABLE authority_changes; DROP TABLE authority_distinct; DROP TABLE authority_merges; DROP TABLE subject_variants; DROP TABLE agent_variants;
             DROP INDEX subjects_identity; ALTER TABLE subjects DROP COLUMN uncontrolled;
             CREATE UNIQUE INDEX subjects_identity ON subjects(kind,heading,coalesce(thesaurus,0),subdivisions,identity);
             DROP TRIGGER kit_item_added; DROP TRIGGER kit_item_removed; DROP TRIGGER availability_loan_added; DROP TRIGGER availability_loan_removed; DROP TRIGGER availability_status_changed; DROP TRIGGER availability_item_moved; DROP TRIGGER availability_hold_added; DROP TRIGGER availability_hold_changed; DROP TRIGGER availability_hold_removed; DROP TRIGGER availability_transfer_added; DROP TRIGGER availability_transfer_changed; DROP TRIGGER availability_transfer_removed; DROP TRIGGER availability_branch_changed; DROP TRIGGER sending_added; DROP TRIGGER sending_changed; DROP TABLE suggestion_costs; DROP TABLE instance_parts; DROP TABLE part_keys; DROP TABLE instance_hosts; DROP TABLE host_keys; DROP TABLE control_numbers; DROP TABLE fund_users; DROP TABLE funds; DROP TABLE budgets; DROP TABLE koha_currencies; DROP TABLE currencies; DROP TABLE saved_searches; DROP TABLE notice_suggestions; DROP TABLE availability_changes; DROP TABLE suggestion_reasons; DROP TABLE suggestions;
             DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE print_sheets; DROP TABLE printer_adjustments; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees; DROP TABLE record_list_entries; DROP TABLE record_lists; DROP TABLE purchase_field_values; DROP TABLE purchase_field_options; DROP TABLE purchase_fields; DROP TABLE purchase_files; DROP TABLE order_line_subscriptions; DROP TABLE order_line_receipts; DROP TABLE basket_group_baskets; DROP TABLE basket_groups; DROP TABLE order_line_transfers; DROP TABLE order_line_items; DROP TABLE order_line_suggestions; DROP TABLE order_lines; DROP TABLE basket_users; DROP TABLE baskets; DROP TABLE vendor_contracts; DROP TABLE payment_methods; DROP TABLE vendor_contact_acquisitions; DROP TABLE vendor_other_names; DROP TABLE vendor_payment_methods; DROP TABLE vendor_purchasing; DROP TABLE subscription_vendors; DROP TABLE vendor_contacts; DROP TABLE vendors; DROP TABLE serial_items; DROP TABLE subscription_policies; DROP TABLE subscription_history; DROP TABLE serial_issues; DROP TABLE subscription_irregular; DROP TABLE subscriptions;
             DROP TABLE serial_pattern_counters; DROP TABLE serial_patterns; DROP TABLE serial_frequencies;
             DROP TABLE cover_searches; DROP TABLE cover_links; DROP TABLE cover_lookups; DROP TABLE covers; DROP TABLE appearance; DROP TABLE content_images;
             DROP TABLE import_source_rows; DROP TABLE import_activities; DROP TABLE import_catalog_cursors; DROP TABLE content_versions; DROP TABLE page_former_slugs; DROP TABLE contents;
             DROP TABLE notice_short_texts;
             ALTER TABLE patrons DROP COLUMN mobile_number;
             DROP TABLE due_notice_preferences; DROP TABLE movement_receipts;
             DROP INDEX returned_loans_by_item;
             ALTER TABLE returned_loans DROP COLUMN renewed_at;
             DROP INDEX returned_loans_by_local_day;
             DROP TABLE author_table_events; DROP TABLE author_table_versions;
             DROP TRIGGER koha_active_hold_ended; DROP TABLE report_shares; DROP TABLE report_categories; DROP TABLE report_favorites; DROP TABLE report_branch_grants; DROP TABLE report_revisions; DROP TABLE report_definitions; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors; PRAGMA user_version=76",
        )
        .unwrap();
    }
    let store = open(&path);
    assert_eq!(store.collection().unwrap(), fixed);
    let mut draft = Draft {
        id: 0,
        revision: 0,
        name: "Inventory".into(),
        mode: "blocks".into(),
        body: r#"{"version":1,"columns":["item_id"],"filter":null}"#.into(),
    };
    let id = store.save_draft(owner, draft.clone()).unwrap();
    draft.id = id;
    draft.revision = 1;
    draft.name = "Inventory v2".into();
    store.save_draft(owner, draft.clone()).unwrap();
    assert!(store.save_draft(owner, draft).is_err());
    let snapshot = root.path().join("copy.db");
    store.readers().snapshot(&snapshot).unwrap();
    store.shutdown().unwrap();
    let restored = open(&snapshot);
    let reopened = restored.draft(owner, id, false).unwrap().unwrap();
    assert_eq!(
        (reopened.name.as_str(), reopened.revision),
        ("Inventory v2", 2)
    );
    let revs = restored
        .readers()
        .read(|db| {
            db.query_row(
                "SELECT count(*) FROM report_revisions WHERE report_id=?1",
                [id],
                |r| r.get::<_, i64>(0),
            )
        })
        .unwrap();
    assert_eq!(revs, 2);
}
