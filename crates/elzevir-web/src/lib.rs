// SPDX-License-Identifier: GPL-3.0-or-later
//! HTTP layer: axum routes for the OPAC and the staff interface, HTMX fragments.
//!
//! OPAC at `/`, staff interface at `/equipe` on the same listener by default
//! (docs/architecture/04-decisions.md, §5). The web layer reaches data only through
//! `elzevir-app` ports; it never opens the database.

mod access;
mod access_limits;
mod account_messages;
mod active_branch;
mod advanced_panel;
mod after_post;
mod ai_center;
mod ai_settings;
mod ai_usage;
mod api;
mod appearance;
mod appearance_images;
mod assets;
mod assistant;
mod author_tables;
mod authorities;
mod authority_duplicates;
mod authority_exporting;
mod authority_impact;
mod authority_in_work;
mod authority_linking;
mod authority_list;
mod authority_merge;
mod authority_routes;
mod authority_station;
mod authority_unlink;
mod authority_unmerging;
mod authority_unrecorded;
mod authority_unused;
mod authority_works;
mod bar_strip;
mod bar_suggestions;
mod basket_deletion;
mod basket_group_order;
mod basket_groups;
mod basket_order_mail;
mod baskets;
mod batch;
mod bin_described;
mod bin_pages;
mod bin_past;
mod bin_period;
mod block_deletion;
mod block_matrix;
mod board;
mod branch_groups;
mod browse_view;
mod budget_copy;
mod budget_line_move;
mod budgets;
mod calendar;
mod capture_station;
pub use assistant::AssistantStation;
pub use capture_station::PhotoStation;
mod branch_pages;
mod branch_shipments;
mod call_batches;
mod card_batch_entries;
mod card_batch_ways;
mod card_batches;
mod card_design_form;
mod card_design_preview;
mod card_designs;
mod card_print;
mod card_print_defaults;
mod card_summary;
mod carousel_settings;
mod cash;
mod catalog;
mod catalog_settings;
mod category_ages;
mod category_move;
mod charge_reduction;
mod checkin_line;
mod checkout_slip;
mod chosen_due;
mod circulation;
mod circulation_choices;
mod circulation_rules;
mod citation;
mod cite_page;
mod claims_to_look_for;
mod code_list;
mod concepts;
mod content_blocks;
mod content_history;
mod content_media;
mod content_showcase;
mod content_translation;
mod contents;
mod contents_shown;
mod contextual_help;
mod copy_ports;
mod cords;
mod courses;
mod cover_choices;
mod covers;
mod creating;
mod credit_receipt;
mod currencies;
mod delivery;
mod dependents;
mod described;
mod desk_record_loan;
mod desk_records;
mod desk_registration;
mod desk_search;
mod desk_statuses;
mod detail_lines;
mod discharge_check;
mod discharge_class;
mod discharge_requests;
mod discharges;
mod discovery;
mod donors;
mod draft_address;
mod draft_comparing;
mod draft_station;
mod due_notices;
mod duplicates;
mod editing;
mod enrolment_ending;
mod enrolment_fee;
mod enrolments_ending;
mod entity_trail;
mod exception_reasons;
mod facets;
mod family_deletion;
mod form_sections;
mod form_settings;
mod found_by;
mod full_text;
mod fund_form;
mod fund_uses;
mod funds;
mod generated;
mod gift_accept;
mod gift_papers;
mod gift_titles;
mod gifts;
mod harvest_sets;
mod history;
mod hold_fee_texts;
mod hold_history;
mod hold_queue;
mod hold_reasons;
mod hold_slip;
mod holds_to_pull;
mod home_carousel;
mod host_choice;
mod host_field;
mod host_parts;
mod hub_pages;
mod hub_recent;
mod hub_series;
mod icons;
mod import_cells;
mod import_rules;
mod import_sheets;
mod importing;
mod incomplete;
mod instance_move;
mod interlibrary;
mod inventory;
mod invoice_adjustments;
mod invoice_lines;
mod invoice_merge;
mod invoice_reading;
mod invoice_receiving;
mod invoices;
mod item_batch_change;
mod item_batch_delete;
mod item_batches;
mod item_copies;
mod item_delete;
mod item_move;
mod item_status;
mod item_trail;
mod items;
mod items_found;
mod items_not_found;
mod koha_addresses;
pub mod koha_switch;
mod label_batch_entries;
mod label_batch_ways;
mod label_batches;
mod label_design_form;
mod label_design_preview;
mod label_designs;
mod label_print;
mod label_print_defaults;
mod label_ranges;
mod language_settings;
mod last_fields;
mod last_patrons;
mod late_orders;
mod library_configuration;
mod library_list_adding;
mod library_lists;
mod library_people;
mod library_profile;
mod link_lines;
mod list_views;
mod loan_counts;
mod loan_notes;
mod loan_ports;
mod loan_refusals;
mod loan_simulator;
mod lone_works;
mod manual_entry;
mod missed_days;
mod missed_searches;
mod module_pages;
mod modules;
mod move_search;
mod network_page;
mod new_record;
mod new_work;
mod next_shelf;
mod no_renewal;
mod notice_center;
mod notice_preview;
mod notice_rules;
mod oai;
mod offline;
mod on_the_spot;
mod opac;
mod opac_account;
mod opac_any_edition;
mod opac_authors;
mod opac_closed;
mod opac_discharges;
mod opac_ended_holds;
mod opac_hold_pickup;
mod opac_holds;
mod opac_hosts;
mod opac_language;
mod opac_lists;
mod opac_loan_note;
mod opac_maintenance;
mod opac_on_order;
mod opac_password_change;
mod opac_privacy;
mod opac_reading_history;
mod opac_rules;
mod opac_search_suggestions;
mod opac_self_renewal;
mod opac_several_holds;
mod opac_suggestions;
mod opac_virtual_card;
mod order_cancel_reasons;
mod order_file_page;
mod order_line_cancel;
mod order_line_copy;
mod order_line_items;
mod order_line_pages;
mod order_line_record;
mod order_line_search;
mod order_line_shares;
mod order_line_source;
mod order_line_subscription;
mod order_line_transfer;
mod order_receipt_form;
mod order_relations;
mod order_sheet_models;
mod order_sheet_return;
mod order_sheets;
mod outside_ages;
mod overdue_loans;
mod own_items;
mod own_key;
mod own_list_adding;
mod own_list_invitation;
mod own_lists;
mod page_contact;
mod page_problems;
mod past_imports;
mod patron_account;
mod patron_batch_change;
mod patron_batches;
mod patron_card;
mod patron_cards;
mod patron_details;
mod patron_enrolment;
mod patron_erasure;
mod patron_fields;
mod patron_form;
mod patron_form_rules;
mod patron_guarantors;
mod patron_holds;
mod patron_loans;
mod patron_login;
mod patron_messages;
mod patron_part_trail;
mod patron_password;
mod patron_payment_methods;
mod patron_privacy;
mod patron_recovery;
mod patron_registration;
mod patron_restrictions;
mod patron_sheet;
mod patron_sight;
mod patron_situation;
mod patron_suggestions;
mod patron_trail;
mod patrons;
mod payment_methods;
mod personal_nav;
mod pill_loans;
mod policy_consent;
mod policy_in_force;
mod popular;
mod print_adjustments;
mod print_images;
mod print_notices;
mod print_preview;
mod print_sheets;
mod protocol_ports;
mod pull_order;
mod purchase_fields;
mod purchase_files;
mod purchase_pendings;
mod purchase_ports;
mod purchase_routes;
mod purchase_suggestions;
mod quality_rules;
mod quick_labels;
mod record_batch_words;
mod record_batches;
mod record_batches_done;
mod record_comparing;
mod record_data;
mod record_defaults;
mod record_deletion;
mod record_duplicates;
mod record_fields;
mod record_form;
mod record_merging;
mod record_order_lines;
mod record_reports;
mod record_templates;
mod record_unmerging;
mod record_use;
mod refusal;
mod register_trail;
mod registries;
mod relation_map;
mod release_inventory;
mod renewal_desk;
mod rental_fee_texts;
mod report_choice;
mod report_download;
mod report_studio;
mod reports;
mod repository;
mod repository_staff;
mod return_claims;
mod return_when;
mod saved_searches;
mod screen_trail;
mod screens;
mod search_feed;
mod security;
mod see_references;
mod self_check_terminals;
mod self_renewal;
mod serials;
mod server_ports;
mod service;
mod session;
mod shelf_inventory;
mod shelf_place;
mod shelf_rules;
mod shipments;
mod short_notices;
mod source_servers;
mod source_stream;
mod spine_labels;
mod sru;
mod staff;
mod staff_account;
mod staff_bar;
mod staff_preferences;
mod staff_profiles;
mod staff_reading_history;
mod staff_report;
mod subscription_order_lines;
mod suggesting;
mod suggestion_cost;
mod suggestion_page;
mod suggestion_worklist;
mod suspension_reason;
mod system_health;
mod system_map;
mod tasks;
mod title_elsewhere;
mod title_holds;
mod titles_to_catalog;
mod trail_lines;
mod transfer_limits;
mod transfers;
mod undo_checkout;
mod undoing;
mod vendor_contracts;
mod vendor_purchasing;
mod vendors;
mod visitor_suggestions;
mod waiting_holds;
mod waiting_registrations;
mod what_changed;

use elzevir_domain::call_number::AuthorTable;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use askama::Template;
use axum::Router;
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use elzevir_app::memory::MemoryProbe;
use elzevir_app::staff::StaffDirectory;
use elzevir_web_templates::I18n;

pub use access::{
    AccessError, AccessPolicy, encrypted_access, normalize_hostname, restrict_access,
};
pub use catalog::StaffPorts;
pub use oai::{OaiEvent, OaiRepository};
pub use opac::OpacPorts;
pub use page_problems::problems_text;
pub use print_notices::{notice_text, overdue_report_text, passed_on_report_text};
pub use release_inventory::release_inventory;
pub use report_studio::{ScheduledRound, run_scheduled_reports, scheduled_reports_due};
pub use self_check_terminals::SelfCheckTerminals;
pub use serials::patterns::late_numbering;
pub use session::Sessions;
pub use session::capture::{CaptureApprovalError, CapturePreview, CaptureRevision};
pub use short_notices::{cut_to, short_notice_text};
pub use sru::{SruEvent, SruServer};
pub use staff_report::mistakes_text;

/// Web settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebConfig {
    /// Mark cookies `Secure`. Off only for plain-HTTP development and tests.
    pub secure_cookies: bool,
    /// How long a staff session lasts without use.
    pub session_idle: Duration,
    /// Where the IRIs of the BIBFRAME export start; the requested host's `/bibframe` when
    /// `None` (bibframe-completo.md, item 28b).
    pub iri_base: Option<String>,
    /// The address readers reach the server at, which the staff's MARC downloads write a
    /// deposit's `856` with; the requested host when `None`
    /// (docs/specs/repository/deposit.md, item 26).
    pub public_address: Option<String>,
    /// The library's author table, which the item grid's suggested call number reads
    /// (docs/specs/catalog/call-number.md); no suggestion without one.
    pub author_table: Option<Arc<AuthorTable>>,
    /// The library's time zone, where "today" of a work list begins
    /// (docs/specs/catalog/facets.md, item 16).
    pub time_zone: jiff::tz::TimeZone,
    /// For how many days a returned loan keeps its patron, when the library set a period;
    /// the reading history page shows nothing older
    /// (docs/specs/circulation/lgpd.md, items 12 and 21).
    pub reading_history_days: Option<u32>,
    /// Days after the enrolment expired after which a patron is anonymized; the Privacy
    /// page says so (docs/specs/opac/patron-account.md, item 66).
    pub anonymize_expired_days: Option<u32>,
    /// Days after their last change after which purchase suggestions no longer pending are
    /// deleted; the Privacy page says so (item 66).
    pub suggestions_days: Option<u32>,
    /// The address of the library's privacy policy (docs/specs/opac/privacy-policy-consent.md,
    /// item 1); without one no patron is asked to accept it.
    pub policy_url: Option<String>,
    /// The library gets a hidden copy of the notices sent by e-mail; the Privacy page says so
    /// (docs/specs/circulation/notices.md, item 18e).
    pub notices_copied: bool,
    /// The server sends the e-mail notices: `[notices.email]` is set
    /// (docs/specs/circulation/notices.md, item 47).
    pub notices_by_email: bool,
    /// Whether an Item made without a barcode is numbered automatically
    /// (docs/specs/serials/receiving.md, item 22.5; Koha: `autoBarcode`).
    pub auto_barcode: elzevir_domain::barcode::AutoBarcode,
    /// What the server's file says for each of its keys, for the page that shows how the
    /// library is configured (docs/specs/operations/library-configuration.md).
    pub file_says: elzevir_app::file_keys::FileSays,
    /// What receiving and undoing a receipt do to the Items' status
    /// (docs/specs/acquisitions/receiving.md, items 16 and 20).
    pub receipt_item_statuses: elzevir_domain::acquisitions::receipt::ReceiptItemStatuses,
    /// Which fields and subfields of a MARC file's records give their lines and Items
    /// (docs/specs/acquisitions/orders.md, item 15; Koha: `MarcFieldsToOrder`,
    /// `MarcItemFieldsToOrder`).
    pub marc_order: elzevir_app::order_file::MarcOrderMapping,
    /// The OPAC's public address, which invitation links to lists and links that change a
    /// password point to (docs/specs/opac/lists.md, item 21); `None` when the file has none.
    pub list_sharing: Option<String>,
    /// The librarian named under the catalog card (docs/specs/catalog/catalog-card.md,
    /// item 19); `None` when the library names nobody.
    pub cataloguer: Option<elzevir_app::citation::Cataloguer>,
    /// The country and area code a typed mobile number is completed with
    /// (docs/specs/circulation/message-preferences.md, item 14).
    pub numbers: elzevir_domain::mobile_number::NumberDefaults,
    /// The hosts the reader's browser may load covers from: those of the outside cover
    /// sources that are on (docs/specs/catalog/covers.md, item 12).
    pub cover_hosts: Vec<&'static str>,
    /// The outside sources whose addresses count for the home carousel: Google Books and
    /// Amazon when they are on (docs/specs/opac/cover-carousel.md, item 4).
    pub cover_links: Vec<elzevir_app::cover_lookup::LinkSource>,
    /// The outside cover sources that are on, which the appearance page compares with
    /// all of them (docs/specs/catalog/covers.md, item 36).
    pub cover_sources: Vec<elzevir_app::cover_lookup::OutsideSource>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            secure_cookies: true,
            session_idle: Duration::from_hours(8),
            iri_base: None,
            public_address: None,
            author_table: None,
            time_zone: jiff::tz::TimeZone::UTC,
            reading_history_days: None,
            anonymize_expired_days: None,
            suggestions_days: None,
            policy_url: None,
            notices_copied: false,
            notices_by_email: false,
            auto_barcode: elzevir_domain::barcode::AutoBarcode::Off,
            file_says: elzevir_app::file_keys::FileSays::default(),
            receipt_item_statuses:
                elzevir_domain::acquisitions::receipt::ReceiptItemStatuses::default(),
            marc_order: elzevir_app::order_file::MarcOrderMapping::default(),
            list_sharing: None,
            cataloguer: None,
            numbers: elzevir_domain::mobile_number::NumberDefaults::default(),
            cover_hosts: Vec::new(),
            cover_links: Vec::new(),
            cover_sources: Vec::new(),
        }
    }
}

