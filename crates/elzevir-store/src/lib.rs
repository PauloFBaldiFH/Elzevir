// SPDX-License-Identifier: GPL-3.0-or-later
//! SQLite storage: the single writer thread, the read pool, audit log and effect outbox.
//!
//! One [`Store`] serves one institution's database (docs/architecture/04-decisions.md, §4).
//!
//! - **Writes** go through one dedicated thread that owns the only writable connection.
//!   Callers submit typed commands ([`CommandHandler::Command`]) to a bounded queue and get
//!   the outcome back on a reply channel (docs/architecture/05-implementation-decisions.md,
//!   §1). The writer groups queued commands into one transaction, gives each command its own
//!   savepoint, records it in `audit_log`, and replies only after the commit.
//! - **Reads** use a small pool of read-only connections; WAL lets them run while the writer
//!   commits.
//! - **Effects** that must happen after a commit (reindexing, notices) are written to
//!   `effect_outbox` inside the same transaction as the change that causes them.

mod account_closing;
mod account_messages;
mod account_reductions;
mod accounts;
mod appearance;
mod audit_entities;
mod author_facts;
pub mod author_tables;
mod authorities;
mod authority_export;
mod authority_impact;
mod authority_import;
mod authority_in_work;
mod authority_index;
mod authority_linking;
mod authority_merge;
mod authority_notes;
mod authority_own_identifiers;
mod authority_own_relations;
mod authority_page;
mod authority_records_aside;
mod authority_relatives;
mod authority_same_name;
mod authority_search_terms;
mod authority_unlink;
mod authority_unmerge;
mod authority_unrecorded;
mod authority_unused;
mod authority_works;
mod automatic_barcodes;
mod availability;
mod card_batch_reads;
mod card_batches;
mod card_designs;
mod card_print_reads;
mod catalog_settings;
mod cataloging_rules;
mod change_templates;
mod circulation_settings;
mod deleted_data;
mod desk_exceptions;
mod desk_statuses;
mod joint_catalog;
mod kept_numbers;
mod kept_searches;
mod koha_authorities;
pub use joint_catalog::{
    catalog_cursor, review_catalog_page, review_joint_catalog, review_joint_catalog_member,
    review_joint_catalog_selection,
};
mod merged_guarantors;
mod merged_holds;
mod purchase_overview;
#[cfg(any(test, feature = "ready-database"))]
mod ready_database;
mod recipe_catalog;
pub use recipe_catalog::{RecipeReviewer, review_recipe_page};
mod recipe_confirm;
pub use recipe_confirm::{recipe_changes, recipe_confirmation};
mod recipe_patrons;
pub use recipe_patrons::{recipe_patron_access, recipe_patron_cursor, review_recipe_patron_page};
mod age_moves;
mod ai_center;
mod ai_settings;
mod authority_matching;
mod authority_occurrences;
mod backup;
mod basket_groups;
mod baskets;
mod batch;
mod biblivre;
mod block_deletion;
mod board;
mod bookings;
mod branch_desks;
mod branch_groups;
mod branch_notice_texts;
mod branch_work;
mod budget_line_move;
mod budgets;
mod cached;
mod calendar;
mod capture_confirmation;
mod capture_lookup;
mod capture_usage;
mod cash;
mod catalog;
mod catalog_columns;
mod category_ages;
mod circulation_columns;
mod circulation_rules;
mod codes;
mod config;
mod content_images;
mod content_translations;
mod content_versions;
mod contents;
mod cords;
mod course_rules;
mod courses;
mod cover_lookups;
mod cover_searches;
mod covers;
mod currencies;
mod desk_day;
mod desk_notices;
mod desk_records;
mod digest;
mod discharges;
mod donors;
mod due_notices;
mod due_preview;
mod edi;
mod editing;
mod edition_contributions;
mod edition_places;
mod editor;
mod effects;
mod elsewhere;
mod elzevir;
mod enrolment_fees;
mod enrolments_ending;
mod expiry_notices;
mod full_text;
mod funds;
mod gifts;
mod guarantors;
mod koha_contents;
mod koha_covers;
mod koha_serials;
mod koha_serials_verify;
mod koha_subscriptions;
mod koha_suggestions;
mod order_arrivals;
mod order_cancellations;
mod order_duplicates;
mod order_line_branches;
mod order_line_funds;
mod order_line_index;
mod order_line_items;
mod order_line_subscriptions;
mod order_line_suggestions;
mod order_lines;
mod order_receipt_undo;
mod order_receipts;
mod order_relations;
mod order_sheets;
mod order_transfers;
mod outside_ages;
mod own_ai_key;
pub use elzevir::{can_review_mixed_import, cli_mixed_import_access, cli_operator_standing};
pub use import_past::{StagedImport, cli_import_of_file, cli_staged_import};
pub use source_servers::source_servers_at;
pub use staff_profiles::Standing;
mod error;
mod export;
mod expression;
mod form_templates;
mod harvest_authorities;
mod harvest_items;
mod harvest_sources;
mod history;
mod hold_cancellation_notice;
mod hold_cancellation_requests;
mod hold_channel;
mod hold_designations;
mod hold_fees;
mod hold_history;
mod hold_pickup;
mod hold_placed_notices;
mod hold_queue;
mod hold_reasons;
mod hold_reminders;
mod hold_requests;
mod hold_requests_follow;
mod hold_slip;
mod hold_suspension;
mod hold_volumes;
mod holds;
mod holds_to_pull;
mod home_delivery;
mod host_editing;
mod host_links;
mod host_view;
mod hub_series;
mod import;
mod instance_deletion;
mod instance_move;
mod interlibrary;
mod inventory;
mod invoice_adjustments;
mod invoice_costs;
mod invoice_index;
mod invoice_lines;
mod invoices;
mod item_deletion;
mod item_list;
mod item_move;
mod item_origin;
mod item_status;
mod items;
mod items_apart;
mod items_found;
mod items_not_found;
mod kit_pieces;
mod koha_accounts;
mod koha_addresses;
mod koha_attributes;
mod koha_auto_renewals;
mod koha_baskets;
mod koha_bookings;
mod koha_budgets;
mod koha_calendar;
mod koha_card_batches;
mod koha_cash;
mod koha_circulation;
mod koha_ended_holds;
mod koha_guarantors;
mod koha_history;
mod koha_home_delivery;
mod koha_invoices;
mod koha_kits;
mod koha_label_batches;
mod koha_lists;
mod koha_local_uses;
mod koha_migration;
mod koha_order_claims;
mod koha_order_lines;
mod koha_parity;
mod koha_print_settings;
mod koha_recalls;
mod koha_receipts;
mod koha_return_claims;
mod koha_rotations;
mod koha_rules;
mod koha_sales;
mod koha_staff;
mod koha_statuses;
mod koha_switch_report;
mod koha_transfers;
mod koha_types;
mod koha_vendors;
mod koha_verify;
mod koha_volumes;
mod label_batch_reads;
mod label_batches;
mod label_designs;
mod label_reading;
mod last_borrowers;
mod late_orders;
mod left_unread;
mod library_profiles;
mod library_style;
mod linking_entries;
mod links;
mod listing;
mod loan_branch;
mod loan_counts;
mod loan_desk;
mod loan_notes;
mod loan_renewals;
mod loan_simulator;
mod loans;
mod local_subjects;
mod lone_works;
mod long_overdue;
mod loss_charges;
mod loss_settled;
mod lost_credits;
mod lost_found;
mod manual_restrictions;
mod matching;
mod missed_searches;
mod module_settings;
mod movement_import;
mod names;
mod native_items;
mod next_id;
mod next_shelf;
mod notice_center;
mod notice_destinations;
mod notice_languages;
mod notice_retention;
mod notices;
mod oai;
mod oai_sets;
mod offline;
mod on_the_way;
mod online_collection;
mod opac_rules;
mod overdue_fines;
mod overdue_reports;
mod page_index;
mod password_recovery;
mod patron_activity;
mod patron_batches;
mod patron_deletion;
mod patron_desk;
mod patron_details;
mod patron_ended_holds;
mod patron_enrolment;
mod patron_erasure;
mod patron_export;
mod patron_fields;
mod patron_import;
mod patron_merge;
mod patron_messages;
mod patron_payment_methods;
mod patron_sheet;
mod patron_sight;
mod patron_sign_in;
mod print_defaults;
mod print_images;
mod print_settings;
mod purchase_fields;
mod purchase_files;
mod purchase_suggestions;
mod quality_rules;
mod registration_mails;
mod role_said;
mod rotations;
mod sales;
mod second_factor;
mod self_registration;
mod self_renewal;
mod self_service;
mod sent_once;
mod serial_issues;
mod serial_item_making;
mod serial_settings;
mod server_discovery;
mod shelf_inventory;
mod sign_in_providers;
mod sip_terminals;
mod sort_bins;
mod source_servers;
mod suggestion_costs;
mod suggestion_decisions;
mod suggestion_holds;
mod suggestion_index;
mod suggestion_mails;
mod suggestion_record;
mod suggestion_worklist;
mod telegram;
pub use authority_import::review_authorities;
pub use movement_import::review_movements;
mod patron_privacy;
mod patron_reading_history;
pub use patron_import::review_patrons;
mod call_batches;
mod call_batches_read;
mod clock_hold;
mod import_past;
mod import_register;
mod import_shared;
mod import_undo;
mod no_renewal;
mod page_problems;
mod patron_links;
mod patron_list_privacy;
mod patron_lists;
mod patron_loan_log;
mod patron_retention;
mod patron_template;
mod patrons;
mod pending;
mod places;
mod policy;
mod policy_answers;
mod policy_exceptions;
mod popular;
mod postponed_dues;
mod preview;
mod read_marks;
mod readers;
mod recalls;
mod receipt_numbers;
mod receipts;
mod record_batches;
mod record_batches_read;
mod record_batches_undo;
mod record_bin;
mod record_defaults;
mod record_duplicates;
mod record_lists;
mod record_merge;
mod record_reports;
mod record_use;
mod registries;
mod rejected_names;
mod renewal_rehearsal;
mod renewals;
mod rental_fees;
mod reports;
pub mod repository;
mod restrictions;
mod return_claims;
mod returns;
mod routing_holds;
mod routing_list_privacy;
mod routing_lists;
mod saved_lists;
mod saved_searches;
mod schema;
mod self_check;
mod serial_alert_queue;
mod serial_alerts;
mod shelf;
mod shelf_pickup;
mod shelf_rules;
mod shipments;
mod situation;
mod spine_labels;
mod staff_accounts;
mod staff_api_reads;
mod staff_delegation;
mod staff_links;
mod staff_navigation;
mod staff_preferences;
mod staff_profiles;
mod staff_set_passwords;
mod starting_rules;
mod statements;
mod submissions;
mod subscription_batches;
mod subscription_history;
mod subscription_plans;
mod subscription_reads;
mod subscription_renewal;
mod subscriptions;
mod suggestions;
mod summary_holdings_import;
mod system_accounts;
mod system_health;
mod system_requests;
mod task_runs;
mod temporary_places;
mod title_order;
mod titles_to_catalog;
mod trail;
mod transfers;
mod undo_checkout;
mod unread_loans;
mod value_lists;
mod vendor_contracts;
mod vendor_index;
mod vendors;
mod versioned;
mod waiting_holds;
mod what_changed;
mod window;
mod work_move;
mod worklist;
mod write_refusals;
mod writer;

