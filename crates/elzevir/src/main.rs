// SPDX-License-Identifier: GPL-3.0-or-later
//! Elzevir entry point: one binary, several roles (`serve`, `staff`, `import`, `export`,
//! and later `worker` and `panel`).
#![expect(
    clippy::print_stderr,
    reason = "the command line reports errors on the terminal"
)]

mod access_config;
mod addresses;
mod admin;
mod age_run;
mod as_owner;
mod authority_accents_cli;
mod authority_export_cli;
mod auto_renew_koha_cli;
mod background;
mod backup_archive;
mod backup_cli;
mod backup_leftovers;
mod backup_retries;
mod bin_purge_run;
mod cancellation;
mod catalog_cli;
mod clock_watch;
mod cloud;
mod cloud_cli;
mod cloud_plans;
mod config;
mod cover_finder;
mod cover_run;
mod covers_config;
mod database_check;
mod deleted_data;
mod designation_run;
mod desk_day_cli;
mod desktop;
mod diagnostic_logs;
mod diagnostics;
mod discovery_run;
mod draft_search;
mod due_notices_koha_cli;
mod edi_run;
mod edi_servers;
mod embargo_run;
mod export_output;
mod failure_log;
mod file_owner;
mod first_use;
mod harvest_run;
mod health;
mod health_page;
mod host_jobs;
mod http_client;
mod import_batch_cli;
mod import_batches;
mod import_config;
mod import_expiry_run;
mod import_harvest_cli;
mod import_service;
mod indexes;
mod init;
mod installation;
mod institution_repository;
mod koha_appearance_cli;
mod koha_attributes_cli;
mod koha_authorities_cli;
mod koha_baskets_cli;
mod koha_bookings_cli;
mod koha_budgets_cli;
mod koha_card_batches_cli;
mod koha_card_layouts_cli;
mod koha_cash_cli;
mod koha_codes;
mod koha_contents_cli;
mod koha_courses_cli;
mod koha_covers_cli;
mod koha_currencies_cli;
mod koha_dump_id;
mod koha_edi_cli;
mod koha_guarantors_cli;
mod koha_harvest_servers_cli;
mod koha_home_delivery_cli;
mod koha_interlibrary_cli;
mod koha_invoice_files_cli;
mod koha_invoices_cli;
mod koha_issues_cli;
mod koha_kits_cli;
mod koha_label_batches_cli;
mod koha_left_behind_cli;
mod koha_letters_cli;
mod koha_lists_cli;
mod koha_migration_cli;
mod koha_oai_sets_cli;
mod koha_online_cli;
mod koha_opac_rules_cli;
mod koha_order_claims_cli;
mod koha_order_lines_cli;
mod koha_overdue_rules_cli;
mod koha_places_cli;
mod koha_prefs_cli;
mod koha_print_settings_cli;
mod koha_purchase_fields_cli;
mod koha_recalls_cli;
mod koha_report_groups_cli;
mod koha_rotations_cli;
mod koha_sales_cli;
mod koha_search_filters_cli;
mod koha_self_service_cli;
mod koha_serials_cli;
mod koha_sign_in_providers_cli;
mod koha_source_servers_cli;
mod koha_staff_cli;
mod koha_statuses_cli;
mod koha_suggestions_cli;
mod koha_switch_preview_cli;
mod koha_switch_report_cli;
mod koha_tickets_cli;
mod koha_uploads_cli;
mod koha_vendors_cli;
mod koha_volumes_cli;
mod late_issues_run;
mod library_network;
mod library_zone;
mod listen_port;
mod local_artifacts;
mod local_disk;
mod local_https;
mod local_listener;
mod log_ceiling;
mod logging;
mod lost_database;
mod managed_restore;
mod managed_tools;
mod memory;
mod missed_searches_run;
mod notice_languages;
mod notice_mail;
mod notice_phone;
mod notice_queue;
mod notice_telegram;
mod oai_config;
mod object_storage;
mod online_access_run;
mod opac_config;
mod operations;
mod operations_cli;
mod operations_config;
mod overdue_run;
mod panel_cli;
mod panel_startup;
mod parity_cli;
mod partner_line;
mod patron_sheet_cli;
mod personal_update;
mod previous_copies;
mod private_record;
mod private_temp;
mod process_runner;
mod protected_copy;
mod provider_directory;
mod publish_cli;
mod publishing;
mod pull_koha_cli;
mod release;
mod release_signature;
mod report_mail;
mod report_schedule_run;
mod repository_cli;
mod repository_fs;
mod repository_public;
mod restore_access;
mod restore_journal;
mod restore_leftovers;
mod restore_new;
mod restore_rehearsal;
mod runtime_info;
mod second_factor_key;
mod sent_works;
mod server_config;
mod service;
mod shutdown;
mod sign_in_line;
mod sip2_server;
mod sip2_tls;
mod source_directory;
mod sru_config;
mod start_failure;
mod starting_servers_cli;
mod status;
mod stoppable;
mod subscription_batch_run;
mod suggestions_config;
mod support_archive;
mod switch_cli;
mod task_copies;
mod task_runs;
mod task_works;
mod temporary_place_run;
mod toml_fault;
mod tools_cli;
mod tray;
mod update;
mod update_journal;
mod update_recovery;
mod vendor_files;
mod verify_cli;
mod version_started;
mod z3950_server;

use std::io::BufRead;
use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender, TryRecvError};
use std::time::Duration;

use clap::{Parser, Subcommand};
use elzevir_app::acquisition_search::{AcquisitionIndexError, index_acquisitions_until};
use elzevir_app::authority_search::{
    AuthorityIndexError, IndexedSuggestions, index_authorities_until,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::lone_works::{LoneWorkIndexError, index_lone_works_until};
use elzevir_app::online_collection::title_search::index_loose_titles_until;
use elzevir_app::page_search::{PageIndexError, index_pages_until};
use elzevir_app::search::{IndexError, IndexOptions, SearchIndex, index_pending_until};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_app::subscription_search::{SubscriptionIndexError, index_subscriptions_until};
use elzevir_app::system_health::{FiledName, FiledNameOf, IndexName};
use elzevir_search::{
    AcquisitionsIndex, LooseTitlesIndex, PagesIndex, TantivyAuthorities, TantivyIndex,
    TantivyLoneWorks, TantivySubscriptions,
};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use elzevir_web::{AppState, OpacPorts, StaffPorts, WebConfig};
use elzevir_web_templates::I18n;
use notice_languages::NoticeLanguages;

/// Elzevir library system.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Keep update ownership with the installer or package manager.
    #[arg(long, global = true)]
    no_self_update: bool,
    /// Without a command, opens the panel (`start`).
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    #[command(hide = true)]
    HostJob(host_jobs::Args),
    /// Install or inspect optional operational tools.
    Tools(tools_cli::Args),
    /// Start the server in the background, apart from the panel.
    Background(background::Args),
    /// Show the server status in the system tray, starting it if needed.
    Tray(tray::Args),
    /// Stop the server started in the background.
    Stop(server_config::ServeArgs),
    /// Add or remove the desktop launcher that opens the panel.
    Desktop(desktop::Args),
    /// Configure cloud connections through the institution worker.
    Cloud(cloud_cli::Args),
    /// Install a verified release with backup and automatic rollback.
    Update(update::Args),
    /// Recover an update interrupted between backup, executable swap and restart.
    RecoverUpdate(update_recovery::Args),
    /// Serves the OPAC and the staff interface.
    Serve(server_config::ServeArgs),
    /// Runs the local web server and the terminal panel together.
    Start(server_config::ServeArgs),
    /// Initializes a new institution and its first administrator.
    Init(init::InitArgs),
    /// Opens a backup file in the panel, to review it before any restore.
    Open(panel_cli::OpenArgs),
    /// Reports local server status without opening its database.
    Status(status::StatusArgs),
    /// Native administrative terminal panel.
    Panel(panel_cli::PanelArgs),
    /// Safe diagnostics and optional redacted support archive.
    Diagnose(diagnostics::DiagnoseArgs),
    /// Configured and observed local addresses.
    Addresses(addresses::AddressArgs),
    /// Publish the library on the internet with its own HTTPS.
    Publish(publish_cli::Args),
    /// Manage backups. New backups use unencrypted Zstandard files.
    Backup(backup_cli::BackupArgs),
    /// Store or retrieve a file in an explicitly configured `WebDAV` folder.
    Storage(object_storage::Args),
    /// Manage digital deposits, immutable files and offline maintenance.
    Repository(repository_cli::Args),
    /// Observe jobs and configure operational schedules.
    Operations(operations_cli::Args),
    /// Manage the operating-system service.
    Service(service::ServiceArgs),
    /// Manages staff accounts.
    #[command(subcommand)]
    Staff(StaffAction),
    /// Imports a MARC21 file (ISO 2709) into the catalog, or stages, edits, previews
    /// and confirms a private import batch of any supported format.
    Import(import_batch_cli::ImportCommand),
    /// Writes the versioned BIBFRAME spreadsheet header.
    ImportModel {
        /// Use tab-separated values.
        #[arg(long)]
        tsv: bool,
    },
    /// Writes the starting list of servers records are copied from. For development.
    #[command(hide = true)]
    StartingServers(starting_servers_cli::StartingServersArgs),
    /// Exports the catalog as MARC21 (ISO 2709, UTF-8).
    Export(catalog_cli::ExportArgs),
    /// Exports the authority file as MARC21 authority records (ISO 2709 or MARCXML).
    ExportAuthorities(authority_export_cli::ExportAuthoritiesArgs),
    /// Joins the names and subjects written twice because of the form of their accents, after
    /// showing the list and making a backup
    JoinAuthorities(authority_accents_cli::JoinAuthoritiesArgs),
    /// Names branches, item types, locations and collections as a Koha names them.
    KohaCodes(koha_codes::KohaCodesArgs),
    /// Asks the library's servers of records (SRU and Z39.50), to check them before cataloguing.
    DraftSearch(draft_search::DraftSearchArgs),
    /// Asks the library's servers of authority records for a name of a class.
    AuthoritySearch(draft_search::AuthoritySearchArgs),
    /// Sets how this library's Koha item types translate into BIBFRAME on import.
    KohaTypes(catalog_cli::KohaTypesArgs),
    /// Brings branches, patron categories and patrons from a whole Koha database dump.
    MigrateKoha(koha_migration_cli::MigrateKohaArgs),
    /// Imports patrons from a Koha patron spreadsheet (CSV with Koha's column names).
    ImportPatronSheet(patron_sheet_cli::PatronSheetArgs),
    /// Writes an `elzevir.toml` from the system preferences of a Koha database dump.
    ImportKohaPrefs(koha_prefs_cli::ImportKohaPrefsArgs),
    /// Says, before the switch, what a whole Koha database dump has that will not come and
    /// what will come differently, for the library to read and accept.
    ReportKohaSwitch(koha_switch_preview_cli::ReportKohaSwitchArgs),
    /// Brings preferences, patrons, catalog and circulation from a whole Koha database
    /// dump into a new data directory, and builds the search index.
    SwitchFromKoha(switch_cli::SwitchFromKohaArgs),
    /// Compares a Koha database dump with what the Elzevir holds from it, by Koha's numbers.
    VerifyKoha(verify_cli::VerifyKohaArgs),
    /// Compares Koha's own due dates and fines on a copy of the library with the Elzevir's
    /// on the same copy after the switch.
    ParityKoha(parity_cli::ParityKohaArgs),
    /// Replays on the switched copy the desk day Koha did on the same copy, and compares
    /// each step. Writes to the data directory.
    DeskDay(desk_day_cli::DeskDayArgs),
    /// Compares Koha's list of holds to pull on a copy of the library with the Elzevir's on
    /// the same copy after the switch.
    PullKoha(pull_koha_cli::PullKohaArgs),
    /// Compares the notices before and on the due date Koha queued on a copy of the library
    /// with those the Elzevir gives on the same copy after the switch.
    DueNoticesKoha(due_notices_koha_cli::DueNoticesKohaArgs),
    /// Runs the automatic renewals at the moment of Koha's run on a copy of the library and
    /// compares the loans and result notices with Koha's. Writes to the data directory.
    AutoRenewKoha(auto_renew_koha_cli::AutoRenewKohaArgs),
}