/// The numbered batches a page lists and undoes, each `None` until its port is connected.
#[derive(Clone, Default)]
struct Batches {
    /// Reads what a batch of records would do and what one did.
    records: Option<Arc<dyn elzevir_app::record_batches::RecordBatchReader>>,
    /// Reads the imports already made, and which ones are being undone.
    imports: past_imports::PastImportPorts,
    patrons: Option<Arc<dyn elzevir_app::patron_batches::PatronBatches>>,
    call_numbers: Option<Arc<dyn elzevir_app::call_batches::CallBatches>>,
}

/// Shared state of the web layer.
#[derive(Clone)]
pub struct AppState {
    // The technical services as the library chose, read again on every request like the OPAC's
    // offers.
    technical: Arc<std::sync::RwLock<elzevir_domain::technical_policy::TechnicalPolicy>>,
    inner: Arc<Inner>,
    /// The languages of the interface and the ones the OPAC offers.
    languages: opac_language::Languages,
    capture_settings: Option<Arc<ai_settings::Admin>>,
    /// The daily limits of AI.
    ai_limits: Option<Arc<dyn elzevir_app::ai_center::AiCenterStore>>,
    ai_center: Option<Arc<dyn elzevir_app::ai_control::AiControl>>,
    photos: PhotoStation,
    assistant: AssistantStation,
    capture_writer: Option<Arc<dyn elzevir_app::capture_confirmation::CaptureWriter>>,
    modules: modules::Modules,
    imports: Option<Arc<importing::Imports>>,
    patrons: Option<Arc<dyn elzevir_app::patrons::PatronDesk>>,
    loans: Option<Arc<dyn elzevir_app::loans::LoanDesk>>,
    item_statuses: Option<Arc<dyn elzevir_app::item_status::ItemStatusDesk>>,
    rules: Option<Arc<dyn elzevir_app::circulation_rules::RuleBook>>,
    switch_reports: Option<koha_switch::Reader>,
    switch_previews: Option<koha_switch::preview::Previews>,
    calendar: Option<Arc<dyn elzevir_app::calendar::CalendarBook>>,
    notices: Option<Arc<dyn elzevir_app::notices::NoticeQueue>>,
    server: server_ports::ServerPorts,
    phone: Option<Arc<dyn elzevir_app::notices::PhoneTest>>,
    recovery: Option<Arc<patron_recovery::Recovery>>,
    registration: Option<Arc<patron_registration::RegistrationDoor>>,
    board: Option<Arc<dyn elzevir_app::board::NoticeBoard>>,
    contents: Option<Arc<dyn elzevir_app::contents::ContentLibrary>>,
    suggestions: Option<Arc<dyn elzevir_app::purchase_suggestions::PurchaseSuggestions>>,
    /// The library's currencies (docs/specs/acquisitions/budgets.md).
    currencies: Option<Arc<dyn elzevir_app::currencies::Currencies>>,
    /// The library's budgets and funds (docs/specs/acquisitions/budgets.md).
    budgets: Option<Arc<dyn elzevir_app::budgets::Budgets>>,
    /// The vendor registry (docs/specs/acquisitions/vendors.md).
    vendors: Option<Arc<dyn elzevir_app::vendors::Vendors>>,
    /// The donors of the library (docs/specs/acquisitions/gifts.md).
    donors: Option<Arc<dyn elzevir_app::donors::Donors>>,
    /// What enters the library without a purchase (docs/specs/acquisitions/gifts.md, item 17).
    gifts: Option<Arc<dyn elzevir_app::gifts::Gifts>>,
    /// The baskets of orders (docs/specs/acquisitions/orders.md).
    baskets: Option<Arc<dyn elzevir_app::baskets::Baskets>>,
    /// The basket groups (docs/specs/acquisitions/orders.md, item 9).
    basket_groups: Option<Arc<dyn elzevir_app::basket_groups::BasketGroups>>,
    /// The lines of the baskets (docs/specs/acquisitions/orders.md, items 10 to 18).
    order_lines: Option<Arc<dyn elzevir_app::order_lines::OrderLines>>,
    /// Vendors' invoices (docs/specs/acquisitions/receiving.md, items 1 to 9).
    invoices: Option<Arc<dyn elzevir_app::invoices::Invoices>>,
    /// What a purchase keeps beside its lines.
    purchases: purchase_ports::PurchasePorts,
    /// Late order lines and their claims (docs/specs/acquisitions/late-orders.md).
    late_orders: Option<Arc<dyn elzevir_app::late_orders::LateOrders>>,
    /// The library's lists of Instances (docs/specs/opac/lists.md).
    library_lists: Option<Arc<dyn elzevir_app::record_lists::LibraryLists>>,
    /// Patrons' own lists (docs/specs/opac/lists.md, items 15 to 20).
    patron_lists: Option<Arc<dyn elzevir_app::patron_lists::PatronLists>>,
    /// Sheets and printer adjustments for labels and patron cards
    /// (docs/specs/catalog/labels.md, section 2).
    print_settings: Option<Arc<dyn elzevir_app::print_settings::PrintSettings>>,
    /// Label batches (docs/specs/catalog/labels.md, section 4).
    label_batches: Option<Arc<dyn elzevir_app::label_batches::LabelBatches>>,
    /// The inventory sessions at the shelf (docs/specs/catalog/inventory.md, section 6).
    shelf_inventories: Option<Arc<dyn elzevir_app::shelf_inventory::ShelfInventories>>,
    /// The Items of a search, one by one.
    items_found: Option<Arc<dyn elzevir_app::items_found::ItemsFoundReader>>,
    /// Card batches (docs/specs/circulation/patron-cards.md, section 3).
    card_batches: Option<Arc<dyn elzevir_app::card_batches::CardBatches>>,
    /// What labels print, read from the catalog (docs/specs/catalog/labels.md, item 60).
    label_reader: Option<Arc<dyn elzevir_app::label_reading::LabelReader>>,
    /// The claims page's reads (docs/specs/serials/late-issues.md, items 11 and 17).
    serial_claims: Option<Arc<dyn elzevir_app::serial_claims::SerialClaims>>,
    /// The mail server of claims of serial issues (docs/specs/serials/late-issues.md,
    /// item 18).
    claim_mail: Option<Arc<dyn elzevir_app::serial_claims::ClaimMail>>,
    /// The mail server of baskets' orders (docs/specs/acquisitions/orders.md, item 8).
    order_mail: Option<Arc<dyn elzevir_app::basket_mail::OrderMail>>,
    ask_mail: Option<Arc<dyn elzevir_app::interlibrary::partner_mail::AskMail>>,
    /// `[suggestions]` when readers suggest purchases on the OPAC.
    suggestions_left_out: Arc<std::collections::BTreeSet<elzevir_domain::patron::PatronCategoryId>>,
    /// The names the server's file writes for rows the library may rename on a screen.
    filed_names: Arc<[elzevir_app::system_health::FiledName]>,
    /// The acquisitions' search index, for the suggestion worklist's search box.
    acquisitions: Option<Arc<dyn elzevir_app::acquisition_search::AcquisitionIndex>>,
    /// The pages' search index, for the OPAC search's "Library pages" box
    /// (docs/specs/interface/page-builder.md, item 34).
    pages: Option<Arc<dyn elzevir_app::page_search::PageIndex>>,
    covers: Option<Arc<dyn elzevir_app::covers::CoverLibrary>>,
    /// The hosts and parts of Instances (docs/specs/catalog/parts-and-host.md, items 19
    /// and 20).
    hosts: Option<Arc<dyn elzevir_app::host_view::HostReader>>,
    /// The links between records (docs/specs/catalog/linking-entries.md).
    links: Option<Arc<dyn elzevir_app::linking::LinkReader>>,
    /// The loans and holds a block counts (docs/specs/catalog/listing.md, item 45m).
    record_use: Option<Arc<dyn elzevir_app::record_use::RecordUseReader>>,
    /// The relations of a block of the canvas (docs/specs/catalog/cord-list.md).
    cords: Option<Arc<dyn elzevir_app::cords::CordReader>>,
    /// The network for "Look for covers" (covers.md, item 33).
    cover_finder: Option<Arc<dyn elzevir_app::cover_lookup::search::choices::CoverFinder>>,
    /// The page security policy: images only from the server and from the hosts of the
    /// outside cover sources that are on (covers.md, item 12).
    policy: axum::http::HeaderValue,
    appearance: Option<Arc<dyn elzevir_app::appearance::AppearanceSettings>>,
    /// The catalog settings (docs/specs/catalog/automatic-barcodes.md, item 16).
    catalog_settings: Option<Arc<dyn elzevir_app::catalog_settings::CatalogSettingsStore>>,
    opac_rules: Option<Arc<dyn elzevir_app::opac_rules::OpacRulesStore>>,
    copying: copy_ports::CopyPorts,
    quality_rules: Option<Arc<dyn elzevir_app::quality_rules::QualityRulesStore>>,
    record_defaults: Option<Arc<dyn elzevir_app::record_defaults::RecordDefaultsStore>>,
    /// The records that are possibly one (docs/specs/catalog/record-merge.md, section 11);
    /// `None` when not connected.
    record_duplicates: Option<Arc<dyn elzevir_app::record_duplicates::DuplicateRecordReader>>,
    /// The circulation choices (docs/specs/operations/policy-choices.md, items 17 to 21).
    circulation_settings:
        Option<Arc<dyn elzevir_app::circulation_settings::CirculationSettingsStore>>,
    serials: Option<Arc<dyn elzevir_app::serials::SerialSettings>>,
    subscriptions: Option<Arc<dyn elzevir_app::subscriptions::Subscriptions>>,
    /// A subscription's issues (docs/specs/serials/receiving.md).
    serial_issues: Option<Arc<dyn elzevir_app::serial_issues::SerialIssues>>,
    /// The subscriptions' search index, for their list (subscriptions.md, item 20).
    subscription_batches: Option<Arc<dyn elzevir_app::subscription_batches::SubscriptionBatches>>,
    subscription_index: Option<Arc<dyn elzevir_app::subscription_search::SubscriptionIndex>>,
    /// The Works with no Instance (docs/specs/catalog/moving.md, item 28).
    lone_works: Option<Arc<dyn elzevir_app::lone_works::LoneWorkIndex>>,
    /// Patrons' requests for alerts of new issues (history-and-alerts.md, items 18 to 25).
    serial_alerts: Option<Arc<dyn elzevir_app::serial_alerts::SerialAlerts>>,
    /// Subscriptions' routing lists (routing-lists.md, items 1 to 10).
    routing_lists: Option<Arc<dyn elzevir_app::routing_lists::RoutingLists>>,
    staff_profiles: Option<Arc<dyn elzevir_app::staff_profiles::StaffProfiles>>,
    /// Where refused staff sign-ins are recorded (staff-profiles.md, item 25).
    sign_in_journal: Option<Arc<dyn elzevir_app::staff::SignInJournal>>,
    active_branches: Option<Arc<dyn elzevir_app::staff::ActiveBranches>>,
    /// What each account puts first in its navigation (personal-navigation.md).
    staff_navigations: Option<Arc<dyn elzevir_app::staff_navigation::StaffNavigations>>,
    /// The trail of every entity beyond the catalog (history.md, section 5).
    trail: Option<Arc<dyn elzevir_app::trail::TrailReader>>,
    /// The counts of pending work: the home's and each hub's (§22 items 14 and 19).
    pending: Option<Arc<dyn elzevir_app::pending::HubPending>>,
    accounts: Option<Arc<dyn elzevir_app::patron_account::PatronAccounts>>,
    /// Refused passwords of the staff and their waits (staff-profiles.md, items 21 to 26),
    /// counted with those of the self-check terminals.
    sign_ins: Arc<elzevir_app::sign_in_guard::SignInGuard>,
    details: Option<Arc<dyn elzevir_app::patron_details::DetailRequests>>,
    messages: Option<Arc<dyn elzevir_app::patron_messages::PatronMessages>>,
    /// What patrons say about their loans.
    loan_words: loan_ports::LoanPorts,
    /// The patrons' answers to the privacy policy (privacy-policy-consent.md).
    consents: policy_consent::ConsentPorts,
    own_enrolments: Option<Arc<dyn elzevir_app::self_renewal::OwnEnrolments>>,
    erasures: Option<Arc<dyn elzevir_app::patron_erasure::ErasureRequests>>,
    batches: Batches,
    own_passwords: Option<Arc<dyn elzevir_app::own_password::OwnPasswords>>,
    account_messages: Option<Arc<dyn elzevir_app::account_messages::AccountMessages>>,
    drafts: Option<Arc<draft_station::Drafts>>,
    authority_sources: Option<authority_station::AuthoritySourcesOf>,
    /// The list the top bar's Authorities scope opens (authorities.md, item 33).
    authority_lookup: Option<Arc<dyn elzevir_app::authority_search::AuthorityLookup>>,
    /// The authority file as a download (authority-export.md, item 25).
    authority_export: Option<Arc<authority_exporting::Exporter>>,
    protocols: protocol_ports::ProtocolPorts,
    printer: Option<Arc<dyn elzevir_app::printing::Printer>>,
    label_printer: Option<Arc<dyn elzevir_app::printing::LabelPrinter>>,
    reports: Option<Arc<dyn elzevir_app::reports::ReportReader>>,
}