pub use backup::{
    SnapshotInfo, inspect_snapshot, inspect_snapshot_controlled, last_recorded, snapshot_offline,
    supported_schema_version,
};
pub use config::StoreConfig;
pub use elzevir::{ElzevirHandler, ElzevirStore, inspect_offline_administrator};
pub use error::{CommandFailed, HasCause, StoreError, SubmitError};
pub use harvest_authorities::AuthoritiesKept;
pub use import::{NumberedImport, PendingAdd};
pub use preview::{preview_import, preview_sheet, preview_table_source};
pub use readers::ReadPool;
pub use writer::{CommandHandler, Pending, WriteTx};

use std::path::Path;
use std::sync::Arc;

use elzevir_app::failures::FailureWatch;

/// An open institution database: the writer thread plus the read pool.
///
/// Dropping the store closes the queue, lets the writer finish what is already queued,
/// and waits for it to optimize and checkpoint the database.
pub struct Store<H: CommandHandler> {
    writer: writer::WriterHandle<H>,
    /// Held by the one write of another system that is in the queue.
    system_turn: std::sync::Mutex<()>,
    readers: ReadPool,
    /// The registries an Item refers to, kept until the database changes.
    code_lists: versioned::Versioned<elzevir_app::catalog::CodeLists>,
    /// The authorities that carry one identifier, read once for each change outside the
    /// circulation desk.
    shared_identifiers: versioned::Versioned<elzevir_app::authority_duplicates::DuplicateInput>,
    /// The groups of likely duplicates, computed once for each change outside the
    /// circulation desk.
    duplicate_groups: versioned::Versioned<Vec<elzevir_app::authority_duplicates::DuplicateGroup>>,
    /// The authorities no Work names, read once for each such change.
    unused_authorities: versioned::Versioned<elzevir_app::authority_unused::UnusedAuthorities>,
    /// How many headings no record names, counted once for each such change.
    unrecorded_count: versioned::Versioned<elzevir_app::authority_unrecorded::UnrecordedCount>,
    /// The headings to link to records, computed once for each such change.
    link_plan: versioned::Versioned<elzevir_app::authority_linking::LinkPlan>,
    /// The groups of Instances that are possibly one, computed once for each change outside
    /// the circulation desk.
    duplicate_records: versioned::Versioned<Vec<elzevir_app::record_duplicates::RecordGroup>>,
    /// The file's circulation values, which every read of the policy resolves with.
    circulation: elzevir_domain::policy::CirculationFile,
    /// The file's values about the patron's account in the OPAC.
    opac: elzevir_domain::opac_policy::OpacFile,
    technical: elzevir_domain::technical_policy::TechnicalFile,
    /// Which modules are on, the same switches the writer asks.
    modules: elzevir_app::modules::ModuleSwitches,
    /// Held while a module is switched, from the queue to the switches in memory.
    switching: std::sync::Mutex<()>,
}