#[derive(Subcommand)]
enum StaffAction {
    /// Assign a branch for loan reports and Studio circulation totals, or remove it with --revoke.
    ReportBranch {
        /// Institution data directory.
        #[arg(long)]
        data_dir: PathBuf,
        /// Existing staff login.
        #[arg(long)]
        login: String,
        /// Branch ID for checkouts issued and returns received here.
        #[arg(long)]
        branch: i64,
        /// Remove the assignment.
        #[arg(long)]
        revoke: bool,
    },
    /// Takes the second factor away from an account, whose person lost the phone and the
    /// recovery codes, when nobody can do it on the page of the account.
    RemoveSecondFactor {
        /// Institution data directory.
        #[arg(long)]
        data_dir: PathBuf,
        /// Existing staff login.
        #[arg(long)]
        login: String,
    },
    /// Creates a staff account. The password is read from `ELZEVIR_STAFF_PASSWORD` or, if
    /// unset, from the first line of standard input.
    Add {
        /// Institution data directory.
        #[arg(long)]
        data_dir: PathBuf,
        /// Login name.
        #[arg(long)]
        login: String,
        /// Also grant administration.
        #[arg(long)]
        admin: bool,
        /// Also grant cataloguing: adding and editing records and Items.
        #[arg(long)]
        cataloguing: bool,
        /// Also grant circulation: opening patron records and lending.
        #[arg(long)]
        circulation: bool,
        /// Also grant patron management: enrolling and editing patrons.
        #[arg(long)]
        patrons: bool,
        /// Grant institution-wide item report previews and block authoring.
        #[arg(long)]
        report_studio: bool,
        /// Also allow handwritten inventory SQL (requires --report-studio).
        #[arg(long, requires = "report_studio")]
        report_sql: bool,
        /// Also allow Studio report downloads (requires --report-studio).
        #[arg(long, requires = "report_studio")]
        report_export: bool,
    },
}

fn main() -> ExitCode {
    let Cli {
        command,
        no_self_update,
    } = Cli::parse();
    // Daily use needs no command: the bare program opens the panel.
    let command = command.unwrap_or_else(|| Command::Start(server_config::ServeArgs::default()));
    // Only an export has another way to end well.
    let mut ending = ExitCode::SUCCESS;
    let result = match command {
        Command::HostJob(args) => host_jobs::run(&args),
        Command::Tools(args) => tools_cli::run(args),
        Command::Desktop(args) => desktop::run(&args),
        Command::Background(args) => background::run(args),
        Command::Tray(args) => tray::run(args),
        Command::Stop(args) => first_use::existing(args)
            .and_then(|(settings, _)| background::stop(&settings.data_dir))
            .map(drop),
        Command::Cloud(args) => cloud_cli::run(args),
        Command::Update(args) => update::run(args, no_self_update),
        Command::RecoverUpdate(args) => update_recovery::run(&args),
        Command::Serve(args) => first_use::resolve(args).and_then(|(settings, _)| serve(&settings)),
        Command::Start(args) => first_use::start(&args, no_self_update),
        Command::Init(args) => init::run(&args),
        Command::Status(args) => status::run(args),
        Command::Panel(args) => panel_cli::run(args, no_self_update),
        Command::Open(args) => panel_cli::open_backup(args, no_self_update),
        Command::Diagnose(args) => diagnostics::run(args),
        Command::Addresses(args) => addresses::run(args),
        Command::Publish(args) => publish_cli::run(args),
        Command::Service(args) => service::run(args),
        Command::Storage(args) => object_storage::run(args),
        Command::Backup(args) => backup_cli::run(args),
        Command::Repository(args) => repository_cli::run(args),
        Command::Operations(args) => operations_cli::run(args),
        Command::Staff(StaffAction::ReportBranch {
            data_dir,
            login,
            branch,
            revoke,
        }) => set_report_branch(&data_dir, login, branch, !revoke),
        Command::Staff(StaffAction::RemoveSecondFactor { data_dir, login }) => {
            remove_second_factor(&data_dir, &login)
        }
        Command::Staff(StaffAction::Add {
            data_dir,
            login,
            admin,
            cataloguing,
            circulation,
            patrons,
            report_studio,
            report_sql,
            report_export,
        }) => add_staff(
            &data_dir,
            &login,
            [
                (admin, Permission::System),
                (cataloguing, Permission::Cataloguing),
                (circulation, Permission::OperateDesk),
                (patrons, Permission::EditPatrons),
                (report_studio, Permission::ReportStudio),
                (report_sql, Permission::ReportSql),
                (report_export, Permission::ReportExport),
            ],
        ),
        Command::Import(args) => import_batch_cli::run(args),
        Command::ImportModel { tsv } => import_batch_cli::model(tsv),
        Command::StartingServers(args) => starting_servers_cli::run(args),
        Command::Export(args) => catalog_cli::export(&args).map(|code| ending = code),
        Command::JoinAuthorities(args) => authority_accents_cli::run(args),
        Command::ExportAuthorities(args) => {
            authority_export_cli::run(&args).map(|code| ending = code)
        }
        Command::KohaCodes(args) => koha_codes::koha_codes(&args),
        Command::DraftSearch(args) => draft_search::run(&args),
        Command::AuthoritySearch(args) => draft_search::run_authorities(&args),
        Command::KohaTypes(args) => catalog_cli::koha_types(&args),
        Command::MigrateKoha(args) => koha_migration_cli::run(&args),
        Command::ImportPatronSheet(args) => patron_sheet_cli::run(&args),
        Command::ImportKohaPrefs(args) => koha_prefs_cli::run(&args),
        Command::ReportKohaSwitch(args) => koha_switch_preview_cli::run(&args),
        Command::SwitchFromKoha(args) => switch_cli::run(&args),
        Command::VerifyKoha(args) => verify_cli::run(&args),
        Command::ParityKoha(args) => parity_cli::run(&args),
        Command::DeskDay(args) => desk_day_cli::run(&args),
        Command::PullKoha(args) => pull_koha_cli::run(&args),
        Command::DueNoticesKoha(args) => due_notices_koha_cli::run(&args),
        Command::AutoRenewKoha(args) => auto_renew_koha_cli::run(&args),
    };
    match result {
        Ok(()) => ending,
        Err(message) => {
            eprintln!("elzevir: {message}");
            ExitCode::FAILURE
        }
    }
}

/// An open data directory: the store, and the lock that keeps other Elzevir processes out
/// while it is open, so that there is only ever one writer (CLAUDE.md, single writer).
/// Fields drop in order, so the store closes before the lock is released.
pub(crate) struct DataDir {
    pub(crate) store: ElzevirStore,
    _lock: InstitutionLock,
}

/// Opens the store with Koha's defaults for every circulation choice: for the commands
/// that run no circulation operation.
pub(crate) fn open_store(data_dir: &Path) -> Result<DataDir, String> {
    open_store_with(data_dir, FileChoices::default())
}

/// The choices `elzevir.toml` sets that the library may save instead.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileChoices {
    /// `[circulation]`.
    pub(crate) circulation: elzevir_domain::policy::CirculationFile,
    /// `[opac]`.
    pub(crate) opac: elzevir_domain::opac_policy::OpacFile,
    /// `[acquisitions]`.
    pub(crate) technical: elzevir_domain::technical_policy::TechnicalFile,
    /// `[library] time_zone`.
    pub(crate) time_zone: Option<jiff::tz::TimeZone>,
}

/// Opens the store with the choices `elzevir.toml` sets, which the store
/// resolves in each operation (docs/specs/operations/policy-choices.md, item 9).
pub(crate) fn open_store_with(data_dir: &Path, choices: FileChoices) -> Result<DataDir, String> {
    if restore_journal::pending(data_dir) {
        return Err(
            "interrupted restore requires backup recover-restore before startup".to_owned(),
        );
    }
    lost_database::refuse(data_dir)?;
    private_folder(data_dir)?;
    let lock = lock_data(data_dir)?;
    let store = ElzevirStore::open(
        &data_dir.join("elzevir.db"),
        &StoreConfig {
            circulation: choices.circulation,
            opac: choices.opac,
            technical: choices.technical,
            time_zone: choices.time_zone.unwrap_or(jiff::tz::TimeZone::UTC),
            ..StoreConfig::default()
        },
        ElzevirHandler,
    )
    .map_err(|e| lost_database::explain(data_dir, &e))?;
    Ok(DataDir { store, _lock: lock })
}

pub(crate) struct InstitutionLock(std::fs::File);
impl Drop for InstitutionLock {
    fn drop(&mut self) {
        // A concurrent fork can briefly retain a duplicate descriptor until exec.
        // Explicitly unlock the open file description before closing our handle.
        if self.0.unlock().is_err() {
            tracing::warn!(event = "institution.unlock_failed");
        }
    }
}
fn lock_data(data_dir: &Path) -> Result<InstitutionLock, String> {
    let lock_path = data_dir.join("elzevir.lock");
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|e| format!("cannot open {}: {e}", lock_path.display()))?;
    lock.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => format!(
            "another Elzevir process is using {}; stop it first",
            data_dir.display()
        ),
        std::fs::TryLockError::Error(e) => format!("cannot lock {}: {e}", lock_path.display()),
    })?;
    Ok(InstitutionLock(lock))
}

/// How often the indexer looks for new effects in the outbox.
const INDEX_INTERVAL: Duration = Duration::from_secs(1);

/// Effects read per indexing batch: each batch is one Tantivy commit, and with 1,024 the
/// commits took a fifth of an import with its index (task 9.9).
const INDEX_BATCH: NonZeroUsize = NonZeroUsize::new(8192).unwrap();