/// How many reports run at once for the staff. The last place is never of a schedule.
const REPORT_PLACES: usize = 2;

/// What a request reads in the language of whoever asks, and what it shares with every
/// other (docs/specs/opac/language.md, item 8).
struct Inner {
    i18n: I18n,
    shared: Arc<Shared>,
}

impl Inner {
    fn of(i18n: I18n, shared: impl Into<Arc<Shared>>) -> Arc<Self> {
        let shared = shared.into();
        Arc::new(Self { i18n, shared })
    }
}

impl std::ops::Deref for Inner {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.shared
    }
}

/// The part every request shares, whatever its language.
struct Shared {
    staff: Arc<dyn StaffDirectory>,
    memory: Arc<dyn MemoryProbe>,
    opac: OpacPorts,
    staff_ports: StaffPorts,
    records: opac::RecordCache,
    sessions: Sessions,
    patron_sessions: session::SessionStore<elzevir_app::patron_account::PatronIdentity>,
    /// The API's patron tokens, apart from the OPAC's cookie sessions (api.md, item 9).
    api_tokens: session::SessionStore<elzevir_app::patron_account::PatronIdentity>,
    report_slots: Arc<tokio::sync::Semaphore>,
    /// The one report that runs for the public at a time.
    public_report_slot: Arc<tokio::sync::Semaphore>,
    /// How many searches count their facets at once (see [`AppState::search_slot`]).
    search_slots: Arc<tokio::sync::Semaphore>,
    attempts: patron_login::Attempts,
    /// Their refused sign-ins by the address they come from.
    patron_addresses: patron_login::Addresses,
    /// Codes of discharges not confirmed, by the visitor's address.
    discharge_checks: patron_login::Attempts,
    /// Wrong numbers of requests, by the address they came from.
    partner_numbers: patron_login::Attempts,
    /// Whether accounts that chose nothing hear the sounds of the desk.
    desk_sounds: std::sync::atomic::AtomicBool,
    /// The day their weeks start on, 0 for Sunday.
    first_weekday: std::sync::atomic::AtomicU8,
    /// The order a search starts in, by its place in `Sort::ALL`, for the staff and on the
    /// OPAC (docs/specs/catalog/advanced-search.md, item 10a).
    staff_search_order: std::sync::atomic::AtomicU8,
    /// The same on the OPAC.
    opac_search_order: std::sync::atomic::AtomicU8,
    /// Whether they see in the catalog only the Items of their branch.
    own_branch_items: std::sync::atomic::AtomicBool,
    /// Whether an open record of the catalog leads to the next result.
    browse_results: std::sync::atomic::AtomicBool,
    /// How many of the last patrons opened a session goes back to.
    last_patrons: std::sync::atomic::AtomicU32,
    /// Whether the search of patrons suggests while someone types.
    patron_suggestions: std::sync::atomic::AtomicBool,
    /// The home carousel's titles, kept until the index commits
    /// (docs/specs/opac/cover-carousel.md, item 4).
    carousel: elzevir_app::carousel::Carousel,
    /// What the public searched for and did not find, until the server writes it
    /// (docs/specs/opac/searches-without-result.md, item 9).
    missed: Arc<elzevir_app::missed_searches::MissedSearches>,
    /// What the server wrote of it, once connected.
    missed_book: OnceLock<Arc<dyn elzevir_app::missed_searches::MissedSearchBook>>,
    /// The most borrowed and most held titles, when they are counted.
    popular: OnceLock<Arc<elzevir_app::popular::PopularTitles>>,
    /// The problems the public reports in the pages, when they are connected.
    page_problems: OnceLock<Arc<dyn elzevir_app::page_problems::PageProblems>>,
    /// The shelves the public walks along, when they are connected.
    shelves: OnceLock<Arc<dyn elzevir_app::next_shelf::PublicShelves>>,
    /// The ways to the full text (docs/specs/opac/full-text.md).
    full_text: std::sync::RwLock<Arc<elzevir_app::full_text::FullText>>,
    /// The other catalogs a record leads to (docs/specs/opac/title-elsewhere.md).
    elsewhere: std::sync::RwLock<Arc<[elzevir_domain::elsewhere::Place]>>,
    /// The mistakes the public reports in the records, when they are connected.
    record_reports: OnceLock<Arc<dyn elzevir_app::record_reports::RecordReports>>,
    config: WebConfig,
}

/// Searches that may read their page and count their facets at once: one and a half per
/// core, rounded up. More of them at once only hold more memory while they take turns on
/// the same cores. With exactly one per core a fifth of the processor stayed idle, since
/// part of each request (rendering, the reply) runs outside its turn, and fewer pages
/// were answered per second. The blocking pool's default (two threads per core) is
/// larger than this, so pages that do not search are not left waiting behind the
/// searches (docs/performance/2026-12-otimizacao.md, step 1).
fn search_slots(cores: usize) -> usize {
    let cores = cores.max(1);
    cores.saturating_add(cores.div_ceil(2))
}

impl Shared {
    /// The part every request shares, with empty sessions and caches.
    fn new(
        staff: Arc<dyn StaffDirectory>,
        memory: Arc<dyn MemoryProbe>,
        opac: OpacPorts,
        staff_ports: StaffPorts,
        config: WebConfig,
    ) -> Self {
        Self {
            staff,
            memory,
            opac,
            staff_ports,
            records: opac::RecordCache::default(),
            sessions: Sessions::new(config.session_idle),
            patron_sessions: session::SessionStore::new(patron_login::PATRON_IDLE),
            api_tokens: session::SessionStore::new(patron_login::PATRON_IDLE)
                .at_most(patron_login::TOKEN_LONGEST),
            report_slots: Arc::new(tokio::sync::Semaphore::new(REPORT_PLACES)),
            public_report_slot: Arc::new(tokio::sync::Semaphore::new(1)),
            search_slots: Arc::new(tokio::sync::Semaphore::new(search_slots(
                std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get),
            ))),
            attempts: patron_login::Attempts::default(),
            patron_addresses: patron_login::Addresses::default(),
            discharge_checks: patron_login::Attempts::of(discharge_check::MOST_WRONG),
            partner_numbers: patron_login::Attempts::of(
                elzevir_app::interlibrary::partner_answers::MOST_WRONG,
            ),
            desk_sounds: std::sync::atomic::AtomicBool::new(false),
            first_weekday: std::sync::atomic::AtomicU8::new(0),
            staff_search_order: std::sync::atomic::AtomicU8::new(0),
            opac_search_order: std::sync::atomic::AtomicU8::new(0),
            own_branch_items: std::sync::atomic::AtomicBool::new(false),
            browse_results: std::sync::atomic::AtomicBool::new(false),
            last_patrons: std::sync::atomic::AtomicU32::new(0),
            patron_suggestions: std::sync::atomic::AtomicBool::new(true),
            carousel: elzevir_app::carousel::Carousel::new(&config.cover_links),
            missed: Arc::default(),
            missed_book: OnceLock::new(),
            popular: OnceLock::new(),
            page_problems: OnceLock::new(),
            shelves: OnceLock::new(),
            full_text: std::sync::RwLock::default(),
            elsewhere: std::sync::RwLock::default(),
            record_reports: OnceLock::new(),
            config,
        }
    }
}

impl AppState {
    /// Waits for a turn to search and count facets. The caller moves the permit into its
    /// blocking work, so the turn ends with the work, not with the request. `None` only
    /// if the semaphore were closed, which never happens: the search then runs unlimited.
    pub(crate) async fn search_slot(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        Arc::clone(&self.inner.search_slots)
            .acquire_owned()
            .await
            .ok()
    }

    /// The conversation of this institution, to open or close it while the server runs.
    #[must_use]
    pub fn assistant_station(&self) -> AssistantStation {
        self.assistant.clone()
    }

    /// The identity port every sign-in asks (docs/specs/operations/identity.md).
    pub(crate) fn identities(&self) -> impl elzevir_app::identity::IdentityProvider + use<> {
        elzevir_app::identity::LocalIdentities::new(
            Arc::clone(&self.inner.staff),
            self.accounts.clone(),
        )
    }

    /// The counts of searches without a result, for the server to write.
    #[must_use]
    pub fn missed_searches(&self) -> Arc<elzevir_app::missed_searches::MissedSearches> {
        Arc::clone(&self.inner.missed)
    }

    /// Number of unexpired staff sessions, for local operational confirmation only.
    #[must_use]
    pub fn staff_session_count(&self) -> usize {
        self.inner.sessions.count()
    }