impl<H: CommandHandler> Store<H> {
    /// Drains queued commands, closes readers and checkpoints on the writer thread.
    ///
    /// # Errors
    /// Reports a writer panic, SQLite maintenance error or busy checkpoint.
    pub fn shutdown(self) -> Result<(), StoreError> {
        let Self {
            mut writer,
            readers,
            code_lists: _,
            shared_identifiers: _,
            duplicate_groups: _,
            unused_authorities: _,
            unrecorded_count: _,
            link_plan: _,
            duplicate_records: _,
            circulation: _,
            opac: _,
            technical: _,
            modules: _,
            switching: _,
            system_turn: _,
        } = self;
        drop(readers);
        writer.shutdown()
    }

    /// The bytes of the database, while what was deleted from it before it erased as it
    /// deletes may still be in its free space (docs/specs/operations/deleted-data.md).
    ///
    /// # Errors
    /// When storage fails.
    pub fn deleted_data_due(&self) -> Result<Option<u64>, StoreError> {
        self.readers.read(deleted_data::due)
    }

    /// Rewrites the database without that space. The commands that arrive meanwhile wait.
    /// Must not be called inside an async runtime.
    ///
    /// # Errors
    /// When it does not fit in the disk or storage fails; the database stays as it was.
    pub fn clean_deleted_data(&self) -> Result<(), StoreError> {
        self.writer.clean()
    }