/// Most threads the server keeps for blocking work (store reads, searches, rendering)
/// when the installation sets none: two per core, between 4 and 16. Tokio's own limit is
/// 512, and under a burst every one of those threads keeps its stack and its allocator
/// heap after the burst (docs/performance/2026-12-otimizacao.md, step 1). Four is the
/// number of store readers, so fewer would leave readers idle.
fn blocking_threads(cores: NonZeroUsize) -> usize {
    cores.get().saturating_mul(2).clamp(4, 16)
}

/// The server's async runtime, with its blocking pool capped at `asked` threads, or by
/// [`blocking_threads`] without it.
fn server_runtime(asked: Option<usize>) -> Result<tokio::runtime::Runtime, String> {
    let cores = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(asked.unwrap_or_else(|| blocking_threads(cores)))
        .build()
        .map_err(|e| e.to_string())
}

/// Opens the search index as the library chose to search in it.
fn open_index_for(
    opener: &indexes::Opener<'_>,
    (store, loaded): (&Arc<ElzevirStore>, &config::Loaded),
) -> Result<(TantivyIndex, IndexOptions), String> {
    let (mut index, parallelism) = opener.catalog()?;
    // The public sees what the database allows, even before the indexer catches up
    // (docs/specs/catalog/opac-visibility.md, item 7).
    index.follow_visibility(Arc::clone(store) as _);
    index.complete_words(loaded.complete_words);
    index.cancelled_numbers(loaded.cancelled_numbers);
    let options = IndexOptions {
        parallelism,
        batch: INDEX_BATCH,
    };
    Ok((index, options))
}

/// Makes `folder` when there is none, open only to the account the server runs with: what is
/// in it is of the library's patrons. A folder that exists keeps the access it has.
fn private_folder(folder: &Path) -> Result<(), String> {
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt as _;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    let mut builder = builder;
    builder
        .recursive(true)
        .create(folder)
        .map_err(|e| format!("cannot create {}: {e}", folder.display()))
}

/// The catalog's, the acquisitions', the subscriptions', the authorities', the pages',
/// the Works with no Instance's, and the titles without a record's indexes.
type Indexes<'a, C> = (
    &'a C,
    &'a AcquisitionsIndex,
    &'a TantivySubscriptions,
    &'a TantivyAuthorities,
    &'a PagesIndex,
    &'a TantivyLoneWorks,
    &'a LooseTitlesIndex,
);

/// [`Indexes`] shared with the indexer's thread.
type SharedIndexes<C> = (
    Arc<C>,
    Arc<AcquisitionsIndex>,
    Arc<TantivySubscriptions>,
    Arc<TantivyAuthorities>,
    Arc<PagesIndex>,
    Arc<TantivyLoneWorks>,
    Arc<LooseTitlesIndex>,
);

/// Opens the indexes beside the catalog's `index`.
fn open_indexes(
    opener: &indexes::Opener<'_>,
    index: TantivyIndex,
) -> Result<SharedIndexes<TantivyIndex>, String> {
    Ok((
        Arc::new(index),
        Arc::new(opener.acquisitions()?),
        Arc::new(opener.subscriptions()?),
        Arc::new(opener.authorities()?),
        Arc::new(opener.pages()?),
        Arc::new(opener.lone_works()?),
        Arc::new(opener.loose_titles()?),
    ))
}

/// Another handle on each of `indexes`.
fn shared<C>(indexes: &SharedIndexes<C>) -> SharedIndexes<C> {
    (
        Arc::clone(&indexes.0),
        Arc::clone(&indexes.1),
        Arc::clone(&indexes.2),
        Arc::clone(&indexes.3),
        Arc::clone(&indexes.4),
        Arc::clone(&indexes.5),
        Arc::clone(&indexes.6),
    )
}

/// Runs the indexers once over the effects not yet indexed, the catalog's first, and
/// counts the effects read. Each keeps its own cursor, so a failure in one loses
/// nothing in the others. All read the same outbox, so the count is the largest of
/// them, not their sum.
fn index_once<C: SearchIndex>(
    store: &ElzevirStore,
    indexes: Indexes<'_, C>,
    options: &IndexOptions,
    mut should_stop: impl FnMut() -> bool,
) -> Result<u64, (IndexName, bool)> {
    let (catalog, acquisitions, subscriptions, authorities, pages, lone, loose) = indexes;
    let catalog = index_pending_until(store, store, catalog, options, &mut should_stop);
    let acquisitions =
        index_acquisitions_until(store, store, acquisitions, options.batch, &mut should_stop);
    let subscriptions =
        index_subscriptions_until(store, store, subscriptions, options.batch, &mut should_stop);
    let authorities =
        index_authorities_until(store, store, authorities, options.batch, &mut should_stop);
    let pages = index_pages_until(store, store, pages, options.batch, &mut should_stop);
    let lone = index_lone_works_until(store, store, lone, options.batch, &mut should_stop);
    let loose = index_loose_titles_until(store, store, loose, options.batch, should_stop);
    // Whether the database could not be read, instead of the index.
    let catalog = catalog
        .map_err(|e| (IndexName::Records, !matches!(e, IndexError::Index(_))))?
        .effects;
    let acquisitions = acquisitions
        .map_err(|e| {
            (
                IndexName::Acquisitions,
                matches!(e, AcquisitionIndexError::Effects(_)),
            )
        })?
        .effects;
    let subscriptions = subscriptions.map_err(|e| {
        let database = !matches!(e, SubscriptionIndexError::Index(_));
        (IndexName::Subscriptions, database)
    })?;
    let authorities = authorities
        .map_err(|e| {
            (
                IndexName::Authorities,
                matches!(e, AuthorityIndexError::Effects(_)),
            )
        })?
        .effects;
    let pages = pages
        .map_err(|e| (IndexName::Pages, matches!(e, PageIndexError::Effects(_))))?
        .effects;
    let lone = lone.map_err(|e| {
        (
            IndexName::LoneWorks,
            matches!(e, LoneWorkIndexError::Effects(_)),
        )
    })?;
    let loose = loose
        .map_err(|e| {
            (
                IndexName::LooseTitles,
                matches!(e, PageIndexError::Effects(_)),
            )
        })?
        .effects;
    Ok(catalog
        .max(acquisitions)
        .max(subscriptions)
        .max(authorities)
        .max(pages)
        .max(lone)
        .max(loose))
}

/// The free space under which a failure of the indexer is put down to the disk.
const NO_SPACE: u64 = 64 * 1024 * 1024;

/// Why the indexer failed, as the log names it. The errors themselves stay out of the log.
fn cause(data_dir: &Path, database: bool) -> &'static str {
    if fs4::available_space(data_dir).is_ok_and(|free| free < NO_SPACE) {
        "disk_full"
    } else if database {
        "database"
    } else {
        "search"
    }
}

/// Keeps the index up to date with the outbox, in its own thread, for as long as the
/// process runs. A failed run is reported and tried again on the next tick: the cursor
/// only moves with a successful commit, so nothing is lost.
fn spawn_indexer<C: SearchIndex + 'static>(
    store: Arc<ElzevirStore>,
    indexes: SharedIndexes<C>,
    options: IndexOptions,
    probe: Arc<health::Probe>,
    data_dir: PathBuf,
) -> Result<Indexer, String> {
    let (index, acquisitions, subscriptions, authorities, pages, lone, loose) = indexes;
    let (stop, receiver) = mpsc::channel();
    let instance = probe.instance().to_owned();
    let task = std::thread::Builder::new()
        .name("elzevir-indexer".to_owned())
        .spawn(move || {
            let mut known = Vec::new();
            loop {
                // Dropping the sender wakes an idle worker and stops an active one before
                // it fetches another batch.
                let indexes = (
                    &*index,
                    &*acquisitions,
                    &*subscriptions,
                    &*authorities,
                    &*pages,
                    &*lone,
                    &*loose,
                );
                let stopped = || matches!(receiver.try_recv(), Err(TryRecvError::Disconnected));
                // What the library expects of a record reads a large catalog in slices,
                // between the commands of the desk (docs/specs/catalog/quality-rules.md,
                // item 8). A slice that fails is read again on the next tick.
                while !stopped() && store.measure_quality_rules() == Ok(true) {}
                let result = index_once(&store, indexes, &options, stopped);
                match result {
                    Ok(effects) => {
                        probe.indexed(true);
                        if effects > 0 {
                            logging::emit(
                                probe.instance(),
                                logging::Event::IndexerCommitted { effects },
                            );
                        }
                    }
                    Err((failed, database)) => {
                        probe.indexed(false);
                        let event = logging::Event::IndexerFailed {
                            index: failed.code(),
                            cause: cause(&data_dir, database),
                        };
                        logging::emit(probe.instance(), event);
                    }
                }
                let unread = index.unread();
                for instance in unread.iter().filter(|left| !known.contains(*left)) {
                    let event = logging::Event::RecordUnread { record: instance.0 };
                    logging::emit(probe.instance(), event);
                }
                known = unread;
                match receiver.recv_timeout(INDEX_INTERVAL) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
            }
        })
        .map_err(|error| format!("cannot start the indexer: {error}"))?;
    Ok(Indexer {
        instance,
        stop: Some(stop),
        task: Some(task),
    })
}

struct Indexer {
    instance: String,
    stop: Option<Sender<()>>,
    task: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Indexer {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(task) = self.task.take()
            && task.join().is_err()
        {
            logging::emit(&self.instance, logging::Event::IndexerPanicked);
        }
    }
}

struct WebRuntime {
    router: axum::Router,
    state: AppState,
}

/// The interface texts in the server's language: Brazilian Portuguese or English.
fn language_bundle(language: &str) -> Result<I18n, String> {
    if language == "pt-BR" {
        I18n::portuguese()
    } else {
        I18n::english()
    }
    .map_err(|error| error.to_string())
}

/// What the OPAC adds when the library turns it on (docs/specs/opac/patron-account.md,
/// items 28 and 35), and the mail of claims to vendors (late-issues.md, item 18).
struct OpacExtras {
    recovery: Option<notice_mail::RecoveryMail>,
    /// The patron categories the file takes no purchase suggestions from.
    suggestions: suggestions_config::LeftOut,
    /// Where the file says new patrons go, while the library marks no category.
    registration: Option<opac_config::SelfRegistrationNames>,
    /// What verifies the e-mail of who enrols: the mail server and the OPAC's address.
    verify: Option<(notice_mail::MailAtOnce, String)>,
    /// The staff's "Look for covers", when Open Library or the Archive is a source.
    cover_finder: Option<cover_finder::NetworkFinder>,
    /// The mail server of claims of serial issues, when the library has one.
    claims: Option<notice_mail::VendorMailer>,
    /// The mail server of baskets' orders, when the library has one.
    orders: Option<notice_mail::VendorMailer>,
    /// The mail server of what is asked of partner libraries, when the library has one.
    asks: Option<notice_mail::VendorMailer>,
    /// The mail server of the results of reports, when the library has one.
    reports: Option<report_mail::ReportMailer>,
    /// What there is to say of `elzevir.toml` itself.
    file: config::FileState,
    /// What the self-check terminals share with their screen, and where they connect.
    terminals: (sip2_server::Shared, Option<SocketAddr>),
}