    /// Builds the state from its ports.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one field for each port and store of the pages"
    )]
    pub fn new(
        staff: Arc<dyn StaffDirectory>,
        memory: Arc<dyn MemoryProbe>,
        opac: OpacPorts,
        staff_ports: StaffPorts,
        i18n: I18n,
        config: WebConfig,
    ) -> Self {
        Self {
            imports: None,
            capture_settings: None,
            ai_limits: None,
            ai_center: None,
            photos: PhotoStation::default(),
            assistant: AssistantStation::default(),
            capture_writer: None,
            modules: modules::Modules::default(),
            patrons: None,
            loans: None,
            item_statuses: None,
            rules: None,
            switch_reports: None,
            switch_previews: None,
            calendar: None,
            notices: None,
            server: server_ports::ServerPorts::default(),
            phone: None,
            recovery: None,
            registration: None,
            board: None,
            contents: None,
            suggestions: None,
            currencies: None,
            budgets: None,
            vendors: None,
            donors: None,
            gifts: None,
            baskets: None,
            basket_groups: None,
            order_lines: None,
            invoices: None,
            purchases: purchase_ports::PurchasePorts::default(),
            late_orders: None,
            library_lists: None,
            patron_lists: None,
            print_settings: None,
            label_batches: None,
            shelf_inventories: None,
            items_found: None,
            card_batches: None,
            label_reader: None,
            serial_claims: None,
            claim_mail: None,
            order_mail: None,
            ask_mail: None,
            suggestions_left_out: Arc::default(),
            filed_names: Arc::default(),
            acquisitions: None,
            pages: None,
            covers: None,
            hosts: None,
            links: None,
            record_use: None,
            cords: None,
            cover_finder: None,
            policy: security::policy(&config.cover_hosts),
            appearance: None,
            catalog_settings: None,
            opac_rules: None,
            copying: copy_ports::CopyPorts::default(),
            quality_rules: None,
            record_defaults: None,
            record_duplicates: None,
            technical: Arc::new(std::sync::RwLock::new(
                elzevir_domain::technical_policy::TechnicalPolicy::koha_defaults(),
            )),
            circulation_settings: None,
            serials: None,
            subscriptions: None,
            serial_issues: None,
            subscription_batches: None,
            subscription_index: None,
            lone_works: None,
            serial_alerts: None,
            routing_lists: None,
            staff_profiles: None,
            sign_in_journal: None,
            active_branches: None,
            staff_navigations: None,
            trail: None,
            pending: None,
            accounts: None,
            sign_ins: Arc::default(),
            details: None,
            messages: None,
            erasures: None,
            loan_words: loan_ports::LoanPorts::default(),
            consents: policy_consent::ConsentPorts::default(),
            own_enrolments: None,
            batches: Batches::default(),
            own_passwords: None,
            account_messages: None,
            drafts: None,
            authority_sources: None,
            authority_lookup: None,
            authority_export: None,
            protocols: protocol_ports::ProtocolPorts::default(),
            printer: None,
            label_printer: None,
            reports: None,
            languages: opac_language::Languages::of(i18n.clone()),
            inner: Inner::of(i18n, Shared::new(staff, memory, opac, staff_ports, config)),
        }
    }

    /// Connects the prepared imports for this institution.
    ///
    /// # Errors
    /// Returns an error if the embedded import translations cannot load.
    pub fn with_imports(
        mut self,
        port: Arc<dyn elzevir_app::import::batches::BatchPort>,
    ) -> Result<Self, elzevir_web_templates::I18nError> {
        self.imports = Some(Arc::new(importing::Imports::new(port)?));
        Ok(self)
    }

    /// Connects the patrons behind the wall (docs/specs/circulation/patrons.md). Without
    /// them the patron pages answer 404.
    #[must_use]
    pub fn with_patrons(mut self, desk: Arc<dyn elzevir_app::patrons::PatronDesk>) -> Self {
        self.patrons = Some(desk);
        self
    }

    /// Connects the circulation desk (interface §18.3). Without it the patron's record and
    /// the checkin desk answer 404.
    #[must_use]
    pub fn with_loans(mut self, desk: Arc<dyn elzevir_app::loans::LoanDesk>) -> Self {
        self.loans = Some(desk);
        self
    }

    /// Connects the status of Items at the desk (docs/specs/circulation/lost-items.md).
    /// Without it, or without the circulation desk, the status pages answer 404.
    #[must_use]
    pub fn with_item_statuses(
        mut self,
        desk: Arc<dyn elzevir_app::item_status::ItemStatusDesk>,
    ) -> Self {
        self.item_statuses = Some(desk);
        self
    }

    /// Connects the circulation rules (docs/specs/circulation/rules.md). Without them the
    /// rules screen answers 404.
    #[must_use]
    pub fn with_rules(mut self, book: Arc<dyn elzevir_app::circulation_rules::RuleBook>) -> Self {
        self.rules = Some(book);
        self
    }

    /// Connects the switch report (docs/specs/migration/koha-cutover.md, item 11a) and the
    /// report accepted before it (docs/specs/migration/before-the-switch.md). Without them
    /// the switch page answers 404.
    #[must_use]
    pub fn with_switch_reports(
        mut self,
        reader: Arc<dyn elzevir_app::koha_switch_report::SwitchReportReader>,
        previews: Arc<dyn elzevir_app::koha_switch_report::preview::SwitchPreviews>,
    ) -> Self {
        self.switch_reports = Some(reader);
        self.switch_previews = Some(previews);
        self
    }

    /// Connects the branch calendars (docs/specs/circulation/calendar.md). Without them
    /// the calendar screen answers 404.
    #[must_use]
    pub fn with_calendar(mut self, book: Arc<dyn elzevir_app::calendar::CalendarBook>) -> Self {
        self.calendar = Some(book);
        self
    }

    /// Connects the queue of notices (docs/specs/circulation/notices.md). Without it the
    /// printed notices screen answers 404.
    #[must_use]
    pub fn with_notices(mut self, queue: Arc<dyn elzevir_app::notices::NoticeQueue>) -> Self {
        self.notices = Some(queue);
        self
    }

    /// Connects the library's channels to the phone
    /// (docs/specs/circulation/message-preferences.md, items 22 to 24). Without them the
    /// screens show no mobile number, box or short text, as Koha without `SMSSendDriver`.
    #[must_use]
    pub fn with_phone(mut self, phone: Arc<dyn elzevir_app::notices::PhoneTest>) -> Self {
        self.phone = Some(phone);
        self
    }

    /// Turns on password recovery from the OPAC (docs/specs/opac/patron-account.md,
    /// items 28 to 34): the links, the mail server they go through, and the OPAC's public
    /// address the e-mailed link points to. Without it, and without patron accounts, the
    /// sign-in panel has no link and the routes answer 404.
    #[must_use]
    pub fn with_password_recovery(
        mut self,
        links: Arc<dyn elzevir_app::password_recovery::PasswordRecoveries>,
        mail: Arc<dyn elzevir_app::notices::MailNow>,
        address: &str,
    ) -> Self {
        self.recovery = Some(Arc::new(patron_recovery::Recovery {
            links,
            mail,
            address: address.trim_end_matches('/').to_owned(),
        }));
        self
    }

    /// What self-registration from the OPAC needs (docs/specs/opac/patron-account.md,
    /// items 35 to 46): the writes, the category and branches the file names while the
    /// library marks no category, and,
    /// to verify the e-mail first, the mail server and the OPAC's public address. The
    /// library's choices say whether it is offered; without it, and without patron accounts, the sign-in panel has no link and
    /// `/conta/cadastro` answers 404.
    #[must_use]
    pub fn with_self_registration(
        mut self,
        patrons: Arc<dyn elzevir_app::self_registration::SelfRegistrations>,
        file: Option<elzevir_app::self_registration::RegistrationOffer>,
        verify: Option<(Arc<dyn elzevir_app::notices::MailNow>, &str)>,
    ) -> Self {
        let verify = verify.map(|(mail, address)| patron_registration::Verify {
            mail,
            address: address.trim_end_matches('/').to_owned(),
        });
        self.registration = Some(Arc::new(patron_registration::RegistrationDoor {
            patrons,
            file,
            verify,
        }));
        self
    }

    /// Connects the notice board (docs/specs/interface/noticeboard.md). Without it both homes
    /// show their welcome note and the note pages answer 404.
    #[must_use]
    pub fn with_board(mut self, board: Arc<dyn elzevir_app::board::NoticeBoard>) -> Self {
        self.board = Some(board);
        self
    }

    /// Connects the news and pages (docs/specs/interface/news-and-pages.md). Without them
    /// their staff pages answer 404.
    #[must_use]
    pub fn with_contents(
        mut self,
        contents: Arc<dyn elzevir_app::contents::ContentLibrary>,
    ) -> Self {
        contents_shown::load_site_blocks(&self, &*contents, patrons::today(&self));
        self.contents = Some(contents);
        self
    }

    /// Connects the purchase suggestions (docs/specs/acquisitions/suggestions.md). Without
    /// them their pages answer 404.
    #[must_use]
    pub fn with_suggestions(
        mut self,
        suggestions: Arc<dyn elzevir_app::purchase_suggestions::PurchaseSuggestions>,
    ) -> Self {
        self.suggestions = Some(suggestions);
        self
    }

    /// Connects the library's currencies (docs/specs/acquisitions/budgets.md). Without them
    /// their page answers 404.
    #[must_use]
    pub fn with_currencies(
        mut self,
        currencies: Arc<dyn elzevir_app::currencies::Currencies>,
    ) -> Self {
        self.currencies = Some(currencies);
        self
    }

    /// Connects the sheets and printer adjustments of labels and patron cards
    /// (docs/specs/catalog/labels.md, section 2). Without them their pages answer 404.
    #[must_use]
    pub fn with_print_settings(
        mut self,
        settings: Arc<dyn elzevir_app::print_settings::PrintSettings>,
    ) -> Self {
        self.print_settings = Some(settings);
        self
    }

    /// Connects the label batches (docs/specs/catalog/labels.md, section 4). Without them
    /// the Batches tab answers 404.
    #[must_use]
    pub fn with_label_batches(
        mut self,
        batches: Arc<dyn elzevir_app::label_batches::LabelBatches>,
    ) -> Self {
        self.label_batches = Some(batches);
        self
    }

    /// Connects the inventory sessions at the shelf (docs/specs/catalog/inventory.md,
    /// section 6). Without them their pages answer 404.
    #[must_use]
    pub fn with_shelf_inventories(
        mut self,
        sessions: Arc<dyn elzevir_app::shelf_inventory::ShelfInventories>,
    ) -> Self {
        self.shelf_inventories = Some(sessions);
        self
    }

    /// Connects the list of Items (docs/specs/catalog/items-as-a-list.md). Without it the
    /// page answers 404 and the catalog has no link to it.
    #[must_use]
    pub fn with_items_found(
        mut self,
        items: Arc<dyn elzevir_app::items_found::ItemsFoundReader>,
    ) -> Self {
        self.items_found = Some(items);
        self
    }

    /// Connects the card batches (docs/specs/circulation/patron-cards.md, section 3).
    /// Without them the Card batches tab answers 404.
    #[must_use]
    pub fn with_card_batches(
        mut self,
        batches: Arc<dyn elzevir_app::card_batches::CardBatches>,
    ) -> Self {
        self.card_batches = Some(batches);
        self
    }

    /// Connects the reader of what labels print (docs/specs/catalog/labels.md, item 60).
    /// Without it the print form answers 404.
    #[must_use]
    pub fn with_label_reader(
        mut self,
        reader: Arc<dyn elzevir_app::label_reading::LabelReader>,
    ) -> Self {
        self.label_reader = Some(reader);
        self
    }

    /// Connects the mail server of claims of serial issues
    /// (docs/specs/serials/late-issues.md, item 18). Without it the claim's text is not on
    /// the notices screen.
    #[must_use]
    pub fn with_claim_mail(mut self, mail: Arc<dyn elzevir_app::serial_claims::ClaimMail>) -> Self {
        self.claim_mail = Some(mail);
        self
    }

    /// Connects the mail server of baskets' orders (docs/specs/acquisitions/orders.md,
    /// item 8). Without it the order's text is not on the notices screen.
    #[must_use]
    pub fn with_order_mail(mut self, mail: Arc<dyn elzevir_app::basket_mail::OrderMail>) -> Self {
        self.order_mail = Some(mail);
        self
    }

    /// Connects the mail server of what is asked of partner libraries
    /// (docs/specs/circulation/interlibrary-loan.md, section 8). Without it they are asked in
    /// another way, and their text is not on the notices screen.
    #[must_use]
    pub fn with_ask_mail(
        mut self,
        mail: Arc<dyn elzevir_app::interlibrary::partner_mail::AskMail>,
    ) -> Self {
        self.ask_mail = Some(mail);
        self
    }

    /// Connects the library's budgets and funds (docs/specs/acquisitions/budgets.md).
    /// Without them their pages answer 404.
    #[must_use]
    pub fn with_budgets(mut self, budgets: Arc<dyn elzevir_app::budgets::Budgets>) -> Self {
        self.budgets = Some(budgets);
        self
    }

    /// Connects the vendor registry (docs/specs/acquisitions/vendors.md). Without it its
    /// pages answer 404.
    #[must_use]
    pub fn with_vendors(mut self, vendors: Arc<dyn elzevir_app::vendors::Vendors>) -> Self {
        self.vendors = Some(vendors);
        self
    }

    /// Connects the donors of the library (docs/specs/acquisitions/gifts.md). Without it their
    /// pages answer 404.
    #[must_use]
    pub fn with_donors(mut self, donors: Arc<dyn elzevir_app::donors::Donors>) -> Self {
        self.donors = Some(donors);
        self
    }

    /// Connects what enters the library without a purchase (docs/specs/acquisitions/gifts.md,
    /// item 17). Without it, or without the donors, its pages answer 404.
    #[must_use]
    pub fn with_gifts(mut self, gifts: Arc<dyn elzevir_app::gifts::Gifts>) -> Self {
        self.gifts = Some(gifts);
        self
    }

    /// Connects the baskets of orders (docs/specs/acquisitions/orders.md). Without it, or
    /// without the vendor registry, their pages answer 404.
    #[must_use]
    pub fn with_baskets(mut self, baskets: Arc<dyn elzevir_app::baskets::Baskets>) -> Self {
        self.baskets = Some(baskets);
        self
    }

    /// Connects vendors' invoices (docs/specs/acquisitions/receiving.md, items 1 to 9).
    /// Without it, or without the vendor registry, their pages answer 404.
    #[must_use]
    pub fn with_invoices(mut self, invoices: Arc<dyn elzevir_app::invoices::Invoices>) -> Self {
        self.invoices = Some(invoices);
        self
    }

    /// Connects the basket groups (docs/specs/acquisitions/orders.md, item 9). Without it,
    /// or without the baskets, their pages answer 404.
    #[must_use]
    pub fn with_basket_groups(
        mut self,
        groups: Arc<dyn elzevir_app::basket_groups::BasketGroups>,
    ) -> Self {
        self.basket_groups = Some(groups);
        self
    }

    /// Connects the lines of the baskets (docs/specs/acquisitions/orders.md, items 10 to
    /// 18). Without it, the baskets' pages list no lines and the line pages answer 404.
    #[must_use]
    pub fn with_order_lines(
        mut self,
        order_lines: Arc<dyn elzevir_app::order_lines::OrderLines>,
    ) -> Self {
        self.order_lines = Some(order_lines);
        self
    }

    /// Connects late order lines and their claims (docs/specs/acquisitions/late-orders.md).
    /// Without it, the late orders page answers 404.
    #[must_use]
    pub fn with_late_orders(
        mut self,
        late_orders: Arc<dyn elzevir_app::late_orders::LateOrders>,
    ) -> Self {
        self.late_orders = Some(late_orders);
        self
    }

    /// Connects what the public searched for and did not find
    /// (docs/specs/opac/searches-without-result.md). Without it the page answers 404.
    #[must_use]
    pub fn with_missed_searches(
        self,
        book: Arc<dyn elzevir_app::missed_searches::MissedSearchBook>,
    ) -> Self {
        // Connected once, when the server starts; a second one changes nothing.
        self.inner.missed_book.get_or_init(|| book);
        self
    }

    /// What the public searched for and did not find, when it is connected.
    fn missed_book(&self) -> Option<&Arc<dyn elzevir_app::missed_searches::MissedSearchBook>> {
        self.inner.missed_book.get()
    }

    /// Connects the library's lists (docs/specs/opac/lists.md). Without it their pages
    /// answer 404.
    #[must_use]
    pub fn with_library_lists(
        mut self,
        lists: Arc<dyn elzevir_app::record_lists::LibraryLists>,
    ) -> Self {
        // The OPAC bar links to the lists while one is published (item 12); a list that
        // cannot be read leaves the link out until the next change.
        let shown = elzevir_app::opac_lists::any_published(&*lists).unwrap_or(false);
        self.inner.i18n.set_public_lists(shown);
        self.library_lists = Some(lists);
        self
    }

    /// Connects patrons' own lists (docs/specs/opac/lists.md, items 15 to 20). Without them
    /// the account has no "My lists" and its pages answer 404.
    #[must_use]
    pub fn with_patron_lists(
        mut self,
        lists: Arc<dyn elzevir_app::patron_lists::PatronLists>,
    ) -> Self {
        self.patron_lists = Some(lists);
        self
    }

    /// Whether readers can sign in and keep their own lists, so that the OPAC offers
    /// "Save to a list" (docs/specs/opac/lists.md, item 19).
    pub(crate) fn keeps_patron_lists(&self) -> bool {
        self.has_accounts() && self.patron_lists.is_some()
    }

    /// Connects the pages' search index (docs/specs/interface/page-builder.md, item 34).
    /// Without it the OPAC search shows no "Library pages" box.
    #[must_use]
    pub fn with_page_index(mut self, index: Arc<dyn elzevir_app::page_search::PageIndex>) -> Self {
        self.pages = Some(index);
        self
    }

    /// Connects the acquisitions' search index (docs/specs/acquisitions/suggestions.md,
    /// item 25). Without it the worklist's search box finds suggestions by card number
    /// only.
    #[must_use]
    pub fn with_acquisitions_index(
        mut self,
        index: Arc<dyn elzevir_app::acquisition_search::AcquisitionIndex>,
    ) -> Self {
        self.acquisitions = Some(index);
        self
    }

    /// The patron categories the server's file takes no purchase suggestions from, where the
    /// library marked nothing (docs/specs/acquisitions/suggestions.md, item 5).
    #[must_use]
    pub fn with_suggestions_left_out(
        mut self,
        categories: std::collections::BTreeSet<elzevir_domain::patron::PatronCategoryId>,
    ) -> Self {
        self.suggestions_left_out = Arc::new(categories);
        self
    }

    /// The names the server's file writes for patron categories and branches, which the
    /// screens that rename them show (docs/specs/operations/system-health.md, item 12a).
    #[must_use]
    pub fn with_filed_names(mut self, names: Vec<elzevir_app::system_health::FiledName>) -> Self {
        self.filed_names = names.into();
        self
    }

    /// Whether the server's file has this name for a branch, or else for a patron category.
    pub(crate) fn in_the_file(&self, name: &str, branch: bool) -> bool {
        use elzevir_app::system_health::FiledNameOf;
        self.filed_names.iter().any(|filed| {
            filed.name == name && (filed.of == FiledNameOf::RegistrationBranch) == branch
        })
    }

    /// Whether patrons suggest purchases on the OPAC now (item 4 of the same).
    pub(crate) fn takes_suggestions(&self) -> bool {
        self.inner.i18n.portal().suggestions
    }

    /// Connects the covers of Instances (docs/specs/catalog/covers.md). Without them the
    /// pages show the placeholder and the covers page answers 404.
    #[must_use]
    pub fn with_covers(mut self, covers: Arc<dyn elzevir_app::covers::CoverLibrary>) -> Self {
        self.covers = Some(covers);
        self
    }

    /// Connects the hosts and parts of Instances (docs/specs/catalog/parts-and-host.md,
    /// items 19 and 20). Without them the canvas shows no "In:" and no parts.
    #[must_use]
    pub fn with_hosts(mut self, hosts: Arc<dyn elzevir_app::host_view::HostReader>) -> Self {
        self.hosts = Some(hosts);
        self
    }

    /// Connects the links between records (docs/specs/catalog/linking-entries.md, items 19
    /// to 21). Without them no screen shows the titles a serial had.
    #[must_use]
    pub fn with_links(mut self, links: Arc<dyn elzevir_app::linking::LinkReader>) -> Self {
        self.links = Some(links);
        self
    }

    /// Connects the loans and holds a block counts (docs/specs/catalog/listing.md, items
    /// 45m to 45o). Without it an Instance block says nothing of Circulation.
    #[must_use]
    pub fn with_record_use(
        mut self,
        reader: Arc<dyn elzevir_app::record_use::RecordUseReader>,
    ) -> Self {
        self.record_use = Some(reader);
        self
    }

    /// Connects the relations of the canvas's blocks (docs/specs/catalog/cord-list.md).
    /// Without them the list of cords does not exist.
    #[must_use]
    pub fn with_cords(mut self, cords: Arc<dyn elzevir_app::cords::CordReader>) -> Self {
        self.cords = Some(cords);
        self
    }

    /// Connects the network "Look for covers" asks (docs/specs/catalog/covers.md, item
    /// 33). Without it the covers page offers no search and its route answers 404.
    #[must_use]
    pub fn with_cover_finder(
        mut self,
        finder: Arc<dyn elzevir_app::cover_lookup::search::choices::CoverFinder>,
    ) -> Self {
        self.cover_finder = Some(finder);
        self
    }

    /// Connects the library's appearance (docs/specs/interface/appearance.md) and shows it
    /// on every page from now on. Without it the pages show Elzevir's brand and the
    /// appearance page answers 404.
    #[must_use]
    pub fn with_appearance(
        mut self,
        appearance: Arc<dyn elzevir_app::appearance::AppearanceSettings>,
    ) -> Self {
        appearance::refresh(&self, &*appearance);
        self.appearance = Some(appearance);
        self
    }

    /// Connects the list of possible duplicates (docs/specs/catalog/record-merge.md, section
    /// 11). Without it nobody is offered the page.
    #[must_use]
    pub fn with_record_duplicates(
        mut self,
        duplicates: Arc<dyn elzevir_app::record_duplicates::DuplicateRecordReader>,
    ) -> Self {
        self.record_duplicates = Some(duplicates);
        self
    }

    /// Connects the change of many records (docs/specs/catalog/record-batches.md, items 26
    /// to 33). Without it nobody is offered the page.
    #[must_use]
    pub fn with_record_batches(
        mut self,
        batches: Arc<dyn elzevir_app::record_batches::RecordBatchReader>,
    ) -> Self {
        self.batches.records = Some(batches);
        self
    }

    /// Connects the imports already made (docs/specs/catalog/undoing-an-import.md, items 28 to
    /// 35). Without it nobody is offered the list.
    #[must_use]
    pub fn with_past_imports(
        mut self,
        imports: Arc<dyn elzevir_app::import::past::PastImportReader>,
    ) -> Self {
        self.batches.imports.reader = Some(imports);
        self
    }

    /// Connects the catalog settings (docs/specs/catalog/automatic-barcodes.md, items 16
    /// to 18). Without them `elzevir.toml` gives the barcode format and the settings page
    /// answers 404.
    #[must_use]
    pub fn with_catalog_settings(
        mut self,
        settings: Arc<dyn elzevir_app::catalog_settings::CatalogSettingsStore>,
    ) -> Self {
        self.catalog_settings = Some(settings);
        self
    }

    /// Connects the rules of what the public does not see (docs/specs/catalog/
    /// opac-visibility.md, item 18). Without them, their page answers 404.
    #[must_use]
    pub fn with_opac_rules(
        mut self,
        rules: Arc<dyn elzevir_app::opac_rules::OpacRulesStore>,
    ) -> Self {
        self.opac_rules = Some(rules);
        self
    }

    /// Connects what the library expects of a record (docs/specs/catalog/quality-rules.md,
    /// item 12). Without it, its page answers 404.
    #[must_use]
    pub fn with_quality_rules(
        mut self,
        rules: Arc<dyn elzevir_app::quality_rules::QualityRulesStore>,
    ) -> Self {
        self.quality_rules = Some(rules);
        self
    }

    /// Connects the default values of a new record (docs/specs/catalog/record-creation.md,
    /// items 37 to 46). Without them, a new family starts as a printed book.
    #[must_use]
    pub fn with_record_defaults(
        mut self,
        defaults: Arc<dyn elzevir_app::record_defaults::RecordDefaultsStore>,
    ) -> Self {
        self.record_defaults = Some(defaults);
        self
    }

    /// The technical services as the library chose
    /// (docs/specs/operations/policy-choices.md, item 129).
    pub(crate) fn technical(&self) -> elzevir_domain::technical_policy::TechnicalPolicy {
        // A lock poisoned by a panic still holds a whole policy.
        self.technical
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Keeps what a request read of them.
    pub(crate) fn set_technical(&self, policy: elzevir_domain::technical_policy::TechnicalPolicy) {
        self.inner
            .i18n
            .set_field_help(policy.field_help_address().value.clone());
        *self
            .technical
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = policy;
    }

    /// Connects the circulation choices (docs/specs/operations/policy-choices.md, items 17
    /// to 21). Without them the choices page answers 404; the operations still resolve the
    /// policy in the store.
    #[must_use]
    pub fn with_circulation_settings(
        mut self,
        settings: Arc<dyn elzevir_app::circulation_settings::CirculationSettingsStore>,
    ) -> Self {
        // Storage that cannot answer now leaves the usual limits, until the next staff sign-in.
        if let Ok(policies) = settings.policies_in_force() {
            access_limits::set(&self, &policies.staff);
            self.set_technical(policies.technical);
        }
        self.circulation_settings = Some(settings);
        self
    }

    /// Connects the serial frequencies and numbering patterns
    /// (docs/specs/serials/frequencies-and-patterns.md). Without them their pages answer 404.
    #[must_use]
    pub fn with_serial_settings(
        mut self,
        serials: Arc<dyn elzevir_app::serials::SerialSettings>,
    ) -> Self {
        self.serials = Some(serials);
        self
    }

    /// Connects the serial subscriptions, their search index and their issues
    /// (docs/specs/serials/subscriptions.md and receiving.md), and the claims of late
    /// issues (late-issues.md). Without them their pages answer 404.
    #[must_use]
    pub fn with_subscriptions<S>(
        mut self,
        store: Arc<S>,
        index: Arc<dyn elzevir_app::subscription_search::SubscriptionIndex>,
    ) -> Self
    where
        S: elzevir_app::subscriptions::Subscriptions
            + elzevir_app::serial_issues::SerialIssues
            + elzevir_app::serial_claims::SerialClaims
            + elzevir_app::serial_alerts::SerialAlerts
            + elzevir_app::routing_lists::RoutingLists
            + elzevir_app::subscription_batches::SubscriptionBatches
            + 'static,
    {
        self.subscriptions = Some(Arc::clone(&store) as _);
        self.serial_claims = Some(Arc::clone(&store) as _);
        self.serial_alerts = Some(Arc::clone(&store) as _);
        self.routing_lists = Some(Arc::clone(&store) as _);
        self.subscription_batches = Some(Arc::clone(&store) as _);
        self.serial_issues = Some(store);
        self.subscription_index = Some(index);
        self
    }

    /// Connects the index of the Works with no Instance, which the staff search, the move
    /// dialog and the warnings read (docs/specs/catalog/moving.md, items 29 to 31).
    /// Without it they show only Works that have an Instance.
    #[must_use]
    pub fn with_lone_works(
        mut self,
        index: Arc<dyn elzevir_app::lone_works::LoneWorkIndex>,
    ) -> Self {
        self.lone_works = Some(index);
        self
    }

    /// Connects the staff profiles (docs/specs/operations/staff-profiles.md). Without them
    /// the profiles page answers 404.
    #[must_use]
    pub fn with_staff_profiles(
        mut self,
        profiles: Arc<dyn elzevir_app::staff_profiles::StaffProfiles>,
    ) -> Self {
        self.staff_profiles = Some(profiles);
        self
    }

    /// Connects the record of refused staff sign-ins (docs/specs/operations/staff-profiles.md,
    /// item 25). Without it the sign-in still counts and waits, and records nothing.
    #[must_use]
    pub fn with_sign_in_journal(
        mut self,
        journal: Arc<dyn elzevir_app::staff::SignInJournal>,
    ) -> Self {
        self.sign_in_journal = Some(journal);
        self
    }

    /// Connects the record of the sessions' active branches (docs/specs/operations/
    /// staff-profiles.md, items 50 to 55). Without it the header shows the active branch and
    /// offers no change, and every session starts at the first branch.
    #[must_use]
    pub fn with_active_branches(
        mut self,
        branches: Arc<dyn elzevir_app::staff::ActiveBranches>,
    ) -> Self {
        self.active_branches = Some(branches);
        self
    }

    /// Connects each account's own navigation (docs/specs/interface/personal-navigation.md).
    /// Without it every account sees the standard one and the page to change it is absent.
    #[must_use]
    pub fn with_staff_navigations(
        mut self,
        navigations: Arc<dyn elzevir_app::staff_navigation::StaffNavigations>,
    ) -> Self {
        self.staff_navigations = Some(navigations);
        self
    }

    /// Connects the trails of patrons and other entities (docs/specs/catalog/history.md,
    /// section 5). Without them their History pages answer 404.
    #[must_use]
    pub fn with_trail(mut self, reader: Arc<dyn elzevir_app::trail::TrailReader>) -> Self {
        self.trail = Some(reader);
        self
    }

    /// Connects the counts of pending work (interface spec, §22 items 14 and 19). Without
    /// them the module cards and the hub pages show no counts.
    #[must_use]
    pub fn with_pending(mut self, reader: Arc<dyn elzevir_app::pending::HubPending>) -> Self {
        self.pending = Some(reader);
        self
    }

    /// Connects the patron accounts of the OPAC (docs/specs/opac/patron-account.md).
    /// Without them the sign-in panel stays a placeholder and `/conta` answers 404.
    #[must_use]
    pub fn with_patron_accounts(
        mut self,
        accounts: Arc<dyn elzevir_app::patron_account::PatronAccounts>,
    ) -> Self {
        self.accounts = Some(accounts);
        self
    }

    /// Connects the patrons' requests to change their details
    /// (docs/specs/opac/patron-account.md, items 47 to 53). Without them `/conta/dados` and
    /// the staff list answer 404.
    #[must_use]
    pub fn with_detail_requests(
        mut self,
        details: Arc<dyn elzevir_app::patron_details::DetailRequests>,
    ) -> Self {
        self.details = Some(details);
        self
    }

    /// Connects the messages about and to a patron
    /// (docs/specs/circulation/patron-messages.md). Without them the record and the account
    /// show none, and their forms answer 404.
    #[must_use]
    pub fn with_patron_messages(
        mut self,
        messages: Arc<dyn elzevir_app::patron_messages::PatronMessages>,
    ) -> Self {
        self.messages = Some(messages);
        self
    }

    /// Connects the patrons' answers to the library's privacy policy
    /// (docs/specs/opac/privacy-policy-consent.md).
    #[must_use]
    pub fn with_policy_answers(
        mut self,
        answers: Arc<dyn elzevir_app::policy_answers::PolicyAnswers>,
    ) -> Self {
        self.consents.policy = Some(answers);
        self
    }

    /// Connects the renewal of the enrolment by the patron
    /// (docs/specs/circulation/self-renewal.md). Without it the account offers none.
    #[must_use]
    pub fn with_own_enrolments(
        mut self,
        enrolments: Arc<dyn elzevir_app::self_renewal::OwnEnrolments>,
    ) -> Self {
        self.own_enrolments = Some(enrolments);
        self
    }

    /// Connects the patrons' requests to erase their data
    /// (docs/specs/opac/patron-account.md, items 79 to 83). Without them the Privacy page
    /// does not offer it and the staff list has none.
    #[must_use]
    pub fn with_erasure_requests(
        mut self,
        erasures: Arc<dyn elzevir_app::patron_erasure::ErasureRequests>,
    ) -> Self {
        self.erasures = Some(erasures);
        self
    }

    /// Connects the changes of many patrons at once
    /// (docs/specs/circulation/patron-batches.md). Without them `/equipe/leitores/lotes`
    /// answers 404.
    #[must_use]
    pub fn with_patron_batches(
        mut self,
        batches: Arc<dyn elzevir_app::patron_batches::PatronBatches>,
    ) -> Self {
        self.batches.patrons = Some(batches);
        self
    }

    /// Connects the batches that change many call numbers
    /// (docs/specs/catalog/call-number.md, section 45). Without them their pages answer 404.
    #[must_use]
    pub fn with_call_batches(
        mut self,
        batches: Arc<dyn elzevir_app::call_batches::CallBatches>,
    ) -> Self {
        self.batches.call_numbers = Some(batches);
        self
    }

    /// Connects the signed-in patrons' own passwords
    /// (docs/specs/opac/patron-account.md, items 59 to 63). Without them
    /// `/conta/senha/trocar` answers 404.
    #[must_use]
    pub fn with_own_passwords(
        mut self,
        passwords: Arc<dyn elzevir_app::own_password::OwnPasswords>,
    ) -> Self {
        self.own_passwords = Some(passwords);
        self
    }

    /// Connects the messages about a patron's account
    /// (docs/specs/circulation/account-messages.md). Without them none is queued.
    #[must_use]
    pub fn with_account_messages(
        mut self,
        messages: Arc<dyn elzevir_app::account_messages::AccountMessages>,
    ) -> Self {
        self.account_messages = Some(messages);
        self
    }
}