    /// Opens (creating if needed) the database at `path`, applies pending migrations and
    /// starts the writer thread with `handler`.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be opened, a migration fails, or the thread cannot start.
    pub fn open(path: &Path, config: &StoreConfig, handler: H) -> Result<Self, StoreError> {
        let connection = schema::open_writer(path)?;
        module_settings::load(&connection, &config.modules)?;
        let writer = writer::WriterHandle::start(connection, config, handler)?;
        let readers = ReadPool::open(path, config.readers)?.telling(Arc::clone(&config.failures));
        Ok(Self {
            writer,
            system_turn: std::sync::Mutex::default(),
            readers,
            code_lists: versioned::Versioned::default(),
            shared_identifiers: versioned::Versioned::default(),
            duplicate_groups: versioned::Versioned::default(),
            unused_authorities: versioned::Versioned::default(),
            unrecorded_count: versioned::Versioned::default(),
            link_plan: versioned::Versioned::default(),
            duplicate_records: versioned::Versioned::default(),
            circulation: config.circulation,
            opac: config.opac,
            technical: config.technical.clone(),
            modules: config.modules.clone(),
            switching: std::sync::Mutex::new(()),
        })
    }

    /// Queues `command` for the writer.
    ///
    /// # Errors
    ///
    /// [`SubmitError::Busy`] when the queue is full (answer 503 with `Retry-After`), and
    /// [`SubmitError::Closed`] when the writer has stopped. Never blocks.
    pub fn submit(&self, command: H::Command) -> Result<Pending<H>, SubmitError> {
        self.writer.submit(None, command)
    }