impl OpacExtras {
    fn of(loaded: &config::Loaded, instance: &str) -> Self {
        let mail = loaded.mail.clone().map(|settings| notice_mail::MailAtOnce {
            settings,
            instance: instance.to_owned(),
            failed: logging::Event::RegistrationMailFailed,
        });
        Self {
            recovery: notice_mail::RecoveryMail::of(loaded, instance),
            suggestions: loaded.suggestions.clone(),
            registration: loaded.self_registration.clone(),
            // The links that change a password go to the same address.
            verify: mail.zip(loaded.password_reset.clone()),
            cover_finder: cover_finder::NetworkFinder::of(&loaded.covers),
            claims: notice_mail::VendorMailer::claims(loaded, instance),
            orders: notice_mail::VendorMailer::orders(loaded, instance),
            asks: notice_mail::VendorMailer::asks(loaded, instance),
            reports: report_mail::ReportMailer::of(loaded, instance),
            file: loaded.file,
            terminals: (
                sip2_server::Shared::default(),
                loaded.sip2.as_ref().map(|sip2| sip2.listen),
            ),
        }
    }

    /// The names the file writes for rows the library may rename on a screen, and the OPAC's
    /// address when no link can use it.
    fn filed_names(&self) -> Vec<FiledName> {
        let registration = self.registration.iter().flat_map(|names| {
            let category = (FiledNameOf::RegistrationCategory, &names.category);
            let branches = names.branches.iter();
            std::iter::once(category)
                .chain(branches.map(|name| (FiledNameOf::RegistrationBranch, name)))
        });
        let suggestions = self.suggestions.categories.iter();
        let nothing = String::new();
        let address =
            (self.file.opac_address_wrong).then_some((FiledNameOf::OpacAddress, &nothing));
        registration
            .chain(suggestions.map(|name| (FiledNameOf::SuggestionsCategory, name)))
            .chain(address)
            .map(|(of, name)| FiledName {
                of,
                name: name.clone(),
            })
            .collect()
    }

    /// Tells the health page what there is to say of the file, and the console which of its
    /// names no row has.
    fn told_to(
        &self,
        health: health_page::Reader,
        store: &Arc<ElzevirStore>,
    ) -> Result<health_page::Reader, String> {
        let filed = self.filed_names();
        http_client::warn_without_certificates();
        say_names_gone(store, &filed)?;
        Ok(health_page::Reader {
            filed,
            has_file: self.file.present,
            ..health
        })
    }

    /// Turns on what the library asked for.
    fn turn_on(self, state: AppState, store: &Arc<ElzevirStore>) -> Result<AppState, String> {
        let filed = self.filed_names();
        let ((board, sign_ins, attempts), listen) = self.terminals;
        let state = state.with_self_check(elzevir_web::SelfCheckTerminals {
            terminals: Arc::clone(store) as _,
            board,
            sign_ins,
            attempts,
            listen,
        });
        let state = match self.recovery {
            Some(recovery) => state.with_password_recovery(
                Arc::clone(store) as _,
                Arc::new(recovery.mail),
                &recovery.address,
            ),
            None => state,
        };
        let state = state.with_suggestions_left_out(left_out(store, &self.suggestions)?);
        let state = match self.cover_finder {
            Some(finder) => state.with_cover_finder(Arc::new(finder)),
            None => state,
        };
        let state = match self.claims {
            Some(mail) => {
                state.with_claim_mail(Arc::new(mail.of_the_library(Arc::clone(store), |chosen| {
                    [&chosen.claims_from().value, &chosen.claims_reply_to().value]
                })))
            }
            None => state,
        };
        let state = match self.orders {
            Some(mail) => {
                state.with_order_mail(Arc::new(mail.of_the_library(Arc::clone(store), |chosen| {
                    [&chosen.orders_from().value, &chosen.orders_reply_to().value]
                })))
            }
            None => state,
        };
        let state = match self.asks {
            Some(mail) => state.with_ask_mail(Arc::new(mail)),
            None => state,
        };
        let state = match self.reports {
            Some(mail) => state.with_report_mail(Arc::new(mail)),
            None => state,
        };
        let offer = match &self.registration {
            Some(names) => registration_offer(store, names)?,
            None => None,
        };
        let state = state.with_filed_names(filed);
        let verify = self.verify.as_ref().map(|(mail, address)| {
            (
                Arc::new(mail.clone()) as Arc<dyn elzevir_app::notices::MailNow>,
                address.as_str(),
            )
        });
        Ok(state.with_self_registration(Arc::clone(store) as _, offer, verify))
    }
}

/// Where the file says new patrons go. With a name that is not a category or a branch, it is
/// as if the file had no name (docs/specs/opac/patron-account.md, item 35): the library
/// renames both on a screen, and that must not stop the server at its next start.
fn registration_offer(
    store: &ElzevirStore,
    names: &opac_config::SelfRegistrationNames,
) -> Result<Option<elzevir_app::self_registration::RegistrationOffer>, String> {
    store
        .registration_offer(&names.category, &names.branches)
        .map_err(|error| format!("opac: {error}"))
}

/// The categories `[suggestions]` leaves out, found by name; a name that is not a category
/// leaves nobody out (docs/specs/acquisitions/suggestions.md, item 4).
fn left_out(
    store: &ElzevirStore,
    names: &suggestions_config::LeftOut,
) -> Result<std::collections::BTreeSet<elzevir_domain::patron::PatronCategoryId>, String> {
    use elzevir_app::patrons::PatronDesk as _;
    if names.categories.is_empty() {
        return Ok(std::collections::BTreeSet::new());
    }
    let categories = store
        .categories()
        .map_err(|e| format!("suggestions: {e}"))?;
    Ok(categories
        .into_iter()
        .filter(|category| names.categories.contains(&category.name))
        .map(|category| category.id)
        .collect())
}

/// Tells who starts the server which names of the file the registers do not have. The page
/// of the system's health tells the library (docs/specs/operations/system-health.md, item
/// 12a).
fn say_names_gone(store: &ElzevirStore, filed: &[FiledName]) -> Result<(), String> {
    let gone = store
        .names_gone(filed)
        .map_err(|error| format!("the names of elzevir.toml: {error}"))?;
    for FiledName { of, name } in gone {
        let what = match of {
            FiledNameOf::OpacAddress => {
                eprintln!(
                    "elzevir: {}: it is no http:// or https:// address without ? or #; the \
                     server goes on without it",
                    of.key()
                );
                continue;
            }
            FiledNameOf::RegistrationBranch => "branch",
            FiledNameOf::RegistrationCategory | FiledNameOf::SuggestionsCategory => {
                "patron category"
            }
        };
        eprintln!(
            "elzevir: {}: there is no {what} \"{name}\"; the server goes on without it",
            of.key()
        );
    }
    Ok(())
}

/// What the web screens take from the server settings and `elzevir.toml`.
fn web_config(settings: &server_config::Settings, loaded: &config::Loaded) -> WebConfig {
    WebConfig {
        secure_cookies: !settings.insecure_cookies,
        iri_base: settings.iri_base.clone(),
        public_address: settings.public_address.clone(),
        staff_address: settings.address_of_staff(),
        author_table: loaded.author_table.clone(),
        time_zone: loaded.time_zone.clone(),
        reading_history_days: loaded.retention.reading_history_days,
        anonymize_expired_days: loaded.retention.anonymize_expired_days,
        suggestions_days: loaded.retention.suggestions_days,
        policy_url: loaded.policy_url.clone(),
        notices_copied: loaded
            .mail
            .as_ref()
            .is_some_and(|mail| mail.notice_copy_to.is_some()),
        notice_mail: match &loaded.mail {
            Some(_) => elzevir_web::NoticeMail::On,
            None if loaded.mail_lacks_password() => elzevir_web::NoticeMail::NoPassword,
            None => elzevir_web::NoticeMail::Off,
        },
        auto_barcode: loaded.auto_barcode,
        file_says: loaded.file_says.clone(),
        edi_folder: loaded.edi_folder.is_some(),
        receipt_item_statuses: loaded.receipt_item_statuses,
        marc_order: loaded.marc_order.clone(),
        list_sharing: loaded.list_sharing.clone(),
        cataloguer: loaded.cataloguer.clone(),
        numbers: loaded.numbers.clone(),
        cover_hosts: loaded
            .covers
            .sources
            .iter()
            .filter_map(|source| source.image_host())
            .collect(),
        cover_links: loaded
            .covers
            .sources
            .iter()
            .filter_map(|source| source.link_source())
            .collect(),
        cover_sources: loaded.covers.sources.clone(),
        ..WebConfig::default()
    }
}

/// The institution's repository desk, with its files in `data_dir`.
fn repository_desk(
    store: &Arc<ElzevirStore>,
    data_dir: &Path,
    lock: Arc<InstitutionLock>,
) -> Result<Arc<dyn elzevir_app::repository::RepositoryDesk>, String> {
    Ok(Arc::new(institution_repository::ServerDesk(
        institution_repository::InstitutionRepository {
            metadata: elzevir_store::repository::MetadataStore::shared(Arc::clone(store)),
            objects: repository_fs::FsObjectStore::new(
                data_dir,
                lock,
                repository_fs::MAX_BYTES,
                repository_fs::MIN_FREE,
            )
            .map_err(|e| e.to_string())?,
            clock: institution_repository::WallClock,
        },
    )))
}

/// The documents of the purchases, with their bytes among the repository's in `data_dir`
/// (docs/specs/acquisitions/purchase-documents.md, item 10).
fn purchase_files(
    store: &Arc<ElzevirStore>,
    data_dir: &Path,
    lock: Arc<InstitutionLock>,
) -> Result<Arc<dyn elzevir_app::purchase_files::PurchaseFiles>, String> {
    let objects = repository_fs::FsObjectStore::new(
        data_dir,
        lock,
        elzevir_app::purchase_files::MAX_DOCUMENT_BYTES as u64,
        repository_fs::MIN_FREE,
    )
    .map_err(|error| error.to_string())?;
    Ok(Arc::new(
        elzevir_app::purchase_files::KeptPurchaseFiles::new(Arc::clone(store), objects),
    ))
}

/// The partner libraries, and their systems when this computer can check the certificate of a
/// site (docs/specs/circulation/interlibrary-loan.md, section 15).
fn with_partners(state: AppState, store: &Arc<ElzevirStore>, data_dir: &Path) -> AppState {
    use elzevir::partner_answers::PartnerDoor;
    use elzevir::partner_systems::PartnerDirectory;
    let state = state.with_partner_answers(Arc::new(PartnerDoor(Arc::clone(store) as _)));
    match partner_line::WebLine::new() {
        Ok(line) => {
            let directory = Arc::new(PartnerDirectory::open(
                Arc::clone(store) as _,
                data_dir.to_owned(),
                Box::new(line),
            ));
            state
                .with_partners(Arc::clone(&directory) as _)
                .with_partner_systems(directory)
        }
        Err(error) => {
            eprintln!("elzevir: partner libraries are not asked by their systems: {error}");
            state.with_partners(Arc::clone(store) as _)
        }
    }
}