impl AppState {
    /// Connects the institution's draft sources (docs/specs/catalog/capture-station.md).
    /// Without them the new family's form has no capture station and its routes answer 404.
    #[must_use]
    pub fn with_draft_sources(self, source: Arc<dyn elzevir_app::drafts::DraftSource>) -> Self {
        self.with_draft_sources_of(move |_| Arc::clone(&source))
    }

    /// As [`Self::with_draft_sources`], with the sources each operator chose
    /// (docs/specs/catalog/copy-cataloging.md, item 4a).
    #[must_use]
    pub fn with_draft_sources_of(
        mut self,
        sources: impl Fn(elzevir_app::staff::StaffId) -> Arc<dyn elzevir_app::drafts::DraftSource>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.drafts = Some(Arc::new(draft_station::Drafts::new(Arc::new(sources))));
        self
    }

    /// Connects the list of authorities that the top bar's Authorities scope opens
    /// (docs/specs/catalog/authorities.md, item 33). Without it the list answers 404 and
    /// the header has no Authorities scope.
    #[must_use]
    pub fn with_authority_lookup(
        mut self,
        lookup: Arc<dyn elzevir_app::authority_search::AuthorityLookup>,
    ) -> Self {
        self.authority_lookup = Some(lookup);
        self
    }

    /// Connects the authorities' export (docs/specs/catalog/authority-export.md, item 25).
    /// Without it the form and the file answer 404 and nothing links to them.
    #[must_use]
    pub fn with_authority_export(
        mut self,
        source: Arc<dyn elzevir_app::authority_export::AuthorityRecordSource + Send + Sync>,
    ) -> Self {
        self.authority_export = Some(Arc::new(authority_exporting::Exporter::new(source)));
        self
    }