    /// Queues `command` on behalf of a staff account, which the audit log records
    /// (docs/specs/catalog/editing.md, item 18).
    ///
    /// # Errors
    ///
    /// As [`Self::submit`].
    pub fn submit_as(&self, actor: i64, command: H::Command) -> Result<Pending<H>, SubmitError> {
        self.writer.submit(Some(actor), command)
    }

    /// Queues `command`, waiting while [`StoreConfig::bulk_window`] such commands are in the
    /// queue or while the queue is full. For batch work (an import) that runs on its own
    /// thread and should slow down to the writer's pace instead of failing, and that leaves
    /// the queue short for the desk.
    /// Must not be called from async code: it blocks the thread.
    ///
    /// # Errors
    ///
    /// [`SubmitError::Closed`] when the writer has stopped.
    pub fn submit_waiting(&self, command: H::Command) -> Result<Pending<H>, SubmitError> {
        self.writer.submit_waiting(None, command)
    }

    /// Writes `command` of another system and waits for its result, one such command in the
    /// queue at a time, whichever the system. A desk waits behind at most one of them, and
    /// not behind what every system asked for at the same moment (staff-api.md, item 16).
    /// Must not be called from async code: it blocks the thread.
    ///
    /// # Errors
    ///
    /// As [`Self::submit`]; what the command itself answered is inside.
    pub fn write_in_turn(
        &self,
        actor: i64,
        command: H::Command,
    ) -> Result<Result<H::Output, CommandFailed<H::Rejection>>, SubmitError> {
        // The turn guards no data, so a thread that panicked with it left nothing half done.
        let _turn = self
            .system_turn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(self.submit_as(actor, command)?.wait())
    }

    /// A digest of every table's content, for comparing two databases built from the same
    /// commands (docs/architecture/03-reconstruction-strategy.md, §1.2 item 8).
    ///
    /// # Errors
    ///
    /// Fails if a read fails.
    pub fn digest(&self) -> Result<String, StoreError> {
        self.readers.read(digest::database)
    }

    /// How the write queue has been since the store opened.
    pub(crate) fn queue(&self) -> &writer::QueueWatch {
        self.writer.watch()
    }

    /// Which modules are on: a copy reads the same switches as the writer
    /// (docs/specs/operations/modules.md, item 7).
    #[must_use]
    pub fn module_switches(&self) -> elzevir_app::modules::ModuleSwitches {
        self.modules.clone()
    }

    /// Where this store says what failed, for whoever writes the log and for the pages.
    #[must_use]
    pub fn failures(&self) -> Arc<FailureWatch> {
        self.readers.failures()
    }

    /// The read-only connection pool.
    #[must_use]
    pub fn readers(&self) -> &ReadPool {
        &self.readers
    }
}