/// The second factor of the staff (docs/specs/operations/second-factor.md) and the
/// institution's sign-in, whose test takes the certificates of this computer
/// (docs/specs/operations/institutional-login.md).
fn with_sign_in(state: AppState, store: &Arc<ElzevirStore>, data_dir: &Path) -> AppState {
    let line = sign_in_line::WebLine::new()
        .inspect_err(|error| eprintln!("elzevir: no provider of sign-in is asked: {error}"));
    let providers = provider_directory::Directory::new(Arc::clone(store) as _, data_dir.to_owned());
    let servers = edi_servers::Servers::new(Arc::clone(store), data_dir.to_owned()).swept();
    let state = state.with_edi_servers(Arc::new(servers));
    let codes =
        elzevir_identity::codes::Codes::new(Box::new(second_factor_key::KeyFile::of(data_dir)));
    let state = state.with_second_factor(elzevir_web::SecondFactorLogin {
        factors: Arc::clone(store) as _,
        keys: Arc::new(codes),
    });
    state.with_institutional_login(elzevir_web::InstitutionalLogin {
        providers: Arc::new(providers),
        links: Arc::clone(store) as _,
        patrons: Arc::clone(store) as _,
        flow: line
            .ok()
            .map(|line| Arc::new(elzevir_identity::OpenIdConnect::new(Arc::new(line))) as _),
    })
}

/// The covers, the hosts and parts, the relations and the appearance, which the
/// catalog's pages draw.
fn with_catalog_extras(state: AppState, store: &Arc<ElzevirStore>) -> AppState {
    state
        .with_authority_export(Arc::clone(store) as _)
        .with_covers(Arc::clone(store) as _)
        .with_hosts(Arc::clone(store) as _)
        .with_links(Arc::clone(store) as _)
        .with_record_use(Arc::clone(store) as _)
        .with_cords(Arc::clone(store) as _)
        .with_appearance(Arc::clone(store) as _)
        .with_library_style(Arc::clone(store) as _)
        .with_public_records(Arc::clone(store) as _)
        .with_record_reports(Arc::clone(store) as _)
        .with_catalog_settings(Arc::clone(store) as _)
        .with_popular_titles(Arc::clone(store) as _)
        .with_own_searches()
        .with_page_problems(Arc::clone(store) as _)
        .with_public_shelves(Arc::clone(store) as _)
        .with_opac_rules(Arc::clone(store) as _)
        .with_oai_sets(Arc::clone(store) as _)
        .with_harvest_sources(Arc::clone(store) as _)
        .with_module_settings(Arc::clone(store) as _)
        .with_cash_desk(Arc::clone(store) as _)
        .with_sales_desk(Arc::clone(store) as _)
        .with_rotations(Arc::clone(store) as _)
        .with_edi(Arc::clone(store) as _)
        .with_home_delivery(Arc::clone(store) as _)
        .with_article_copies(Arc::clone(store) as _)
        .with_self_service(elzevir_web::SelfServiceDesk::new(
            Arc::clone(store) as _,
            Arc::clone(store) as _,
            Arc::clone(store) as _,
        ))
        .with_course_desk(Arc::clone(store) as _)
        .with_online_collection(Arc::clone(store) as _)
        .with_staff_api(
            Arc::clone(store) as _,
            Arc::clone(store) as _,
            Arc::clone(store) as _,
        )
        .with_interlibrary_requests(Arc::clone(store) as _)
        .with_request_batches(Arc::clone(store) as _)
        .with_own_interlibrary_requests(Arc::clone(store) as _)
        .with_reading_lists(Arc::clone(store) as _)
        .with_offline_desk(Arc::clone(store) as _)
        .with_quality_rules(Arc::clone(store) as _)
        .with_record_defaults(Arc::clone(store) as _)
        .with_form_templates(Arc::clone(store) as _)
        .with_record_duplicates(Arc::clone(store) as _)
        .with_record_batches(Arc::clone(store) as _)
        .with_past_imports(Arc::clone(store) as _)
        .with_circulation_settings(Arc::clone(store) as _)
}

/// How long reading history and staged import batches are kept.
type KeptDays = (Option<u32>, import_config::ImportRetention);

/// The Staff import screens' access to batches and the catalog.
fn web_imports(
    data_dir: &Path,
    store: &Arc<ElzevirStore>,
    zone: jiff::tz::TimeZone,
    (history_days, retention): KeptDays,
) -> Arc<import_service::WebImports> {
    Arc::new(import_service::WebImports {
        data_dir: data_dir.to_owned(),
        store: Arc::clone(store),
        zone,
        history_days,
        retention,
    })
}

/// What a patron's account has in the OPAC and what the staff answer about it.
fn with_patron_account(state: AppState, store: &Arc<ElzevirStore>) -> AppState {
    state
        .with_patron_accounts(Arc::clone(store) as _)
        .with_detail_requests(Arc::clone(store) as _)
        .with_patron_messages(Arc::clone(store) as _)
        .with_erasure_requests(Arc::clone(store) as _)
        .with_loan_notes(Arc::clone(store) as _)
        .with_return_claims(Arc::clone(store) as _)
        .with_discharges(Arc::clone(store) as _)
        .with_policy_answers(Arc::clone(store) as _)
        .with_kept_searches(Arc::clone(store) as _)
        .with_own_enrolments(Arc::clone(store) as _)
        .with_patron_batches(Arc::clone(store) as _)
        .with_call_batches(Arc::clone(store) as _)
        .with_own_passwords(Arc::clone(store) as _)
        .with_account_messages(Arc::clone(store) as _)
}

/// The acquisitions' registries and orders (docs/specs/acquisitions/).
fn with_acquisitions(state: AppState, store: &Arc<ElzevirStore>) -> AppState {
    state
        .with_currencies(Arc::clone(store) as _)
        .with_budgets(Arc::clone(store) as _)
        .with_vendors(Arc::clone(store) as _)
        .with_donors(Arc::clone(store) as _)
        .with_gifts(Arc::clone(store) as _)
        .with_baskets(Arc::clone(store) as _)
        .with_basket_groups(Arc::clone(store) as _)
        .with_order_lines(Arc::clone(store) as _)
        .with_invoices(Arc::clone(store) as _)
        .with_late_orders(Arc::clone(store) as _)
        .with_purchase_fields(Arc::clone(store) as _)
        .with_purchase_overview(Arc::clone(store) as _)
}

/// The channels to the phone, and what the page of the system's health says of every channel.
type PhoneSetUp = (Vec<notice_phone::Channel>, health_page::SetUp);

/// What the page of the system's health reads: the database and the indexes, the probe of a
/// server that started at that moment, and the channels the library set up.
fn health_reader(
    (store, data_dir): (&Arc<ElzevirStore>, &Path),
    indexes: &SharedIndexes<TantivyIndex>,
    server: (jiff::Timestamp, Arc<health::Probe>),
    config: &WebConfig,
    set_up: health_page::SetUp,
) -> health_page::Reader {
    let (records, acquisitions, subscriptions, authorities, pages, lone, loose) = shared(indexes);
    health_page::Reader {
        store: Arc::clone(store),
        indexes: vec![
            (IndexName::Records, records as _),
            (IndexName::LoneWorks, lone as _),
            (IndexName::Authorities, authorities as _),
            (IndexName::Subscriptions, subscriptions as _),
            (IndexName::Acquisitions, acquisitions as _),
            (IndexName::Pages, pages as _),
            (IndexName::LooseTitles, loose as _),
        ],
        server,
        directory: data_dir.to_owned(),
        set_up,
        time_zone: config.time_zone.clone(),
        filed: Vec::new(),
        has_file: true,
        lines_lost: std::sync::Mutex::default(),
    }
}

fn web_app(
    lock: Arc<InstitutionLock>,
    store: &Arc<ElzevirStore>,
    indexes: SharedIndexes<TantivyIndex>,
    data_dir: &Path,
    (config, kept, ai, instance): (WebConfig, KeptDays, &config::ai::Section, &str),
    (language, extras, (history, tasks)): (
        &str,
        OpacExtras,
        (task_copies::History, task_works::Runner),
    ),
    (sources, oai, sru, printer, (phone, set_up)): (
        &Arc<source_directory::Directory>,
        Option<elzevir_web::OaiRepository>,
        Option<elzevir_web::SruServer>,
        elzevir_print::TypstPrinter,
        PhoneSetUp,
    ),
) -> Result<WebRuntime, String> {
    let i18n = language_bundle(language)?;
    let health = health_reader((store, data_dir), &indexes, tasks.server(), &config, set_up);
    let health = extras.told_to(health, store)?;
    let clock = tasks.clock();
    let (index, acquisitions, subscriptions, authorities, pages, lone, loose) = indexes;
    let opac = OpacPorts {
        catalog: Arc::clone(store) as _,
        index,
    };
    // Names typed in the editor, and the top bar's Authorities scope, are found by the
    // authorities' index (editing.md, items 61 to 63; authorities.md, item 33).
    let found_authorities = Arc::new(IndexedSuggestions {
        index: authorities,
        rows: Arc::clone(store),
    });
    let staff_ports = StaffPorts {
        listing: Arc::clone(store) as _,
        records: Arc::clone(store) as _,
        editor: Arc::clone(store) as _,
        suggestions: Arc::clone(&found_authorities) as _,
        items: Arc::clone(store) as _,
        statements: Arc::clone(store) as _,
        history: Arc::clone(store) as _,
        authorities: Arc::clone(store) as _,
        work_lists: Arc::clone(store) as _,
    };
    let days = config.time_zone.clone();
    let state = AppState::new(
        Arc::clone(store) as _,
        Arc::new(memory::AllocatorProbe),
        opac,
        staff_ports,
        i18n,
        config,
    )
    .with_imports(web_imports(data_dir, store, days.clone(), kept))
    .map_err(|error| error.to_string())?
    .with_purchase_files(purchase_files(store, data_dir, Arc::clone(&lock))?)
    .with_works(sent_works::desk(store, data_dir, Arc::clone(&lock))?)
    .with_module_switches(store.module_switches())
    .with_repository_desk(repository_desk(store, data_dir, lock)?)
    .with_repository(Arc::new(repository_public::Public::new(
        Arc::clone(store),
        data_dir,
    )?))
    .with_patrons(Arc::clone(store) as _)
    .with_loans(Arc::clone(store) as _)
    .with_item_statuses(Arc::clone(store) as _)
    .with_rules(Arc::clone(store) as _)
    .with_switch_reports(Arc::clone(store) as _, Arc::clone(store) as _)
    .with_calendar(Arc::clone(store) as _)
    .with_notices(Arc::clone(store) as _)
    .with_tasks(Arc::new(history), Arc::new(tasks), Arc::clone(store) as _)
    .with_health(Arc::new(health))
    .with_clock(clock)
    .with_versions(Arc::clone(store) as _)
    .with_failures(store.failures())
    .with_board(Arc::clone(store) as _)
    .with_contents(Arc::clone(store) as _)
    .with_missed_searches(Arc::clone(store) as _)
    .with_suggestions(Arc::clone(store) as _)
    .with_library_lists(Arc::clone(store) as _)
    .with_patron_lists(Arc::clone(store) as _)
    .with_print_settings(Arc::clone(store) as _)
    .with_label_batches(Arc::clone(store) as _)
    .with_shelf_inventories(Arc::clone(store) as _)
    .with_items_found(Arc::clone(store) as _)
    .with_card_batches(Arc::clone(store) as _)
    .with_label_reader(Arc::clone(store) as _)
    .with_acquisitions_index(acquisitions)
    .with_page_index(pages)
    .with_loose_titles(loose)
    .with_authority_lookup(found_authorities);
    let printer = Arc::new(printer);
    let state = with_partners(with_catalog_extras(state, store), store, data_dir);
    let state = with_sign_in(state, store, data_dir);
    let state = with_patron_account(state, store);
    let state = with_acquisitions(state, store)
        .with_serial_settings(Arc::clone(store) as _)
        .with_subscriptions(Arc::clone(store), subscriptions)
        .with_lone_works(lone)
        .with_staff_profiles(Arc::clone(store) as _)
        .with_sign_in_journal(Arc::clone(store) as _)
        .with_active_branches(Arc::clone(store) as _)
        .with_staff_navigations(Arc::clone(store) as _)
        .with_trail(Arc::clone(store) as _)
        .with_pending(Arc::clone(store) as _)
        .with_printer(Arc::clone(&printer) as _)
        .with_label_printer(printer)
        .with_reports(Arc::clone(store) as _);
    let state = with_phone(state, phone);
    let state = extras.turn_on(state, store)?;
    let state = draft_search::connect(state, store, sources, instance);
    let state = with_harvest_and_search(state, oai, sru);
    let state = ai.attach(state, store, (data_dir, &days, instance));
    Ok(WebRuntime {
        router: elzevir_web::router(state.clone()),
        state,
    })
}