    /// Connects the institution's authority sources
    /// (docs/specs/catalog/authority-sources.md, items 16 to 19). Without them the
    /// "+ Authority" form has no search and its route answers 404.
    #[must_use]
    pub fn with_authority_sources(
        self,
        source: Arc<dyn elzevir_app::authority_sources::AuthoritySource>,
    ) -> Self {
        self.with_authority_sources_of(move |_| Arc::clone(&source))
    }

    /// As [`Self::with_authority_sources`], with the sources each operator chose.
    #[must_use]
    pub fn with_authority_sources_of(
        mut self,
        sources: impl Fn(
            elzevir_app::staff::StaffId,
        ) -> Arc<dyn elzevir_app::authority_sources::AuthoritySource>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.authority_sources = Some(Arc::new(sources));
        self
    }

    /// Connects the printer of spine labels and patron cards (docs/specs/catalog/labels.md,
    /// docs/specs/circulation/patron-cards.md). Without it both answer 404.
    #[must_use]
    pub fn with_printer(mut self, printer: Arc<dyn elzevir_app::printing::Printer>) -> Self {
        self.printer = Some(printer);
        self
    }

    /// Connects the program that draws label plans, for the label design preview
    /// (docs/specs/catalog/labels.md, items 47 and 49). Without it the editor shows no
    /// preview.
    #[must_use]
    pub fn with_label_printer(
        mut self,
        printer: Arc<dyn elzevir_app::printing::LabelPrinter>,
    ) -> Self {
        self.label_printer = Some(printer);
        self
    }

    /// Connects the reports (docs/specs/operations/reports.md). Without them the reports
    /// page answers 404.
    #[must_use]
    pub fn with_reports(mut self, reader: Arc<dyn elzevir_app::reports::ReportReader>) -> Self {
        self.reports = Some(reader);
        self
    }
}

/// The patron pages kept outside `patron_routes`, which is at its length limit.
fn account_pages() -> Router<AppState> {
    opac_password_change::routes()
        .merge(opac_self_renewal::routes())
        .merge(opac_privacy::routes())
        .merge(opac_virtual_card::routes())
        .merge(opac_discharges::routes())
        .route(discharge_check::PATH, get(discharge_check::page))
        .merge(policy_consent::routes())
        .route(
            "/conta/historico/exportar",
            get(opac_reading_history::export),
        )
        .route("/conta/reservas/historico", get(opac_ended_holds::page))
        .route("/conta/mensagens", post(patron_messages::read))
        .route(
            "/equipe/leitores/{id}/autocadastro",
            post(waiting_registrations::accept),
        )
}

/// All routes, with security headers on every response, each answered in the language of
/// whoever asks (docs/specs/opac/language.md).
pub fn router(state: AppState) -> Router {
    opac_language::answered(state, routes)
}

/// All routes, answered in the language of `state`.
fn routes(state: AppState) -> Router {
    let routes = Router::new()
        .route("/", get(opac::home))
        .merge(opac_search_suggestions::routes())
        .merge(repository::routes())
        .merge(repository_staff::routes(&state))
        .route("/record/{id}", get(opac::record))
        .merge(koha_addresses::routes())
        .merge(record_data::routes())
        .route("/oai", get(oai::get).post(oai::post))
        .route("/sru", get(sru::get).post(sru::post))
        .route("/equipe/barra", get(staff_bar::bar))
        .route(bar_suggestions::PATH, get(bar_suggestions::suggest))
        .route(
            "/equipe/busca",
            get(staff_bar::search).post(staff_bar::submit),
        )
        .route("/equipe", get(staff::home))
        .route("/equipe/acervo", get(catalog::catalog))
        .route("/equipe/acervo/contagem", get(advanced_panel::count))
        .merge(report_studio::routes().merge(last_patrons::routes()))
        .route("/equipe/leitores", get(patrons::search))
        .route(patron_suggestions::PATH, get(patron_suggestions::suggest))
        .route("/equipe/leitores/carteirinhas", get(patron_cards::print))
        .route(
            "/equipe/leitores/categorias",
            get(patrons::categories).post(patrons::change_category),
        )
        .route(
            "/equipe/leitores/novo",
            get(patron_form::new_patron).post(patron_form::add_patron),
        )
        .route(
            "/equipe/leitores/{id}/editar",
            get(patron_form::edit_patron).post(patron_form::update_patron),
        )
        .route("/equipe/acervo/lote/exemplares", post(batch::change_items))
        .route("/equipe/acervo/listas", post(batch::change_list))
        .route(saved_searches::SAVED_SEARCHES, post(saved_searches::change))
        .merge(suggesting::routes())
        .merge(detail_lines::routes())
        .merge(editing::identifier_routes())
        .merge(shelf_routes())
        .merge(item_batches::routes())
        .merge(capture_station::routes())
        .route(
            "/equipe/acervo/nova",
            get(new_record::new_family).post(creating::create_family),
        )
        .merge(item_grid_routes())
        .route(
            "/equipe/acervo/instancia/{id}/nova",
            get(new_record::new_instance),
        )
        .route(
            "/equipe/acervo/obra/{id}/nova-instancia",
            get(new_record::new_instance_of_work),
        )
        .route("/equipe/acervo/obra/{id}", post(editing::edit_work))
        .route(
            "/equipe/acervo/obra/{id}/historico",
            get(history::work_history),
        )
        .route(
            "/equipe/acervo/instancia/{id}/historico",
            get(history::instance_history),
        )
        .route("/equipe/acervo/obras", post(creating::create_work))
        .route(
            "/equipe/acervo/obra/{id}/instancias",
            post(creating::create_instance),
        )
        .route(
            "/equipe/acervo/instancia/{id}",
            post(editing::edit_instance),
        )
        .route("/equipe/acervo/matriz/{id}", post(editing::edit_hub))
        .route(
            "/equipe/acervo/matriz/{id}/campos",
            get(described::hub_form),
        )
        .route("/equipe/acervo/exemplar/{id}", post(editing::edit_item))
        .route(
            "/equipe/acervo/exemplar/{id}/campos",
            get(described::item_form),
        )
        .merge(staff_session_routes())
        .merge(assets::routes())
        .merge(export_routes())
        .merge(block_routes())
        .merge(board_routes())
        .merge(content_routes())
        .merge(suggestion_routes().merge(purchase_routes::invoice_pages()))
        .merge(appearance_routes())
        .merge(patron_routes().merge(account_pages()))
        .merge(admin_routes().merge(source_servers::routes()))
        .merge(authority_routes::routes())
        .merge(importing::routes())
        .merge(circulation::routes())
        .merge(api::routes());
    layered(routes, state)
}

/// The inventory, by lists of barcodes and at the shelf, and the Items as a list.
fn shelf_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/inventario",
            get(inventory::form).post(inventory::read),
        )
        .merge(shelf_inventory::routes())
        .merge(items_found::routes())
}

fn item_grid_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/instancia/{id}/exemplares",
            get(items::item_grid).post(items::save_items),
        )
        .route(
            "/equipe/acervo/instancia/{id}/exemplares/chamada",
            post(items::preview),
        )
        .route(
            "/equipe/acervo/instancia/{id}/exemplares/chamada/vigente",
            post(items::current),
        )
}