/// `state` with the phone: the screens show the mobile number and boxes only when a channel
/// sends to it (docs/specs/circulation/message-preferences.md, item 22).
fn with_phone(state: AppState, phone: Vec<notice_phone::Channel>) -> AppState {
    if phone.is_empty() {
        state
    } else {
        state.with_phone(Arc::new(notice_phone::Phone(phone)))
    }
}

/// `state` with the OAI-PMH and SRU servers the library turned on.
fn with_harvest_and_search(
    state: AppState,
    oai: Option<elzevir_web::OaiRepository>,
    sru: Option<elzevir_web::SruServer>,
) -> AppState {
    let state = match oai {
        Some(repository) => state.with_oai(repository),
        None => state,
    };
    match sru {
        Some(server) => state.with_sru(server),
        None => state,
    }
}

/// The records the protocol servers (OAI-PMH, SRU, Z39.50) answer with: the store, with
/// the configured public address only. A harvester keeps what it read, so a record must
/// not change with the host name a request happened to use (deposit.md, item 26).
fn public_catalog(
    store: &Arc<ElzevirStore>,
    settings: &server_config::Settings,
) -> Arc<dyn elzevir_app::oai::OaiCatalog> {
    Arc::new(elzevir_app::export::Addressed::new(
        Arc::clone(store),
        settings.public_address.clone(),
    ))
}

/// The OAI-PMH repository and the SRU server that `[oai]` and `[sru]` turn on.
fn public_services(
    (settings, loaded): (&server_config::Settings, &config::Loaded),
    (store, catalog): (&Arc<ElzevirStore>, &Arc<dyn elzevir_app::oai::OaiCatalog>),
    index: &Arc<TantivyIndex>,
    probe: &Arc<health::Probe>,
) -> (
    Option<elzevir_web::OaiRepository>,
    Option<elzevir_web::SruServer>,
) {
    (
        loaded
            .oai
            .as_ref()
            .map(|oai| oai_config::repository(oai, settings, (store, catalog), probe)),
        loaded
            .sru
            .as_ref()
            .map(|settings| sru_config::server(settings, catalog, index, probe.instance())),
    )
}

/// The listeners of the other protocols: SIP2 and Z39.50, each when configured. Dropping
/// it stops them and waits for their connections.
struct Listeners {
    _sip2: Option<sip2_server::Listener>,
    _z3950: Option<z3950_server::Listener>,
}

impl Listeners {
    fn open(
        loaded: &config::Loaded,
        (store, catalog): (&Arc<ElzevirStore>, &Arc<dyn elzevir_app::oai::OaiCatalog>),
        index: &Arc<TantivyIndex>,
        (instance, extras): (&str, &OpacExtras),
    ) -> Result<Self, String> {
        let sip2 = loaded.sip2.as_ref().map(|sip2| (sip2, &extras.terminals.0));
        Ok(Self {
            _sip2: sip2_server::open(sip2, store, &loaded.time_zone, instance)?,
            _z3950: z3950_server::open(
                loaded.z3950.as_ref(),
                catalog,
                index,
                (instance, &catalog_is_public(store)),
            )?,
        })
    }
}

/// Whether anyone may read the catalog now. A choice that cannot be read lets nobody in
/// (docs/specs/opac/closed-catalog.md, item 8).
fn catalog_is_public(store: &Arc<ElzevirStore>) -> z3950_server::IsPublic {
    use elzevir_app::circulation_settings::CirculationSettingsStore as _;
    let store = Arc::clone(store);
    Arc::new(move || {
        store
            .policies_in_force()
            .is_ok_and(|policies| policies.opac.public_catalog().value)
    })
}

/// What the server runs besides answering requests: the circulation runs and the mail.
struct Background {
    time_zone: jiff::tz::TimeZone,
    long_overdue: Option<elzevir_domain::long_overdue::LongOverdueSettings>,
    retention: elzevir_app::patrons::Retention,
    /// Whether the installation has the address of the library's privacy policy.
    policy_published: bool,
    mail: Option<notice_mail::MailSettings>,
    /// The channels to the phone; with none, the pending notices to the phone fail.
    phone: Vec<notice_phone::Channel>,
    /// The hours of the day in which they send.
    phone_hours: notice_phone::PhoneHours,
    /// What the senders find of the library's password and keys.
    keys: Arc<notice_queue::RefusedKeys>,
    /// The country and area code the numbers patrons share with the bot are read with.
    numbers: elzevir_domain::mobile_number::NumberDefaults,
    /// Where self-registration puts new patrons, by name
    /// (docs/specs/opac/patron-account.md, item 35).
    registration: Option<opac_config::SelfRegistrationNames>,
    /// The outside sources of covers (docs/specs/catalog/covers.md, item 18).
    covers: covers_config::CoverSettings,
    /// How long a staged import batch stays.
    import_retention: import_config::ImportRetention,
    /// Where the folders of vendors are (docs/specs/acquisitions/edifact.md, item 78).
    edi_folder: Option<PathBuf>,
}

impl From<&config::Loaded> for Background {
    fn from(loaded: &config::Loaded) -> Self {
        Self {
            time_zone: loaded.time_zone.clone(),
            long_overdue: loaded.long_overdue.clone(),
            policy_published: loaded.policy_url.is_some(),
            retention: elzevir_app::patrons::Retention {
                // Requests past their time go even after the library stops taking them.
                registration_requests: true,
                ..loaded.retention
            },
            mail: loaded.mail.clone(),
            phone: loaded.phone.clone(),
            phone_hours: loaded.phone_hours,
            keys: Arc::default(),
            numbers: loaded.numbers.clone(),
            registration: loaded.self_registration.clone(),
            covers: loaded.covers.clone(),
            import_retention: loaded.import_retention,
            edi_folder: loaded.edi_folder.clone(),
        }
    }
}

impl Background {
    /// The tasks the server runs by itself (docs/specs/operations/tasks.md).
    fn works(
        &self,
        (data_dir, store): (&Path, &Arc<ElzevirStore>),
        language: &str,
        (instance, control): (&str, &shutdown::Control),
    ) -> Result<Arc<task_works::Works>, String> {
        let waiting = match &self.registration {
            Some(names) => registration_offer(store, names)?.map(|offer| offer.category),
            None => None,
        };
        let settings = task_works::WorkSettings {
            time_zone: self.time_zone.clone(),
            phone: !self.phone.is_empty(),
            long_overdue: self.long_overdue.clone(),
            retention: self.retention,
            waiting,
            policy_published: self.policy_published,
            numbering: elzevir_web::late_numbering(&language_bundle(language)?),
            data_dir: data_dir.to_owned(),
            import_retention: self.import_retention,
            covers: self.covers.clone(),
            edi_folder: self.edi_folder.clone(),
        };
        // Before this start leaves anything recorded with a date that may be wrong.
        let clock = clock_watch::Clock::open(Arc::clone(store), instance.to_owned());
        version_started::record(store, instance);
        Ok(Arc::new(task_works::Works::open(
            (Arc::clone(store), clock),
            settings,
            instance.to_owned(),
            control.receiver(),
        )))
    }

    /// Starts the runs; each ends when the server stops, or is aborted with the runtime.
    fn spawn(
        self,
        runtime: &tokio::runtime::Runtime,
        (works, store, data_dir): (&Arc<task_works::Works>, &Arc<ElzevirStore>, &Path),
        texts: I18n,
        (instance, control): (&str, &shutdown::Control),
    ) -> Result<Vec<tokio::task::JoinHandle<()>>, String> {
        let t = Arc::new(texts.clone());
        let spoken = Arc::new(NoticeLanguages::of(texts)?);
        let mut runs = works.spawn(runtime);
        // It waits for somebody to discover servers (docs/specs/catalog/copy-cataloging.md,
        // item 41).
        runs.push(runtime.spawn(discovery_run::run(
            Arc::clone(store),
            data_dir.to_owned(),
            self.time_zone.clone(),
            control.receiver(),
        )));
        // It waits for somebody to ask for a harvest (docs/specs/catalog/oai-harvesting.md,
        // item 14).
        runs.push(runtime.spawn(harvest_run::run(
            Arc::clone(store),
            data_dir.to_owned(),
            harvest_run::Telling {
                mail:
                    (self.mail.clone()).map(|mail| report_mail::ReportMailer::new(mail, instance)),
                texts: Arc::clone(&t),
                time_zone: self.time_zone.clone(),
            },
            control.receiver(),
        )));
        runs.push(runtime.spawn(designation_run::run(
            Arc::clone(store),
            self.time_zone.clone(),
            control.receiver(),
            instance.to_owned(),
        )));
        if let Some(mail) = self.mail {
            runs.push(runtime.spawn(notice_mail::run(
                Arc::clone(store),
                (mail, Arc::clone(&spoken), self.time_zone.clone()),
                (instance.to_owned(), Arc::clone(&self.keys), works.clock()),
                control.receiver(),
            )));
        }
        // The bot that sends is also the one patrons link their chats with (item 26).
        let bot = self.phone.iter().find_map(|channel| match channel {
            notice_phone::Channel::Telegram { api, token } => Some(notice_telegram::Bot {
                api: api.clone(),
                token: token.clone(),
            }),
            _ => None,
        });
        if let Some(bot) = bot {
            runs.push(runtime.spawn(notice_telegram::run(
                Arc::clone(store),
                (bot, Arc::clone(&t), self.numbers, self.time_zone.clone()),
                instance.to_owned(),
                control.receiver(),
            )));
        }
        runs.push(runtime.spawn(notice_phone::run(
            Arc::clone(store),
            (self.phone, self.phone_hours, spoken, self.time_zone),
            (instance.to_owned(), self.keys, works.clock()),
            control.receiver(),
        )));
        Ok(runs)
    }
}

/// Shuts the store down once nothing else holds it, with its final checkpoint.
fn close_store(store: Arc<ElzevirStore>) -> Result<(), String> {
    Arc::try_unwrap(store)
        .map_err(|_| "database still in use during shutdown".to_owned())
        .and_then(|store| {
            store
                .shutdown()
                .map_err(|_| "database shutdown/checkpoint failed".to_owned())
        })
}

fn serve(settings: &server_config::Settings) -> Result<(), String> {
    serve_controlled(settings, &shutdown::Control::default(), || Ok(()))
}

/// The library's list of servers records are copied from.
fn source_servers(
    store: &Arc<ElzevirStore>,
    data_dir: &Path,
    loaded: &config::Loaded,
) -> Result<Arc<source_directory::Directory>, String> {
    let (zone, file) = (loaded.time_zone.clone(), loaded.draft_sources.clone());
    source_directory::Directory::open(Arc::clone(store) as _, data_dir, zone, file).map(Arc::new)
}

/// Says on the console what was read of the file: the author table, the channels that wait for
/// their secret, or that there is no file.
fn say_loaded(data_dir: &Path, loaded: &config::Loaded) {
    if let Some((path, report)) = &loaded.table_report {
        println!("{}", config::summary(path, report));
    }
    say_missing_secrets(loaded);
    if !loaded.file.present {
        let file = data_dir.join("elzevir.toml");
        println!(
            "elzevir: there is no {}: what it may set has its default",
            file.display()
        );
    }
}

/// Says which channels of the notices are stopped for want of their secret. The page of the
/// system's health says it too (docs/specs/operations/system-health.md, item 10a).
pub(crate) fn say_missing_secrets(loaded: &config::Loaded) {
    for key in &loaded.missing_secrets {
        eprintln!(
            "elzevir: {key}: the variable it names is not set on this computer, so this channel \
             is stopped and its notices wait; set it for the server and start it again"
        );
    }
}

/// Serves the library until asked to stop. What kept the server from answering stays beside
/// the library, for whoever started it as a service.
fn serve_controlled(
    settings: &server_config::Settings,
    control: &shutdown::Control,
    ready: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let answered = std::cell::Cell::new(false);
    let result = serve_library(settings, control, || {
        ready()?;
        answered.set(true);
        start_failure::forget(&settings.data_dir);
        Ok(())
    });
    if let Err(reason) = &result
        && !answered.get()
    {
        start_failure::keep(&settings.data_dir, reason);
    }
    result
}

fn serve_library(
    settings: &server_config::Settings,
    control: &shutdown::Control,
    ready: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if control.requested() {
        return Ok(());
    }
    access_config::check_previous_hosts(&settings.data_dir, &settings.staff)?;
    let data_dir = &settings.data_dir;
    as_owner::work(data_dir)?;
    let loaded = config::load(data_dir)?;
    say_loaded(data_dir, &loaded);
    let DataDir {
        store,
        _lock: institution_lock,
    } = open_store_with(data_dir, loaded.choices())?;
    let lock = Arc::new(institution_lock);
    let store = Arc::new(store);
    let _logs = logging::start(data_dir)?;
    let probe = Arc::new(health::Probe::new(Arc::clone(&store))?);
    let operations = operations::Worker::start(
        data_dir.to_owned(),
        server_config::snapshot(settings).map_err(|_| "cannot snapshot operational settings")?,
        Arc::clone(&store),
    )?;
    let instance = probe.instance().to_owned();
    failure_log::follow(&store.failures(), &instance);
    let result = (|| {
        let opener = indexes::Opener::of(data_dir, &store)?;
        let (index, options) = open_index_for(&opener, (&store, &loaded))?;
        let all_indexes = open_indexes(&opener, index)?;
        probe.remade(opener.remade());
        let index = Arc::clone(&all_indexes.0);
        let indexer = spawn_indexer(
            Arc::clone(&store),
            shared(&all_indexes),
            options,
            Arc::clone(&probe),
            data_dir.to_owned(),
        )?;
        let sources = source_servers(&store, data_dir, &loaded)?;
        let background = Background::from(&loaded);
        let keys = Arc::clone(&background.keys);
        let catalog = public_catalog(&store, settings);
        let (oai, sru) = public_services((settings, &loaded), (&store, &catalog), &index, &probe);
        let extras = OpacExtras::of(&loaded, &instance);
        let served = (instance.as_str(), &extras);
        let listeners = Listeners::open(&loaded, (&store, &catalog), &index, served)?;
        let kept = (
            loaded.retention.reading_history_days,
            loaded.import_retention,
        );
        let runtime = server_runtime(settings.blocking_threads)?;
        let ran_by = (instance.as_str(), control);
        let works = background.works((data_dir, &store), &settings.lang, ran_by)?;
        let copies = task_copies::Copies::of(data_dir, operations.client(), &loaded.time_zone);
        let tasks = task_ports((&works, &store), &runtime, copies, (&index, &probe));
        let app = web_app(
            Arc::clone(&lock),
            &store,
            all_indexes,
            data_dir,
            (web_config(settings, &loaded), kept, &loaded.ai, &instance),
            (&settings.lang, extras, tasks),
            (
                &sources,
                oai,
                sru,
                elzevir_print::TypstPrinter::new(loaded.templates.clone()),
                (loaded.phone.clone(), health_page::SetUp::of(&loaded, keys)),
            ),
        )?;
        works.reports_by(Some(app.state.clone()));
        let missed = missed_searches_run::Keeper::new(&store, &app.state, &loaded, &instance);
        let held = (&works, &store, data_dir.as_path());
        let mut runs = background.spawn(&runtime, held, app.state.texts(), ran_by)?;
        runs.push(runtime.spawn(missed.clone().run(control.receiver())));
        let result = runtime.block_on(run_http(
            settings,
            control,
            ready,
            app,
            Arc::clone(&probe),
            operations.client(),
        ));
        // The interface holds the tasks, and they hold it.
        works.reports_by(None);
        drop(works);
        // The run holds the store; it ends with the server, or is dropped with the runtime.
        runs.iter().for_each(tokio::task::JoinHandle::abort);
        drop((indexer, listeners));
        // The protocol servers' records, the list of servers and the index, which asks what the
        // public may not see, hold the store too.
        drop((catalog, sources, index));
        // Runtime drop waits for blocking reads; keep the institution lock until all
        // readers are gone and the existing writer has reported its final checkpoint.
        drop(runtime);
        missed.finish();
        operations.finish()?;
        drop(probe);
        result.and(close_store(store))
    })();
    logging::emit(
        &instance,
        result.as_ref().map_or(logging::Event::ServerFailed, |()| {
            logging::Event::ServerStopped
        }),
    );
    result
}

/// The history of the tasks and who runs them, for the page of the tasks.
fn task_ports(
    (works, store): (&Arc<task_works::Works>, &Arc<ElzevirStore>),
    runtime: &tokio::runtime::Runtime,
    copies: task_copies::Copies,
    (index, probe): (&Arc<TantivyIndex>, &Arc<health::Probe>),
) -> (task_copies::History, task_works::Runner) {
    let followed = (Arc::clone(index) as _, Arc::clone(probe));
    let runner = task_works::Runner::new(works, runtime, copies.clone(), followed);
    let store = Arc::clone(store);
    (task_copies::History { store, copies }, runner)
}

/// Serves the staff area on its own address, when it has one. With `protected`, the data
/// directory, it is the HTTPS of the library's network.
async fn serve_staff(
    binding: Option<(tokio::net::TcpListener, elzevir_web::AccessPolicy)>,
    protected: Option<PathBuf>,
    (app, fronts): (axum::Router, elzevir_web::TrustedProxies),
    stop: tokio::sync::watch::Receiver<bool>,
) -> std::io::Result<()> {
    let Some((listener, policy)) = binding else {
        return Ok(());
    };
    if let Some(data) = protected {
        let protected =
            local_https::Protected::open(listener, &data).map_err(std::io::Error::other)?;
        return protected.serve(app, wait_shutdown(stop)).await;
    }
    let app = elzevir_web::behind_proxies(elzevir_web::restrict_access(app, policy), fronts);
    local_listener::serve(listener, app, wait_shutdown(stop)).await
}

/// The library's own servers in front, and who the catalog's address answers.
///
/// The servers in front do not count for the publication: the internet and the tunnel have
/// their own way to tell who asked.
fn who_may_come(
    settings: &server_config::Settings,
) -> Result<(elzevir_web::TrustedProxies, elzevir_web::AccessPolicy), String> {
    let fronts = elzevir_web::TrustedProxies::new(&settings.trusted_proxies)
        .map_err(|error| error.to_string())?;
    let catalog = settings
        .staff
        .catalog_policy()
        .map_err(|error| error.to_string())?;
    Ok((fronts, catalog))
}