/// What runs around every route: the site blocks follow the library's day, a staff page
/// gets its header, and every answer gets the page headers.
fn layered(routes: Router<AppState>, state: AppState) -> Router {
    routes
        // Closest to the routes: an address of a module that is off then passes through
        // the rest like one that never existed.
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            modules::gate,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            patron_sight::gate,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            policy_consent::gate,
        ))
        // Before the policy: whoever set the password must not answer for the patron.
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            opac_password_change::gate,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            opac_closed::gate,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            opac_maintenance::gate,
        ))
        // Inside the header's layer, so the pages it writes get the header too.
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            refusal::explain,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            staff_bar::draw_header,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            contents_shown::keep_site_day,
        ))
        .layer(axum::middleware::from_fn(security::keep_private))
        .layer(axum::middleware::map_response_with_state(
            state.clone(),
            security::page_headers,
        ))
        .with_state(state)
}

/// Staff session endpoints and the help bound to the current session.
fn staff_session_routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/login", get(staff::login_form).post(staff::log_in))
        .route("/equipe/logout", post(staff::log_out))
        .route("/equipe/unidade", post(active_branch::change))
        .merge(service::routes())
        .merge(staff_preferences::routes())
        .merge(list_views::routes())
        .merge(own_items::routes())
        .route(
            personal_nav::PATH,
            get(personal_nav::page).post(personal_nav::save),
        )
        .route("/equipe/ia/ajuda/{topic}", get(contextual_help::help))
        .route(
            "/equipe/ia/pesquisa",
            post(contextual_help::discovery).layer(axum::extract::DefaultBodyLimit::max(2048)),
        )
        .route(
            "/equipe/ia/pistas",
            post(contextual_help::clues).layer(axum::extract::DefaultBodyLimit::max(1024)),
        )
        .merge(assistant::routes())
}

/// The patron's side of the OPAC and the staff setting their password
/// (docs/specs/opac/patron-account.md).
fn patron_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/leitores/{id}/fiadores",
            get(patron_guarantors::form).post(patron_guarantors::save),
        )
        .route(
            "/equipe/leitores/{id}/fiadores/visao",
            post(patron_guarantors::set_view),
        )
        .route(
            "/equipe/leitores/campos",
            get(patron_fields::page).post(patron_fields::change),
        )
        .route(
            "/equipe/leitores/planilha",
            get(patron_sheet::page).merge(post(patron_sheet::import).layer(
                axum::extract::DefaultBodyLimit::max(patron_sheet::MAX_SHEET_UPLOAD),
            )),
        )
        .merge(patron_batches::routes())
        .merge(call_batches::routes())
        .merge(spine_labels::routes())
        .route("/idioma", post(opac_language::choose))
        .route("/conta", get(opac_account::account))
        .route("/conta/renovar", post(opac_account::renew))
        .merge(opac_holds::routes())
        .merge(opac_any_edition::routes())
        .merge(opac_hold_pickup::routes())
        .merge(opac_loan_note::routes())
        .merge(loan_notes::routes())
        .merge(return_claims::routes())
        .merge(discharges::routes())
        .route("/conta/historico", opac_reading_history::routes())
        .route("/conta/avisos", post(due_notices::set_own_due_notices))
        .route("/conta/renovacao", post(due_notices::set_own_auto_renew))
        .route("/conta/fiadores", post(opac_account::set_guarantor_view))
        .merge(visitor_suggestions::routes())
        .route("/conta/sugestoes", get(opac_suggestions::list))
        .route(
            "/conta/sugestoes/nova",
            get(opac_suggestions::new_form).post(opac_suggestions::create),
        )
        .route(
            "/conta/sugestoes/{id}/remover",
            post(opac_suggestions::delete),
        )
        .route(
            "/conta/dados",
            get(patron_details::own_details).post(patron_details::ask_details),
        )
        .merge(patron_details::staff_routes())
        .merge(self_renewal::routes())
        .merge(category_ages::routes())
        .route(
            "/conta/entrar",
            get(patron_login::login_form).post(patron_login::log_in_patron),
        )
        .route("/conta/sair", post(patron_login::log_out_patron))
        .route(
            "/conta/senha",
            get(patron_recovery::ask_form).post(patron_recovery::ask),
        )
        .route(
            "/conta/senha/nova",
            get(patron_recovery::new_form).post(patron_recovery::choose),
        )
        .route(
            "/conta/cadastro",
            get(patron_registration::form).post(patron_registration::register),
        )
        .route(
            "/conta/cadastro/confirmar",
            get(patron_registration::confirm_form).post(patron_registration::confirm),
        )
        .route(
            "/equipe/leitores/{id}/senha",
            post(patron_password::set_password),
        )
        .route(
            "/equipe/leitores/{id}/avisos",
            post(due_notices::set_due_notices),
        )
        .route(
            "/equipe/leitores/{id}/renovacao",
            post(due_notices::set_auto_renew),
        )
        .route(
            "/equipe/leitores/{id}/anonimizar",
            post(patron_privacy::anonymize),
        )
        .route("/equipe/leitores/{id}/apagar", post(patron_privacy::delete))
        .route(
            "/equipe/leitores/{id}/exportar",
            post(patron_privacy::export),
        )
}

/// The notice board's form (docs/specs/interface/noticeboard.md, item 7).
fn board_routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/mural", post(board::add_note))
        .route("/equipe/mural/nova", get(board::new_note))
        .route("/equipe/mural/chegadas", post(board::arrivals_seen))
        .route(
            "/equipe/mural/{id}",
            get(board::edit_note).post(board::update_note),
        )
        .route("/equipe/mural/{id}/remover", post(board::remove_note))
}

/// The pages of the policy choices (docs/specs/operations/policy-choices.md, items 17 to 21
/// and 89).
fn choice_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/admin/escolhas",
            get(circulation_choices::form).post(circulation_choices::save),
        )
        .route(
            "/equipe/admin/escolhas/do-arquivo",
            post(circulation_choices::bring),
        )
        .route(
            "/equipe/admin/escolhas/excecao",
            post(circulation_choices::save_exception),
        )
        .route("/equipe/admin/escolhas/matriz", get(block_matrix::matrix))
        .route(
            "/equipe/admin/escolhas/motivos",
            get(exception_reasons::reasons).post(exception_reasons::change),
        )
}

/// The appearance page (docs/specs/interface/appearance.md, item 6) and the catalog
/// settings page (docs/specs/catalog/automatic-barcodes.md, item 17), the library's
/// settings kept in the database.
fn appearance_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/admin/catalogo",
            get(catalog_settings::form).post(catalog_settings::save),
        )
        .route(
            "/equipe/admin/lixeira",
            get(bin_period::form).post(bin_period::change),
        )
        .merge(choice_routes())
        .route(
            "/equipe/admin/catalogo/chamada",
            post(catalog_settings::profile),
        )
        .route(
            "/equipe/admin/catalogo/tabela/previa",
            post(catalog_settings::preview_table),
        )
        .route(
            "/equipe/admin/catalogo/tabela/revisao",
            post(author_tables::review),
        )
        .route(
            "/equipe/admin/catalogo/tabela/publicar",
            post(author_tables::publish),
        )
        .route(
            "/equipe/admin/catalogo/tabela/reverter",
            post(author_tables::rollback),
        )
        .route(
            "/equipe/admin/visibilidade",
            get(opac_rules::form).post(opac_rules::change),
        )
        .route(
            "/equipe/admin/visibilidade/a-caminho",
            post(opac_on_order::change),
        )
        .route(missed_days::PATH, post(missed_days::change))
        .route(
            "/equipe/admin/qualidade",
            get(quality_rules::form).post(quality_rules::change),
        )
        .route(
            "/equipe/admin/aparencia",
            get(appearance::form).post(appearance::save),
        )
        .route(
            "/equipe/admin/aparencia/logo",
            post(appearance::send_logo).layer(axum::extract::DefaultBodyLimit::max(
                appearance::MAX_LOGO_UPLOAD,
            )),
        )
        .route(
            "/equipe/admin/aparencia/logo/remover",
            post(appearance::remove_logo),
        )
        .route(
            "/equipe/admin/aparencia/fundo",
            post(appearance_images::choose_background),
        )
        .route(
            "/equipe/admin/aparencia/fundo/imagem",
            post(appearance_images::send_background).layer(axum::extract::DefaultBodyLimit::max(
                appearance_images::MAX_BACKGROUND_UPLOAD,
            )),
        )
        .route(
            "/equipe/admin/aparencia/fundo/imagem/remover",
            post(appearance_images::remove_background),
        )
        .route(
            "/equipe/admin/aparencia/icone",
            post(appearance_images::send_icon).layer(axum::extract::DefaultBodyLimit::max(
                appearance_images::MAX_ICON_UPLOAD,
            )),
        )
        .route(
            "/equipe/admin/aparencia/icone/remover",
            post(appearance_images::remove_icon),
        )
        .merge(language_settings::routes())
        .merge(form_settings::routes())
        .merge(discovery::routes())
        .merge(record_reports::routes())
        .merge(staff_report::routes())
        .merge(carousel_settings::routes())
}

/// The serials settings pages (docs/specs/serials/frequencies-and-patterns.md, item 16).
fn serial_routes() -> Router<AppState> {
    use serials::{
        claims, expiry, frequencies, history, issue_actions, issues, patterns, receive, renewal,
        subscription_form, subscription_page, subscriptions,
    };
    Router::new()
        .route("/equipe/periodicos/assinaturas", get(subscriptions::list))
        .route(expiry::WORKLIST, get(expiry::worklist))
        .route(
            "/equipe/periodicos/reclamacoes",
            get(claims::page).post(claims::claim),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/fasciculos",
            get(issues::page).post(issue_actions::act),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/receber",
            get(receive::form).post(receive::save),
        )
        .route(
            "/equipe/periodicos/assinaturas/nova",
            get(subscription_form::new_form).post(subscription_form::create),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}",
            get(subscription_page::page),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/editar",
            get(subscription_form::edit_form).post(subscription_form::update),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/apagar",
            post(subscription_page::delete),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/historico",
            get(history::form).post(history::save),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/renovar",
            get(renewal::form).post(renewal::save),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/encerrar",
            post(renewal::close),
        )
        .route(
            "/equipe/periodicos/assinaturas/{id}/reabrir",
            post(renewal::reopen),
        )
        .route(
            "/equipe/acervo/instancia/{id}/assinaturas",
            get(serials::instance_subscriptions::dialog),
        )
        // The OPAC's issues of a record (history-and-alerts.md, item 11).
        .route(
            "/record/{id}/issues",
            get(serials::opac_subscriptions::issues_page),
        )
        .route(
            "/equipe/periodicos/frequencias",
            get(serials::frequency_list).post(frequencies::create),
        )
        .route(
            "/equipe/periodicos/frequencias/nova",
            get(frequencies::new_form),
        )
        .route(
            "/equipe/periodicos/frequencias/{id}",
            get(frequencies::edit_form).post(frequencies::update),
        )
        .route(
            "/equipe/periodicos/frequencias/{id}/acao",
            post(serials::frequency_action),
        )
        .route(
            "/equipe/periodicos/frequencias/{id}/apagar",
            post(serials::frequency_delete),
        )
        .route(
            "/equipe/periodicos/padroes",
            get(serials::pattern_list).post(patterns::create),
        )
        .route("/equipe/periodicos/padroes/nova", get(patterns::new_form))
        .route(
            "/equipe/periodicos/padroes/{id}",
            get(patterns::edit_form).post(patterns::update),
        )
        .route(
            "/equipe/periodicos/padroes/{id}/acao",
            post(serials::pattern_action),
        )
        .route(
            "/equipe/periodicos/padroes/{id}/apagar",
            post(serials::pattern_delete),
        )
        // The OPAC's alerts of new issues (history-and-alerts.md, items 20 and 21).
        .merge(serials::opac_alerts::routes())
        // Staff remove a patron's request (history-and-alerts.md, item 22).
        .merge(serials::staff_alerts::routes())
        // A subscription's routing list (routing-lists.md, items 8 to 10).
        .merge(serials::routing::routes())
        .merge(serials::routing_patron::routes())
}

/// The pages of purchase suggestions (docs/specs/acquisitions/suggestions.md).
/// What staff do to a whole basket: close, reopen and send its order
/// (docs/specs/acquisitions/orders.md, items 5, 6 and 8).
fn basket_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/aquisicao/orcamentos/{id}/mover-linhas",
            get(budget_line_move::show).post(budget_line_move::save),
        )
        .route(
            "/equipe/aquisicao/linhas/copiar",
            get(order_line_copy::show).post(order_line_copy::copy),
        )
        // The lines that buy a record, from its block in the catalog (orders.md, item 24).
        .route(
            "/equipe/acervo/instancia/{id}/pedidos",
            get(record_order_lines::dialog),
        )
        .route("/equipe/aquisicao/cestas/{id}/fechar", post(baskets::close))
        .route(
            "/equipe/aquisicao/cestas/{id}/reabrir",
            post(baskets::reopen),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/enviar",
            post(basket_order_mail::send_order),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/apagar",
            post(basket_deletion::delete),
        )
        .route(
            "/equipe/aquisicao/linhas/{id}/cancelar",
            post(order_line_cancel::cancel),
        )
        .route(
            "/equipe/aquisicao/linhas/{id}/transferir",
            get(order_line_transfer::show).post(order_line_transfer::transfer),
        )
        .route(
            order_cancel_reasons::PAGE,
            get(order_cancel_reasons::show).post(order_cancel_reasons::change),
        )
        .merge(purchase_routes::basket_group_pages())
        .merge(order_sheet_models::routes())
        .merge(purchase_ports::routes())
}