async fn run_http(
    settings: &server_config::Settings,
    control: &shutdown::Control,
    ready: impl FnOnce() -> Result<(), String>,
    web: WebRuntime,
    probe: Arc<health::Probe>,
    operations: operations::Client,
) -> Result<(), String> {
    let app = web.router;
    let data_dir = &settings.data_dir;
    let listen = settings.listen;
    let (fronts, catalog_policy) = who_may_come(settings)?;

    #[cfg(unix)]
    local_listener::make_room();
    let mut signals =
        shutdown::Signals::register(control).map_err(|_| "cannot register shutdown signals")?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .map_err(|e| format!("cannot listen on {listen}: {e}"))?;
    let address = listener
        .local_addr()
        .map_err(|e| format!("cannot read listener address: {e}"))?;
    let staff_binding = bind_staff(&settings.staff).await?;
    let staff_address = staff_binding
        .as_ref()
        .map_or(address, |(_, address, _)| *address);
    let catalog_policy = catalog_policy.with_listener_addresses(address, staff_address);
    let health_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "cannot bind local health listener")?;
    let health_address = health_listener
        .local_addr()
        .map_err(|_| "cannot read health listener address")?;
    let admin_listener = admin::transport::Bound::bind(probe.instance())
        .map_err(|_| "cannot bind private administrative endpoint")?;
    let staff_mode = settings
        .staff
        .observed(staff_binding.as_ref().map(|(_, address, _)| *address));
    let _metadata = runtime_info::RuntimeFile::publish(
        data_dir,
        probe.instance(),
        health_address,
        Some(admin_listener.endpoint.clone()),
        Some(address),
        Some(staff_mode),
    )?;
    let health_app = axum::Router::new()
        .route("/health", axum::routing::get(health::endpoint))
        .with_state(Arc::clone(&probe));
    let receiver = control.receiver();
    let (publisher, publication) = publishing::prepare(
        data_dir.clone(),
        settings.staff.clone(),
        app.clone(),
        probe.instance().to_owned(),
    );
    let admin_server = admin::serve(
        admin_listener,
        Arc::clone(&probe),
        (operations, publication),
        web.state,
        control.clone(),
    );
    let health_server =
        local_listener::serve(health_listener, health_app, wait_shutdown(receiver.clone()));
    let staff_server = serve_staff(
        staff_binding.map(|(listener, _, policy)| {
            (
                listener,
                policy.with_listener_addresses(address, staff_address),
            )
        }),
        settings.staff.is_protected().then(|| data_dir.clone()),
        (app.clone(), fronts.clone()),
        receiver,
    );
    logging::emit(probe.instance(), logging::Event::ServerStarted);
    println!("elzevir: listening on http://{address}");
    println!("elzevir: health on http://{health_address}/health");
    let server = local_listener::serve(
        listener,
        elzevir_web::behind_proxies(elzevir_web::restrict_access(app, catalog_policy), fronts),
        wait_shutdown(control.receiver()),
    );
    if !control.requested() {
        ready()?;
    }
    let servers = async {
        // Publishing never fails the local server: its problems show in its own state.
        let publisher = async {
            publisher.run(control.receiver()).await;
            Ok(())
        };
        tokio::try_join!(server, staff_server, health_server, admin_server, publisher)
            .map(drop)
            .map_err(|_| "server listener failed".to_owned())
    };
    tokio::pin!(servers);
    tokio::select! {
        result = &mut servers => result,
        () = signals.wait(control) => {
            tokio::time::timeout(Duration::from_secs(30), &mut servers).await.map_err(|_| "HTTP shutdown deadline exceeded".to_owned())?
        }
    }
}

async fn bind_staff(
    mode: &access_config::StaffMode,
) -> Result<
    Option<(
        tokio::net::TcpListener,
        SocketAddr,
        elzevir_web::AccessPolicy,
    )>,
    String,
> {
    let Some((bind, policy)) = mode
        .staff_policy()
        .map_err(|_| "invalid staff listener policy")?
    else {
        return Ok(None);
    };
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|_| "cannot bind staff listener")?;
    let address = listener
        .local_addr()
        .map_err(|_| "cannot read staff listener address")?;
    Ok(Some((listener, address, policy)))
}

async fn wait_shutdown(receiver: tokio::sync::watch::Receiver<bool>) {
    shutdown::wait(receiver).await;
}

fn set_report_branch(
    data_dir: &Path,
    login: String,
    branch: i64,
    grant: bool,
) -> Result<(), String> {
    if !data_dir.join("elzevir.db").is_file() {
        return Err("institution database not found".into());
    }
    let data = open_store(data_dir)?;
    data.store
        .submit(WriteCommand::Staff(StaffCommand::SetReportBranch {
            login,
            branch,
            grant,
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Takes the second factor away from an account, for who has nobody left to ask
/// (docs/specs/operations/second-factor.md, item 17).
fn remove_second_factor(data_dir: &Path, login: &str) -> Result<(), String> {
    use elzevir_app::second_factor::{SecondFactorCommand, SecondFactors as _};
    use elzevir_app::staff::StaffDirectory as _;
    let data = open_store(data_dir)?;
    let account = data.store.by_login(login).map_err(|e| e.to_string())?;
    let account = account.ok_or_else(|| format!("there is no staff account `{login}`"))?;
    data.store
        .change_second_factor(None, SecondFactorCommand::Remove(account.id))
        .map_err(|e| e.to_string())?;
    println!("elzevir: the second factor of `{login}` was removed");
    Ok(())
}

fn add_staff(data_dir: &Path, login: &str, granted: [(bool, Permission); 7]) -> Result<(), String> {
    let password = if let Ok(password) = std::env::var("ELZEVIR_STAFF_PASSWORD") {
        password
    } else {
        let mut line = String::new();
        std::io::stdin()
            .lock()
            .read_line(&mut line)
            .map_err(|e| format!("cannot read the password: {e}"))?;
        line.trim_end_matches(['\r', '\n']).to_owned()
    };
    elzevir_domain::staff_password::check(&password, login, "")
        .map_err(|refusal| refusal.to_string())?;
    let mut permissions = [Permission::StaffInterface]
        .into_iter()
        .collect::<std::collections::BTreeSet<_>>();
    permissions.extend(
        granted
            .into_iter()
            .filter_map(|(asked, permission)| asked.then_some(permission)),
    );
    let permissions = elzevir_app::staff::with_split_out(permissions);
    let password_hash = hash_password(&password).map_err(|e| e.to_string())?;
    let data = open_store(data_dir)?;
    let outcome = data
        .store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash,
            permissions,
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    let WriteOutput::StaffCreated(id) = outcome else {
        return Err(format!("unexpected answer from the writer: {outcome:?}"));
    };
    println!("elzevir: staff account `{login}` created (id {})", id.0);
    Ok(())
}

fn panel_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|character| {
            !character.is_control()
                && !matches!(character,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect()
}

#[cfg(test)]
mod runtime_tests {
    use super::*;

    #[test]
    fn blocking_threads_follow_the_cores_within_bounds() {
        let of = |cores: usize| blocking_threads(NonZeroUsize::new(cores).unwrap());
        assert_eq!(of(1), 4);
        assert_eq!(of(2), 4);
        assert_eq!(of(4), 8);
        assert_eq!(of(8), 16);
        assert_eq!(of(96), 16);
    }

    #[test]
    fn the_server_runtime_runs_blocking_work_with_one_thread_or_the_default() {
        for asked in [Some(1), None] {
            let runtime = server_runtime(asked).unwrap();
            let answer = runtime.block_on(async { tokio::task::spawn_blocking(|| 7).await });
            assert_eq!(answer.unwrap(), 7);
        }
    }
}

#[cfg(test)]
mod indexer_tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;
    use elzevir_app::catalog::{CatalogCommand, WorkChange};
    use elzevir_app::creating::new_record;
    use elzevir_app::search::{
        FacetCounts, IndexBatch, SearchError, SearchQuery, SearchResults, SearchScope,
    };

    struct PausedIndex {
        cursor: AtomicI64,
        batch_started: Sender<()>,
        finish_batch: Mutex<mpsc::Receiver<()>>,
    }

    impl SearchIndex for PausedIndex {
        fn cursor(&self) -> Result<i64, SearchError> {
            Ok(self.cursor.load(Ordering::Relaxed))
        }

        fn apply(&self, batch: IndexBatch) -> Result<(), SearchError> {
            if self.cursor()? == 0 {
                self.batch_started
                    .send(())
                    .map_err(|e| SearchError(e.to_string()))?;
                self.finish_batch
                    .lock()
                    .map_err(|e| SearchError(e.to_string()))?
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|e| SearchError(e.to_string()))?;
            }
            self.cursor.store(batch.cursor, Ordering::Relaxed);
            Ok(())
        }

        fn search(
            &self,
            _: &SearchQuery<'_>,
            _: SearchScope,
            _: usize,
            _: usize,
        ) -> Result<SearchResults, SearchError> {
            Err(SearchError("search is unused in this test".to_owned()))
        }

        fn among(
            &self,
            _: &[elzevir_domain::catalog::InstanceId],
            _: SearchScope,
            _: Option<elzevir_app::search::Sort>,
            _: usize,
            _: usize,
        ) -> Result<SearchResults, SearchError> {
            Ok(SearchResults {
                total: 0,
                hits: Vec::new(),
            })
        }

        fn facets(&self, _: &SearchQuery<'_>, _: SearchScope) -> Result<FacetCounts, SearchError> {
            Err(SearchError("facets are unused in this test".to_owned()))
        }
    }

    #[test]
    fn stopping_the_indexer_releases_its_store_references() {
        let root = tempfile::tempdir().unwrap();
        let data = open_store(root.path()).unwrap();
        let store = Arc::new(data.store);
        let weak = Arc::downgrade(&store);
        let opener = indexes::Opener::of(root.path(), &store).unwrap();
        let (index, parallelism) = opener.catalog().unwrap();
        let probe = Arc::new(health::Probe::new(Arc::clone(&store)).unwrap());
        {
            let options = IndexOptions {
                parallelism,
                batch: INDEX_BATCH,
            };
            let indexes = open_indexes(&opener, index).unwrap();
            let folder = root.path().to_owned();
            let _worker = spawn_indexer(store, indexes, options, probe, folder).unwrap();
        }
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn stopping_the_indexer_joins_after_the_current_batch_with_effects_pending() {
        let root = tempfile::tempdir().unwrap();
        let data = open_store(root.path()).unwrap();
        let store = Arc::new(data.store);
        for title in ["First work", "Second work"] {
            let record = new_record(vec![WorkChange::Title(title.to_owned())], vec![]).unwrap();
            store
                .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
                    record,
                ))))
                .unwrap()
                .wait()
                .unwrap();
        }
        let probe = Arc::new(health::Probe::new(Arc::clone(&store)).unwrap());
        let (batch_started, started) = mpsc::channel();
        let (finish, finish_batch) = mpsc::channel();
        let index = Arc::new(PausedIndex {
            cursor: AtomicI64::new(0),
            batch_started,
            finish_batch: Mutex::new(finish_batch),
        });
        let options = IndexOptions {
            parallelism: elzevir_app::parallelism::Parallelism::Serial,
            batch: NonZeroUsize::MIN,
        };
        let acquisitions = Arc::new(AcquisitionsIndex::in_memory().unwrap());
        let subscriptions = Arc::new(TantivySubscriptions::in_memory().unwrap());
        let authorities = Arc::new(TantivyAuthorities::in_memory().unwrap());
        let pages = Arc::new(PagesIndex::in_memory().unwrap());
        let lone = Arc::new(TantivyLoneWorks::in_memory().unwrap());
        let loose = Arc::new(LooseTitlesIndex::in_memory().unwrap());
        let indexes = (
            Arc::clone(&index),
            acquisitions,
            subscriptions,
            authorities,
            pages,
            lone,
            loose,
        );
        let folder = root.path().to_owned();
        let mut worker =
            spawn_indexer(Arc::clone(&store), indexes, options, probe, folder).unwrap();

        started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Signal before letting the blocked commit complete, without waiting for join yet.
        drop(worker.stop.take());
        finish.send(()).unwrap();
        let (joined, done) = mpsc::channel();
        let shutdown = std::thread::spawn(move || {
            drop(worker);
            joined.send(()).unwrap();
        });
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        shutdown.join().unwrap();
        assert_eq!(index.cursor().unwrap(), 1);

        let resumed =
            elzevir_app::search::index_pending(&*store, &*store, &*index, &options).unwrap();
        assert_eq!(resumed.effects, 1);
        assert_eq!(index.cursor().unwrap(), 2);
    }
}