fn suggestion_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/aquisicao/moedas",
            get(currencies::list).post(currencies::save),
        )
        .route("/equipe/aquisicao/moedas/apagar", post(currencies::delete))
        .merge(donors::routes())
        .merge(gifts::routes())
        .route("/equipe/aquisicao/fornecedores", get(vendors::list))
        .route(
            payment_methods::PAGE,
            get(payment_methods::show).post(payment_methods::change),
        )
        .route(
            "/equipe/aquisicao/fornecedores/novo",
            get(vendors::new).post(vendors::add),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}",
            get(vendors::show).post(vendors::save),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}/apagar",
            post(vendors::delete),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}/contratos",
            get(vendor_contracts::show).post(vendor_contracts::change),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}/cestas",
            get(baskets::list),
        )
        .route(
            "/equipe/aquisicao/fornecedores/{id}/cestas/nova",
            get(baskets::new).post(baskets::add),
        )
        .route("/equipe/aquisicao/cestas", get(baskets::home))
        .route(
            "/equipe/aquisicao/cestas/{id}",
            get(baskets::show).post(baskets::save),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/usuarios",
            post(baskets::users),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/linhas/nova",
            get(order_line_pages::new).post(order_line_pages::add),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/linhas/arquivo",
            get(order_file_page::show).post(order_file_page::make),
        )
        .route("/equipe/aquisicao/linhas", get(order_line_search::search))
        .route(
            "/equipe/aquisicao/linhas/{id}",
            get(order_line_pages::show).post(order_line_pages::save),
        )
        .route(
            "/equipe/aquisicao/linhas/{id}/remover",
            post(order_line_pages::remove),
        )
        .route(
            "/equipe/aquisicao/orcamentos",
            get(budgets::list).post(budgets::save),
        )
        .route("/equipe/aquisicao/orcamentos/travar", post(budgets::lock))
        .route("/equipe/aquisicao/orcamentos/apagar", post(budgets::delete))
        .route(
            "/equipe/aquisicao/orcamentos/{id}",
            get(funds::show).post(funds::save),
        )
        .route(
            "/equipe/aquisicao/orcamentos/{id}/apagar",
            post(funds::delete),
        )
        .route(
            "/equipe/aquisicao/orcamentos/{id}/copiar",
            get(budget_copy::show).post(budget_copy::save),
        )
        .route(
            "/equipe/aquisicao/motivos",
            get(purchase_suggestions::reasons).post(purchase_suggestions::change),
        )
        .route(
            "/equipe/aquisicao/sugestoes",
            get(suggestion_worklist::worklist).post(suggestion_worklist::change),
        )
        .route(
            "/equipe/aquisicao/sugestoes/nova",
            get(purchase_suggestions::new_form).post(purchase_suggestions::create),
        )
        .route(
            "/equipe/aquisicao/sugestoes/{id}",
            get(suggestion_page::edit_form).post(suggestion_page::save),
        )
        .merge(basket_routes())
        .merge(late_orders::routes())
}

/// The staff pages of the news and pages (docs/specs/interface/news-and-pages.md, item 8),
/// and the library's lists, in the staff pages and the OPAC (docs/specs/opac/lists.md,
/// items 9 and 12).
fn content_routes() -> Router<AppState> {
    Router::new()
        .merge(library_lists::routes())
        .merge(own_lists::routes())
        .merge(own_list_adding::routes())
        .merge(branch_pages::routes())
        .merge(opac_several_holds::routes())
        .merge(own_list_invitation::routes())
        .merge(opac_lists::routes())
        .merge(popular::routes())
        .merge(page_problems::routes())
        .merge(next_shelf::routes())
        .merge(full_text::routes())
        .merge(title_elsewhere::routes())
        .merge(search_feed::routes())
        .merge(cite_page::routes())
        .route(
            "/equipe/conteudo",
            get(contents::list).post(contents::create),
        )
        .route("/equipe/conteudo/nova", get(contents::new_form))
        .route("/equipe/conteudo/previa", post(contents::preview))
        .route(
            "/equipe/conteudo/previa/quadro",
            get(contents::preview_frame),
        )
        .route(
            "/equipe/conteudo/imagem",
            post(content_media::upload).layer(axum::extract::DefaultBodyLimit::max(
                content_media::MAX_IMAGE_UPLOAD,
            )),
        )
        .route("/media/{id}", get(content_media::media))
        .route("/capa/{id}", get(covers::image))
        .route("/capa/{id}/miniatura", get(covers::thumbnail))
        .route(
            "/equipe/acervo/instancia/{id}/capas",
            get(covers::list)
                .post(covers::upload)
                .layer(axum::extract::DefaultBodyLimit::max(
                    covers::MAX_COVER_UPLOAD,
                )),
        )
        .route(
            "/equipe/acervo/instancia/{id}/capas/procurar",
            get(cover_choices::look).post(cover_choices::choose),
        )
        .route(
            "/equipe/acervo/instancia/{id}/capas/endereco/remover",
            post(covers::remove_link),
        )
        .route(
            "/equipe/acervo/instancia/{id}/capas/{cover}/remover",
            post(covers::remove),
        )
        .route(
            "/equipe/acervo/instancia/{id}/capas/{cover}/principal",
            post(covers::make_main),
        )
        .route(
            "/equipe/conteudo/{id}",
            get(contents::edit_form).post(contents::update),
        )
        .route("/equipe/conteudo/{id}/remover", post(contents::remove))
        .merge(content_translation::routes())
        .route("/equipe/conteudo/{id}/estado", post(contents::set_state))
        .route("/equipe/conteudo/{id}/duplicar", post(contents::duplicate))
        .route("/equipe/conteudo/{id}/ver", get(contents::view))
        .route(
            "/equipe/conteudo/{id}/versoes/{version}",
            get(content_history::view),
        )
        .route("/equipe/noticia/{id}", get(contents_shown::staff_news))
        .route("/equipe/pagina/{address}", get(contents_shown::staff_page))
        .route("/news", get(contents_shown::opac_news_list))
        .route("/news/{id}", get(contents_shown::opac_news))
        .route("/page/{address}", get(contents_shown::opac_page))
        .route("/cgi-bin/koha/opac-page.pl", get(contents_shown::koha_page))
        .route(
            opac_closed::KOHA_RESTRICTED_PAGE,
            get(contents_shown::koha_restricted_page),
        )
        .route("/cgi-bin/koha/opac-main.pl", get(contents_shown::koha_news))
}

/// The records as files: MARC, BIBFRAME and the citation formats, for the staff and the
/// OPAC, and the settings of printed labels and cards.
fn export_routes() -> Router<AppState> {
    Router::new()
        .merge(print_adjustments::routes())
        .route("/record/{id}/export", get(citation::opac))
        .route("/equipe/acervo/lote/marc", get(batch::export_marc))
        .route("/equipe/acervo/lote/etiquetas", get(batch::spine_labels))
        .route(
            "/equipe/acervo/instancia/{id}/marc",
            get(catalog::export_marc),
        )
        .route(
            "/equipe/acervo/instancia/{id}/bibframe",
            get(catalog::export_bibframe),
        )
        .route(
            "/equipe/acervo/instancia/{id}/citacao",
            get(citation::staff),
        )
        .route(
            "/equipe/acervo/instancia/{id}/ficha",
            get(citation::card_dialog),
        )
        .route(
            "/equipe/acervo/instancia/{id}/ficha.pdf",
            get(citation::card_pdf),
        )
}

/// The read-only fields of a Work or Instance block: in the overview and on focus.
fn block_routes() -> Router<AppState> {
    Router::new()
        .merge(block_deletion::routes())
        .merge(record_merging::routes())
        .merge(record_batches::routes())
        .merge(record_batches_done::routes())
        .merge(past_imports::routes())
        .merge(record_templates::routes())
        .merge(record_duplicates::routes())
        .merge(bin_pages::routes())
        .merge(titles_to_catalog::routes())
        .merge(missed_searches::routes())
        .merge(desk_records::routes())
        .merge(cash::routes())
        .merge(courses::routes())
        .merge(courses::portal::routes())
        .merge(interlibrary::routes())
        .merge(offline::routes())
        .merge(record_defaults::routes())
        .merge(harvest_sets::routes())
        .merge(self_check_terminals::routes())
        .merge(module_pages::routes())
        .merge(library_people::routes())
        .merge(library_profile::routes())
        .merge(undoing::routes())
        .merge(draft_comparing::routes())
        .merge(family_deletion::routes())
        .merge(record_deletion::routes())
        .route(
            "/equipe/acervo/instancia/{id}/campos",
            get(record_fields::record_fields),
        )
        .route("/equipe/acervo/cordas/{block}", get(cords::show))
        .route(
            "/equipe/acervo/cordas/{block}/papel",
            post(cords::give_role),
        )
        .route(
            "/equipe/acervo/instancia/{id}/partes",
            get(host_parts::dialog),
        )
        .route(
            "/equipe/acervo/instancia/{id}/resumo",
            get(card_summary::card_summary),
        )
        .route(
            "/equipe/acervo/instancia/{id}/nova-obra",
            get(new_work::new_work),
        )
        .route(
            "/equipe/acervo/obra/{id}/obras",
            post(new_work::create_work),
        )
        .route(
            "/equipe/acervo/instancia/{id}/exemplares/{item}/exclusao",
            post(item_delete::delete_item),
        )
        .route(
            "/equipe/acervo/exemplar/{id}/mover",
            get(item_move::dialog).post(item_move::move_item),
        )
        .route(
            "/equipe/acervo/instancia/{id}/mover",
            get(instance_move::dialog).post(instance_move::move_instance),
        )
        .route(
            "/equipe/acervo/instancia/{id}/obra-principal",
            get(host_choice::dialog),
        )
        .route(
            "/equipe/acervo/nova/obra-principal",
            get(host_choice::new_dialog),
        )
        .route(
            "/equipe/acervo/matriz/{id}/serie",
            get(hub_series::dialog).post(hub_series::hub_to_series),
        )
}

/// Administration: memory report, registries, staff profiles, circulation rules and calendars.
fn admin_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/admin/ia",
            get(ai_settings::page)
                .post(ai_settings::save)
                .layer(axum::extract::DefaultBodyLimit::max(1024)),
        )
        .route(
            ai_usage::PATH,
            get(ai_usage::page)
                .post(ai_usage::save)
                .layer(axum::extract::DefaultBodyLimit::max(1024)),
        )
        .merge(ai_center::routes().layer(axum::extract::DefaultBodyLimit::max(16 * 1024)))
        .merge(own_key::routes().layer(axum::extract::DefaultBodyLimit::max(16 * 1024)))
        .merge(tasks::routes())
        .merge(system_health::routes())
        .merge(loan_simulator::routes())
        .merge(library_configuration::routes())
        .merge(what_changed::routes())
        .merge(serial_routes())
        .merge(serials::batches::routes())
        .merge(serials::cover::routes())
        .route("/equipe/admin", get(hub_pages::administration))
        .route(hub_pages::PATH, get(hub_pages::hub))
        .route(system_map::PATH, get(system_map::page))
        .route("/equipe/admin/memory", get(staff::memory))
        .route(
            "/equipe/admin/calendario",
            get(calendar::calendar).post(calendar::change_calendar),
        )
        .route(
            "/equipe/admin/calendario/horario",
            post(calendar::set_hours),
        )
        .route(
            "/equipe/admin/regras",
            get(circulation_rules::rules).post(circulation_rules::set_rules),
        )
        .route(
            "/equipe/admin/regras/perda",
            post(circulation_rules::set_loss_charge),
        )
        .route(koha_switch::PATH, get(koha_switch::page))
        .route(
            "/equipe/admin/troca-koha/aceite",
            post(koha_switch::preview::accept),
        )
        .merge(notice_rules::routes())
        .route(
            "/equipe/admin/cadastros",
            get(registries::registries).post(registries::change_registry),
        )
        .route(
            "/equipe/admin/perfis",
            get(staff_profiles::profiles).post(staff_profiles::change),
        )
        .route(
            "/equipe/admin/perfis/contas/{id}",
            get(staff_account::page).post(staff_account::change),
        )
        .route(
            "/equipe/admin/perfis/contas/{id}/alcance",
            post(staff_account::change_reach),
        )
}

/// Renders a template, or answers 500 without leaking the error to the visitor.
fn render(page: &impl Template) -> Response {
    match page.render() {
        Ok(html) => Html(html).into_response(),
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal error").into_response(),
    }
}

#[cfg(test)]
mod search_slot_tests {
    use super::search_slots;

    #[test]
    fn three_searches_for_every_two_cores_rounded_up() {
        assert_eq!(search_slots(0), 2);
        assert_eq!(search_slots(1), 2);
        assert_eq!(search_slots(2), 3);
        assert_eq!(search_slots(4), 6);
        assert_eq!(search_slots(16), 24);
        assert_eq!(search_slots(usize::MAX), usize::MAX);
    }
}
