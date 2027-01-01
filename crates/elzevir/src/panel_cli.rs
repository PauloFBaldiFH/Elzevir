// SPDX-License-Identifier: GPL-3.0-or-later
//! Composition boundary: observations enter the TUI without storage dependencies.

use age::secrecy::ExposeSecret as _;
use elzevir_panel::{
    Component, Details, Host, Institution, ObservationRequest, ServerStatus, Snapshot, Storage,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(clap::Args)]
pub(crate) struct PanelArgs {
    /// Use simulated data without querying a server or measuring the host.
    #[arg(long, conflicts_with_all = ["config", "data_dir"])]
    demo: bool,
    /// Institution configuration file.
    #[arg(long)]
    config: Option<PathBuf>,
    /// Data directory, overriding the configuration file.
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Interface language.
    #[arg(long, value_parser = ["en", "pt-BR"])]
    lang: Option<String>,
    /// Draw borders with ASCII characters.
    #[arg(long)]
    ascii: bool,
}

pub(crate) fn run(args: PanelArgs, no_self_update: bool) -> Result<(), String> {
    if args.demo {
        let language = crate::first_use::language(args.lang.as_deref());
        return elzevir_panel::run(language, args.ascii).map_err(|error| error.to_string());
    }
    if !crate::first_use::interactive() {
        return Err("panel requires an interactive terminal (including with --demo)".into());
    }
    let mut input = crate::server_config::ServeArgs::for_status(args.config, args.data_dir);
    input.lang = args.lang;
    crate::panel_startup::open(&input, args.ascii, false, no_self_update, None)
}

/// Arguments of `elzevir open`.
#[derive(clap::Args)]
pub(crate) struct OpenArgs {
    /// The backup file.
    file: PathBuf,
    /// Interface language.
    #[arg(long, value_parser = ["en", "pt-BR"])]
    lang: Option<String>,
}

/// Opens the panel with a backup file in the restore form. The file manager runs this, so
/// it must never check, restore or start anything by itself.
pub(crate) fn open_backup(args: OpenArgs, no_self_update: bool) -> Result<(), String> {
    if !crate::first_use::interactive() {
        return Err("open requires an interactive terminal".into());
    }
    let file = crate::installation::absolute(&args.file)?;
    let file = file.to_str().ok_or("the file name cannot be shown")?;
    let mut input = crate::server_config::ServeArgs::default();
    input.lang = args.lang;
    crate::panel_startup::open(&input, false, false, no_self_update, Some(file))
}

/// What to say of a choice the server has already kept. No job follows it.
fn saved(operation: &elzevir_panel::Operation) -> Option<&'static str> {
    use elzevir_panel::Operation;
    match operation {
        Operation::Policy { time, .. } if time.is_empty() => Some("schedule-off"),
        Operation::Policy { .. } => Some("schedule-saved"),
        Operation::RemoveExpiredCopies => Some("previous-removed"),
        Operation::Cloud(elzevir_panel::CloudOperation::DailyWebdav { enabled, .. }) => {
            Some(if *enabled {
                "folder-auto-started"
            } else {
                "folder-auto-stopped"
            })
        }
        _ => None,
    }
}

fn institution(settings: &crate::server_config::Settings, config: Option<&Path>) -> Institution {
    let library = crate::config::load(&settings.data_dir).ok();
    Institution {
        name: settings.institution_name.clone(),
        configured_listen: config.map(|_| settings.listen),
        configured_access: config.map(|_| crate::addresses::presentation(&settings.staff)),
        language: Some(settings.lang.clone()),
        // A configuration that cannot be read is reported elsewhere; the clock of this
        // computer still shows times the operator recognizes.
        zone_chosen: library.as_ref().is_some_and(|loaded| loaded.zone_chosen),
        time_zone: Some(library.map_or_else(jiff::tz::TimeZone::system, |loaded| loaded.time_zone)),
        managed: managed(),
        password_rule: Some(crate::init::password_message),
    }
}

pub(crate) fn connected(
    settings: &crate::server_config::Settings,
    config: Option<PathBuf>,
    ascii: bool,
    no_self_update: bool,
    backup: Option<&str>,
) -> Result<(), String> {
    let institution = institution(settings, config.as_deref());
    let mut collector = Collector::new(settings.data_dir.clone());
    let reopen = Arc::clone(&collector.reopen);
    let next = program::Next::new(settings, config.as_deref(), ascii);
    collector.config = config;
    collector.no_self_update = no_self_update;
    // Without a thread the panel shows no release news; the panel itself still works.
    collector.release_check = std::thread::Builder::new()
        .name("elzevir-release-check".into())
        .spawn(|| crate::release::latest(&crate::release::Metadata))
        .ok();
    elzevir_panel::run_live_until(
        &settings.lang,
        ascii,
        institution,
        backup,
        move |request| collector.collect(&request),
        || reopen.load(Ordering::Relaxed),
    )
    .map_err(|error| error.to_string())?;
    if reopen.load(Ordering::Relaxed) {
        next.open()
    } else {
        Ok(())
    }
}

/// Whether this program belongs to an installation run by the system's
/// service manager (`install.sh`/`install.ps1` with service options).
pub(crate) fn managed() -> bool {
    crate::installation::program().is_ok_and(|program| crate::installation::managed(&program))
}

#[path = "panel_publication.rs"]
mod publication;
pub(crate) use publication::update_connector;

#[path = "panel_program.rs"]
mod program;

struct PreparedRestore {
    review: elzevir_panel::RestoreReview,
    task: Option<crate::host_jobs::Task>,
}
const RECOVERED_CHANGED: &str = "The recovered file has a different archive ID.";

fn restore_refusal(error: &str) -> &'static str {
    if error == crate::restore_access::NEEDS_ADMINISTRATOR {
        "restore-administrator"
    } else {
        "restore-stale"
    }
}

pub(crate) fn restore_notice(error: &crate::backup_archive::ReadError) -> &'static str {
    use crate::backup_archive::ReadError;
    match error {
        ReadError::Source(_) => "restore-input-unavailable",
        ReadError::Temporary(_) => "restore-temp-unavailable",
        ReadError::Space => "restore-temp-full",
        ReadError::Newer => "restore-newer",
        ReadError::Checksum(_) => "restore-checksum",
        ReadError::Protected => "restore-password-needed",
        ReadError::WrongPassword => "restore-password-wrong",
        ReadError::Other(detail) => match detail.as_str() {
            crate::backup_archive::INVALID_KEY => "restore-invalid-key",
            crate::backup_archive::PRIVATE_KEY_REQUIRED => "restore-private-key",
            crate::backup_archive::KEY_REFUSED => "restore-refused-key",
            RECOVERED_CHANGED => "storage-recovered-changed",
            _ => "restore-invalid",
        },
    }
}

struct Collector {
    restore: Option<PreparedRestore>,
    personal_restore_job: Option<String>,
    directory: PathBuf,
    system: Option<sysinfo::System>,
    cpu_at: Option<Instant>,
    cpu: Option<f32>,
    process_sample: Option<(sysinfo::Pid, u64, Instant)>,
    diagnostics: crate::diagnostics::Context,
    recovery_job: Option<(String, elzevir_panel::CloudOperation)>,
    /// The job that prepares a remote folder and what the panel says when it ends well.
    webdav_setup: Option<(String, &'static str)>,
    /// What became of the last answer to a Google link: the link and the panel's words for it.
    google_answer: Option<(String, &'static str)>,
    /// The link that authorizes, which also ends the wait of the one that comes after it.
    google_link: Option<String>,
    manual_job: Option<String>,
    manual_export_refused: bool,
    operation_result: Option<&'static str>,
    /// The library as it stands after a setting saved here.
    library: Option<Institution>,
    config: Option<PathBuf>,
    latest: Option<crate::release::Latest>,
    release_check: Option<std::thread::JoinHandle<Result<crate::release::Latest, String>>>,
    no_self_update: bool,
    program: program::Program,
    /// Asks the panel to close and give its place to the installed version.
    reopen: Arc<AtomicBool>,
}

impl Collector {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            system: None,
            cpu_at: None,
            restore: None,
            personal_restore_job: None,
            cpu: None,
            process_sample: None,
            diagnostics: crate::diagnostics::Context::default(),
            operation_result: None,
            library: None,
            recovery_job: None,
            webdav_setup: None,
            google_answer: None,
            google_link: None,
            manual_job: None,
            manual_export_refused: false,
            config: None,
            latest: None,
            release_check: None,
            no_self_update: false,
            program: program::Program::observe(),
            reopen: Arc::default(),
        }
    }

    fn collect(&mut self, request: &ObservationRequest) -> Snapshot {
        let observed = crate::status::inspect(&self.directory);
        if observed.state != "stopped"
            && self
                .restore
                .as_ref()
                .is_some_and(|r| r.review.personal_offline)
        {
            self.restore = None;
        }
        let mut operations = self.operations(request);
        self.previous_copies(&mut operations);
        operations.reread_institution.clone_from(&self.library);
        if let Some(id) = &self.personal_restore_job
            && let Some(job) = operations
                .jobs
                .iter()
                .find(|j| j.id == *id && j.action == "op-restore")
        {
            operations.result = Some(job.state);
            if job.state == "op-completed" {
                operations.reread_institution = self.config.as_deref().and_then(|config| {
                    let executable = crate::installation::program().ok()?;
                    let settings = crate::personal_update::require_personal(
                        &executable,
                        &self.directory,
                        config,
                    )
                    .ok()?;
                    Some(institution(&settings, Some(config)))
                });
                if observed.state == "stopped" {
                    operations.result = Some(if operations.reread_institution.is_some() {
                        "restore-offline-done"
                    } else {
                        "restore-stale"
                    });
                }
            }
        }
        let diagnostics = self
            .diagnostics
            .observe(&self.directory, &observed, request);
        let details = observed.health.map(|health| Details {
            version: health.version,
            pid: health.pid,
            uptime_seconds: health.uptime_seconds,
            database: component(health.database),
            indexer: component(health.indexer),
            listen: observed.listen,
        });
        let host = self.host(details.as_ref().map(|detail| detail.pid));
        let status = match (observed.state, details) {
            ("running", Some(details)) => ServerStatus::Running(details),
            ("degraded", Some(details)) => ServerStatus::Degraded(details),
            ("stopped", _) => ServerStatus::Stopped,
            _ => ServerStatus::Unavailable,
        };
        let database_bytes = regular_size(&self.directory.join("elzevir.db"));
        let wal_bytes = match std::fs::symlink_metadata(self.directory.join("elzevir.db-wal")) {
            Ok(metadata) if metadata.is_file() => Some(metadata.len()),
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound && database_bytes.is_some() =>
            {
                Some(0)
            }
            _ => None,
        };
        // Filesystem and host metrics are optional observations, not substitutes for readiness.
        let available_bytes = fs4::available_space(&self.directory).ok();
        Snapshot {
            status,
            storage: Storage {
                database_bytes,
                wal_bytes,
                available_bytes,
                capacity_bytes: fs4::total_space(&self.directory).ok(),
            },
            host,
            diagnostics,
            addresses: self.diagnostics.addresses(),
            operations,
        }
    }

    fn host(&mut self, pid: Option<u32>) -> Host {
        if self.system.is_none() {
            // Unsupported/temporarily unavailable host information stays unknown and is retried.
            self.system = sysinfo::System::new().ok();
        }
        let Some(system) = self.system.as_mut() else {
            return Host::default();
        };
        system.refresh_memory();
        let now = Instant::now();
        if self
            .cpu_at
            .is_none_or(|at| now.duration_since(at) >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL)
        {
            system.refresh_cpu_usage();
            if self.cpu_at.is_some() {
                self.cpu = Some(system.global_cpu_usage())
                    .filter(|n| n.is_finite() && (0.0..=100.0).contains(n));
            }
            self.cpu_at = Some(now);
        }
        let memory = (system.used_memory(), system.total_memory());
        let mut process_cpu = None;
        let mut resident = None;
        let sample = pid.map(sysinfo::Pid::from_u32).and_then(|pid| {
            use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
            let count = system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                true,
                ProcessRefreshKind::nothing().with_memory().with_cpu(),
            );
            let process = system.process(pid).filter(|_| count == 1)?;
            resident = Some(process.memory());
            if self.process_sample.is_some_and(|(old, birth, at)| {
                old == pid
                    && birth == process.start_time()
                    && at.elapsed() >= sysinfo::MINIMUM_CPU_UPDATE_INTERVAL
            }) {
                process_cpu = Some(process.cpu_usage()).filter(|n| n.is_finite() && *n >= 0.0);
            }
            Some((pid, process.start_time(), now))
        });
        self.process_sample = sample;
        Host {
            process_cpu,
            resident,
            cpu_percent: self.cpu,
            memory_bytes: (memory.1 > 0 && memory.0 <= memory.1).then_some(memory),
        }
    }
}

fn regular_size(path: &Path) -> Option<u64> {
    // Refuse links and represent inaccessible measurements as unknown, never zero.
    std::fs::symlink_metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|metadata| metadata.len())
}

fn component(check: crate::health::Check) -> Component {
    match check {
        crate::health::Check::Ok => Component::Ok,
        crate::health::Check::Starting => Component::Starting,
        crate::health::Check::Failed => Component::Failed,
    }
}

impl Collector {
    /// How the remote folder being prepared goes, or what its link waits for.
    fn folder_setup(&self, view: &crate::operations::View) -> Option<&'static str> {
        use crate::operations::{State, StorageFailure};
        let link = view
            .authorization_uri
            .as_deref()
            .filter(|link| crate::object_storage::is_link(link));
        if let Some(link) = link {
            return Some(match &self.google_answer {
                Some((answered, state)) if answered == link => state,
                _ if crate::object_storage::is_activation(link) => "google-enable",
                _ => "google-waiting",
            });
        }
        let (id, ready) = self.webdav_setup.as_ref()?;
        let job = view.jobs.iter().find(|job| &job.id == id)?;
        Some(match (job.state, job.storage_failure) {
            (State::Queued | State::Running, _) => "dav-checking",
            (State::Completed, _) => ready,
            (_, Some(StorageFailure::RemoteDenied)) => "dav-denied",
            (_, Some(StorageFailure::RemoteMissing)) => "dav-missing",
            (_, Some(StorageFailure::AuthorizationRefused)) => "google-refused",
            (_, Some(StorageFailure::AuthorizationExpired)) => "google-expired",
            (_, Some(StorageFailure::AuthorizationKey)) => "google-key-wrong",
            (_, Some(StorageFailure::NoCopies)) => "storage-found-none",
            _ => "dav-failed",
        })
    }

    fn operations(&mut self, request: &ObservationRequest) -> elzevir_panel::Operations {
        self.observe_request(request);
        let destination = crate::object_storage::descriptor(&self.directory);
        let mut result = elzevir_panel::Operations {
            result: self.operation_result,
            manual_job: self.manual_job.clone(),
            manual_export_refused: self.manual_export_refused,
            review: self.restore.as_ref().map(|r| r.review.clone()),
            daily_webdav: destination
                .as_ref()
                .and_then(|((name, _), daily)| daily.map(|limit| (name.clone(), limit))),
            object_destination: destination.map(|(folder, _)| folder),
            backup_folder: Some(self.directory.join("backups")),
            has_legacy_key: crate::backup_archive::regular(&self.directory.join("backup.key"))
                .is_ok(),
            latest: self.latest.as_ref().map(|release| release.tag_name.clone()),
            update_available: self.latest.as_ref().is_some_and(|release| {
                crate::personal_update::newer(&release.tag_name, env!("CARGO_PKG_VERSION"))
            }),
            release_notes: self
                .latest
                .as_ref()
                .and_then(|release| release.body.clone()),
            ..elzevir_panel::Operations::default()
        };
        if let Some((_, binding)) = &result.object_destination {
            result.recovery_copies = crate::object_storage::copies(&self.directory, binding);
        }
        if let Ok(ids) = crate::local_artifacts::ids(&self.directory) {
            result.local_backup = crate::local_artifacts::observation(&self.directory, &ids);
            result.artifacts = crate::local_artifacts::panel_history(&self.directory, &ids);
            result.managed_ids = ids;
        }
        // Unreadable cloud or broker state is shown as unknown in the panel, not as an error.
        result.cloud = crate::cloud::view(&self.directory).ok();
        // Client-side jobs are separate from the daemon that they may need to stop.
        self.host_history(&mut result);
        result.program = self.program.state(&result.jobs, self.no_self_update);
        // Observation failure is represented as missing policy/history, never fake success.
        let Ok(info) = crate::runtime_info::read(&self.directory.join(crate::runtime_info::NAME))
        else {
            return result;
        };
        result.publication = publication::observe(&info, &self.directory);
        let Ok(view) = crate::admin::operations(&info) else {
            return result;
        };
        if let Some(link) = view.authorization_uri.as_deref()
            && crate::object_storage::is_link(link)
            && !crate::object_storage::is_activation(link)
        {
            self.google_link = Some(link.to_owned());
        }
        if let Some(state) = self.folder_setup(&view) {
            result.result = Some(state);
        }
        observe_recovery(
            &self.directory,
            self.recovery_job.as_ref(),
            &view.jobs,
            &mut result,
        );
        result.webdav_attempts = webdav_attempts(&view.jobs, &result);
        observe_schedule(&self.directory, &view, &mut result);
        if result.result == Some("google-ready") && result.keep.is_some() && result.daily.is_none()
        {
            result.result = Some("google-ready-unscheduled");
        }
        result.cloud_authorization_uri = view.authorization_uri;
        // Unreadable sessions leave the list empty; the rest of the panel stays usable.
        result.sessions = crate::admin::sessions(&info).ok();
        for job in view.jobs.iter().rev() {
            if let crate::operations::Task::Verify { id } = &job.task
                && let Some(artifact) = result
                    .artifacts
                    .iter_mut()
                    .find(|a| a.id == *id && a.recheck.is_none())
            {
                artifact.recheck = Some(job_state(job.state));
            }
        }
        result.jobs.extend(
            view.jobs
                .into_iter()
                .rev()
                .map(|job| elzevir_panel::Job {
                    phase: job.phase.map(crate::backup_archive::Phase::label),
                    id: job.id,
                    at: job_time(&job.at),
                    action: match job.task {
                        crate::operations::Task::Backup { .. } => "op-backup-now",
                        crate::operations::Task::ConfigureCloud => "cloud-operation",
                        crate::operations::Task::RecoverWebdav { .. } => "dav-download",
                        crate::operations::Task::ManualWebdav { .. } => "dav-upload",
                        crate::operations::Task::ScheduledWebdav { .. } => "schedule-webdav-copy",
                        crate::operations::Task::CloudBackup { .. } => "cloud-backup",
                        crate::operations::Task::Verify { .. } => "op-backup-verify",
                    },
                    state: job_state(job.state),
                })
                .collect::<Vec<_>>(),
        );
        result.jobs.sort_by(|a, b| b.at.cmp(&a.at));
        result
    }

    fn host_history(&self, result: &mut elzevir_panel::Operations) {
        if let Ok(receipts) = crate::host_jobs::receipts(&self.directory) {
            let exports = receipts.iter().filter(|r| r.action == "export_backup");
            if let Some(latest) = exports
                .clone()
                .map(|r| r.created)
                .max()
                .filter(|at| *at > 0)
            {
                let mut dated = exports.clone().filter(|r| r.created == latest);
                if let Some(receipt) = dated.next()
                    && dated.next().is_none()
                {
                    result.latest_export_failed =
                        Some(matches!(receipt.state.as_str(), "failed" | "interrupted"));
                }
            }
            for entry in &mut result.artifacts {
                let matching = exports
                    .clone()
                    .filter(|r| r.artifact_id.as_ref() == Some(&entry.id));
                if let Some(at) = matching.clone().map(|r| r.created).max() {
                    let mut latest = matching.filter(|r| r.created == at);
                    if let Some(r) = latest.next()
                        && latest.next().is_none()
                    {
                        entry.export_at = receipt_time(at);
                        entry.export = Some(match r.state.as_str() {
                            "completed" => "op-completed",
                            "running" => "op-running",
                            "queued" => "op-queued",
                            "failed" => "op-failed",
                            "interrupted" => "op-interrupted",
                            _ => "panel-unknown",
                        });
                    }
                }
            }
            result.jobs.extend(
                receipts
                    .into_iter()
                    .rev()
                    .map(|receipt| elzevir_panel::Job {
                        phase: None,
                        id: receipt.id,
                        at: receipt_time(receipt.created).unwrap_or_default(),
                        action: match receipt.action.as_str() {
                            "restore" => "op-restore",
                            "restart" => "op-restart",
                            "update" => "op-update",
                            "recover_update" => "op-update-recover",
                            "cloudflare_login" => "op-cloudflare-login",
                            "cloudflare_setup" => "op-cloudflare-setup",
                            "staff_test" => "op-staff-test",
                            "tunnel_test" => "op-tunnel-test",
                            "broker" => "broker-operation",
                            "install_cloudflared" => "op-install-cloudflared",
                            "export_backup" => "op-backup-export",
                            "install_rclone" => "op-install-rclone",
                            _ => "op-reboot",
                        },
                        state: match receipt.state.as_str() {
                            "queued" => "op-queued",
                            "running" => "op-running",
                            "interrupted" => "op-interrupted",
                            "completed" => "op-completed",
                            crate::managed_restore::BEFORE => "restore-before",
                            crate::managed_restore::RECOVERED => "restore-recovered",
                            crate::managed_restore::PENDING => "restore-pending",
                            "undone" => "op-undone",
                            "uncopied" => "op-uncopied",
                            "later_work" => "op-later-work",
                            "unfinished" => "op-unfinished",
                            "unreachable" => "op-unreachable",
                            "denied" => "op-denied",
                            "unsupported" => "broker-unsupported",
                            _ => "op-failed",
                        },
                    }),
            );
        }
    }
    /// Where the newest previous copy is and how many are past retention (D8). Read
    /// on each look, without sizes; unreadable copies leave the lines out.
    fn previous_copies(&self, operations: &mut elzevir_panel::Operations) {
        let Ok(policy) = crate::operations_config::load(&self.directory) else {
            return;
        };
        let Ok(copies) = crate::previous_copies::list(&self.directory, false) else {
            return;
        };
        let days = policy.previous_copy_days;
        let now = jiff::Timestamp::now();
        operations.previous_copy = copies.last().map(|copy| {
            let date = copy
                .kept_until(days)
                .to_zoned(jiff::tz::TimeZone::system())
                .date()
                .to_string();
            (copy.path.display().to_string(), date)
        });
        operations.expired_previous_copies =
            copies.iter().filter(|copy| copy.expired(now, days)).count();
    }

    /// What `elzevir backup remove-previous-copy --expired` does, once the operator confirms.
    fn remove_expired_copies(&self, now: jiff::Timestamp) -> Result<(), String> {
        crate::restore_access::keeper_of_earlier(&self.directory, None)?;
        crate::backup_cli::remove_previous(&self.directory, None, true, true, now).map(drop)
    }

    fn export_backup(&self, id: &str, output: &str) -> Result<(), String> {
        let source = crate::backup_cli::artifact(&self.directory, id)?;
        let target = if output.ends_with(std::path::MAIN_SEPARATOR) {
            std::fs::create_dir_all(output).map_err(|_| "cannot create export folder")?;
            Path::new(output).join(source.file_name().ok_or("artifact name missing")?)
        } else {
            Path::new(output).to_owned()
        };
        crate::backup_cli::export_managed(&self.directory, id, &target, None)
    }
    fn backup_now(
        &mut self,
        info: &crate::runtime_info::RuntimeInfo,
        options: elzevir_panel::BackupOptions,
        folder: &str,
    ) -> Result<(), String> {
        let job = crate::admin::start_selected_backup(info, options)?;
        self.manual_job = Some(job.id.clone());
        if !folder.is_empty() && Path::new(folder) != self.directory.join("backups") {
            self.manual_export_refused = std::path::absolute(folder).ok().is_none_or(|folder| {
                crate::host_jobs::launch(
                    &self.directory,
                    crate::host_jobs::Task::ExportBackup {
                        id: job.id,
                        folder,
                        password: None,
                    },
                )
                .is_err()
            });
        }
        Ok(())
    }
    fn observe_request(&mut self, request: &ObservationRequest) {
        if self
            .release_check
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
            && let Some(check) = self.release_check.take()
            && let Ok(Ok(release)) = check.join()
            && self.latest.is_none()
        {
            self.latest = Some(release);
        }
        if matches!(
            request,
            ObservationRequest::Administrator(..) | ObservationRequest::Operate(_)
        ) {
            self.personal_restore_job = None;
        }
        if let ObservationRequest::Administrator(login, password) = request {
            let created =
                crate::runtime_info::read(&self.directory.join(crate::runtime_info::NAME))
                    .ok()
                    .is_some_and(|info| {
                        crate::admin::create_administrator(&info, login, password.expose()).is_ok()
                    });
            self.operation_result = Some(if created {
                "account-created"
            } else {
                "account-refused"
            });
        }
        if let ObservationRequest::Operate(operation) = request {
            if !matches!(
                operation,
                elzevir_panel::Operation::Cloud(
                    elzevir_panel::CloudOperation::AnswerGoogle { .. }
                        | elzevir_panel::CloudOperation::LeaveGoogle { .. }
                )
            ) {
                self.webdav_setup = None;
            }
            if let elzevir_panel::Operation::Restore { input, key } = operation {
                self.operation_result = Some(match self.validate_restore(input, key) {
                    Ok(()) => "restore-ready",
                    Err(error) => restore_notice(&error),
                });
                return;
            }
            if matches!(operation, elzevir_panel::Operation::BackupNow { .. }) {
                self.manual_job = None;
                self.manual_export_refused = false;
            }
            self.operation_result = Some(match self.operate(operation) {
                // Starting and stopping finish here; there is no job to follow.
                Ok(()) if matches!(operation, elzevir_panel::Operation::Server(_)) => {
                    "op-server-done"
                }
                Err(_) if matches!(operation, elzevir_panel::Operation::Settings { .. }) => {
                    "settings-invalid"
                }
                Err(_) if matches!(operation, elzevir_panel::Operation::TimeZone { .. }) => {
                    "zone-not-saved"
                }
                Err(error) if matches!(operation, elzevir_panel::Operation::Network { .. }) => {
                    crate::library_network::refusal(&error)
                }
                Err(_)
                    if matches!(
                        operation,
                        elzevir_panel::Operation::NetworkCertificate { .. }
                    ) =>
                {
                    "network-certificate-not-saved"
                }
                Err(error) if matches!(operation, elzevir_panel::Operation::ApplyRestore(_)) => {
                    restore_refusal(&error)
                }
                Err(error)
                    if matches!(operation, elzevir_panel::Operation::RemoveExpiredCopies) =>
                {
                    if error == crate::restore_access::NEEDS_ADMINISTRATOR {
                        "previous-administrator"
                    } else {
                        "previous-not-removed"
                    }
                }
                Err(error) if matches!(operation, elzevir_panel::Operation::Publication(_)) => {
                    publication::refusal(&error)
                }
                Ok(()) => publication::accepted(operation)
                    .or_else(|| self.library_saved(operation))
                    .or_else(|| saved(operation))
                    .unwrap_or("op-submitted"),
                Err(error) if error.starts_with("B1:") => "broker-unsupported",
                Err(_) => "op-refused",
            });
        }
    }

    /// After a change in the library's own data: what to say, with the data read again so that
    /// the panel shows it at once.
    fn library_saved(&mut self, operation: &elzevir_panel::Operation) -> Option<&'static str> {
        let said = match operation {
            elzevir_panel::Operation::Settings { .. } => "settings-saved",
            elzevir_panel::Operation::Network { reach } if reach == "here" => "network-closed",
            elzevir_panel::Operation::Network { reach } if reach == "protected" => {
                "network-protected-saved"
            }
            elzevir_panel::Operation::Network { .. } => "network-saved",
            elzevir_panel::Operation::NetworkCertificate { .. } => "network-certificate-saved",
            elzevir_panel::Operation::TimeZone { name } => {
                // The backup schedule keeps the zone it was given.
                let other = crate::operations_config::load(&self.directory)
                    .ok()
                    .and_then(|policy| policy.daily)
                    .is_some_and(|daily| daily.time_zone != *name);
                if other {
                    "zone-saved-schedule"
                } else {
                    "zone-saved"
                }
            }
            _ => return None,
        };
        let directory = Some(self.directory.clone());
        self.library = crate::server_config::ServeArgs::for_status(self.config.clone(), directory)
            .resolve()
            .ok()
            .map(|settings| institution(&settings, self.config.as_deref()));
        Some(said)
    }

    fn validate_restore(
        &mut self,
        input: &str,
        key: &str,
    ) -> Result<(), crate::backup_archive::ReadError> {
        self.restore = None;
        let selected = Path::new(input);
        let input = crate::installation::absolute(selected)
            .map_err(crate::backup_archive::ReadError::Source)?;
        let key = crate::protected_copy::Unlock::typed(&input, key)?;
        let extracted = crate::backup_archive::extract(&input, &key)?;
        let format = if extracted.unencrypted {
            elzevir_panel::BackupFormat::Zstandard
        } else {
            elzevir_panel::BackupFormat::Age
        };
        let m = extracted.manifest.clone();
        // A valid archive may have replaced the download before validation.
        if let Some((_, elzevir_panel::CloudOperation::RecoverObject { id, folder, .. })) =
            &self.recovery_job
            && m.id != *id
            && selected == Path::new(folder).join(format.filename(id))
        {
            self.recovery_job = None;
            return Err(RECOVERED_CHANGED.into());
        }
        if input.parent()
            == self
                .directory
                .join("cloud-downloads")
                .canonicalize()
                .ok()
                .as_deref()
            && input.file_name()
                != Some(std::ffi::OsStr::new(
                    &elzevir_panel::BackupFormat::from_path(&input).filename(&m.id),
                ))
        {
            return Err("downloaded archive identity differs from the selected object".into());
        }
        let (library, cloud) = (extracted.library(), extracted.cloud());
        crate::backup_cli::prepare(extracted, &self.directory, true)?;
        let task = if managed() {
            Some(crate::host_jobs::Task::Restore {
                input: input.clone(),
                key,
                config: self.config.clone(),
                reviewed: crate::managed_restore::signature(&m)?,
            })
        } else {
            self.config.as_deref().and_then(|path| {
                // Validation stays available to running or unbound installations.
                let config = crate::installation::absolute(path).ok()?;
                let _lock = crate::backup_cli::lock(&self.directory).ok()?;
                let reviewed = crate::backup_cli::personal_signature(
                    &self.directory,
                    &config,
                    &m,
                    format == elzevir_panel::BackupFormat::Zstandard,
                )
                .ok()?;
                Some(crate::host_jobs::Task::PersonalRestore {
                    input: input.clone(),
                    key,
                    config,
                    reviewed,
                })
            })
        };
        let managed = crate::local_artifacts::ids(&self.directory)
            .unwrap_or_default()
            .contains(&m.id)
            && crate::backup_cli::artifact(&self.directory, &m.id)?
                .canonicalize()
                .is_ok_and(|owned| owned == input);
        self.restore = Some(PreparedRestore {
            review: elzevir_panel::RestoreReview {
                format,
                personal_offline: matches!(
                    task,
                    Some(crate::host_jobs::Task::PersonalRestore { .. })
                ),
                token: crate::backup_archive::identifier()?,
                id: m.id,
                created: m.created_at,
                scope: m.scope,
                library,
                cloud,
                managed,
                file: input
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            },
            task,
        });
        Ok(())
    }
    /// Hands the answer to a Google link straight to the job that waits for it on this
    /// computer. The worker is busy with that job, so a new one would never start.
    fn answer_google(&mut self, action: &elzevir_panel::CloudOperation) -> bool {
        use elzevir_panel::CloudOperation;
        let (link, answer) = match action {
            CloudOperation::AnswerGoogle { link, address } => {
                (link, crate::object_storage::deliver(link, address))
            }
            CloudOperation::LeaveGoogle { link } => {
                let waiting = self.google_link.as_ref().unwrap_or(link);
                (link, crate::object_storage::give_up(waiting))
            }
            _ => return false,
        };
        let state = match answer {
            Err(error) if error != crate::object_storage::EXPIRED => "google-address-wrong",
            // An expired link disappears by itself: the job says how it ended.
            Ok(()) | Err(_) => "google-continuing",
        };
        self.google_answer = Some((link.clone(), state));
        true
    }

    fn operate(&mut self, operation: &elzevir_panel::Operation) -> Result<(), String> {
        use elzevir_panel::Operation;
        if let Operation::Cloud(action) = operation {
            if self.answer_google(action) {
                return Ok(());
            }
            let info = crate::runtime_info::read(&self.directory.join(crate::runtime_info::NAME))?;
            let job = crate::admin::cloud(&info, crate::cloud::intention(action)?)?;
            let ready = match action {
                elzevir_panel::CloudOperation::ConfigureWebdav { .. }
                | elzevir_panel::CloudOperation::ConfigureS3 { .. } => Some("dav-ready"),
                elzevir_panel::CloudOperation::AuthorizeGoogle { daily: true, .. } => {
                    Some("google-ready")
                }
                elzevir_panel::CloudOperation::AuthorizeGoogle { daily: false, .. } => {
                    Some("google-ready-manual")
                }
                elzevir_panel::CloudOperation::FindCopies { .. } => Some("storage-found"),
                _ => None,
            };
            if let Some(ready) = ready {
                self.webdav_setup = Some((job.id, ready));
            } else if matches!(action, elzevir_panel::CloudOperation::RecoverObject { .. }) {
                self.recovery_job = Some((job.id, action.clone()));
            }
            return Ok(());
        }
        if let Operation::Publication(action) = operation {
            return publication::request(&self.directory, action);
        }
        if matches!(operation, Operation::Reopen) {
            self.reopen.store(true, Ordering::Relaxed);
            return Ok(());
        }
        if let Operation::Server(action) = operation {
            return self.server(*action);
        }
        if let Operation::Settings {
            name,
            listen,
            language,
        } = operation
        {
            return self.settings(name, listen, language);
        }
        if let Operation::Network { reach } = operation {
            return crate::library_network::save(self.config.as_deref(), &self.directory, reach)
                .map_err(str::to_owned);
        }
        if let Operation::NetworkCertificate { output } = operation {
            let certificate = crate::local_https::authority_certificate(&self.directory)?;
            return crate::backup_archive::write_new(Path::new(output), certificate.as_bytes());
        }
        if let Operation::TimeZone { name } = operation {
            return crate::library_zone::save(&self.directory, name);
        }
        if matches!(operation, Operation::RemoveExpiredCopies) {
            return self.remove_expired_copies(jiff::Timestamp::now());
        }
        if matches!(operation, Operation::CheckUpdates) {
            self.latest = Some(crate::release::latest(&crate::release::Metadata)?);
            return Ok(());
        }
        if let Operation::ExportKey { output } = operation {
            let identity = crate::backup_archive::key(&self.directory.join("backup.key"), false)?;
            return crate::backup_archive::write_new(
                Path::new(output),
                identity.to_string().expose_secret().as_bytes(),
            );
        }
        if let Operation::ApplyRestore(review) = operation {
            let prepared = self
                .restore
                .take()
                .filter(|r| r.review == *review)
                .ok_or("restore review expired")?;
            let task = prepared.task.ok_or("read-only restore review")?;
            if review.personal_offline
                && (managed() || crate::status::inspect(&self.directory).state != "stopped")
            {
                return Err("personal restore requires a stopped installation".into());
            }
            // The job runs with this panel's rights, so it would only fail later.
            crate::restore_access::keeper(&self.directory)?;
            let id = crate::host_jobs::launch(&self.directory, task)?;
            self.personal_restore_job = review.personal_offline.then_some(id);
            return Ok(());
        }
        let host = self.host_operation(operation)?;
        if let Some(task) = host {
            crate::host_jobs::launch(&self.directory, task)?;
            return Ok(());
        }
        self.daemon_operation(operation)
    }

    fn daemon_operation(&mut self, operation: &elzevir_panel::Operation) -> Result<(), String> {
        use elzevir_panel::Operation;
        let info = crate::runtime_info::read(&self.directory.join(crate::runtime_info::NAME))?;
        match operation {
            Operation::BackupNow { options, folder } => {
                self.backup_now(&info, *options, folder)?;
            }
            Operation::VerifyArtifact(id) => {
                if !crate::local_artifacts::ids(&self.directory)?.contains(id) {
                    return Err("catalogued backup no longer retained".into());
                }
                crate::admin::verify_backup(&info, id.clone())?;
            }
            Operation::VerifyLatest | Operation::ExportLatest { .. } => {
                let view = crate::admin::operations(&info)?;
                let job = view
                    .jobs
                    .into_iter()
                    .rev()
                    .find(|job| {
                        matches!(
                            job.task,
                            crate::operations::Task::Backup { .. }
                                | crate::operations::Task::CloudBackup { .. }
                        ) && job.state == crate::operations::State::Completed
                            && crate::backup_cli::artifact(&self.directory, &job.id)
                                .is_ok_and(|path| path.is_file())
                    })
                    .ok_or("no completed backup")?;
                if let Operation::ExportLatest { output } = operation {
                    self.export_backup(&job.id, output)?;
                } else {
                    crate::admin::verify_backup(&info, job.id)?;
                }
            }
            Operation::Policy {
                keep,
                time,
                days,
                zone,
            } => {
                let daily = if time.is_empty() {
                    None
                } else {
                    let (hour, minute) = time.split_once(':').ok_or("time must be HH:MM")?;
                    Some(crate::operations_config::Daily {
                        hour: hour.parse().map_err(|_| "invalid hour")?,
                        minute: minute.parse().map_err(|_| "invalid minute")?,
                        time_zone: zone.clone(),
                        days: *days,
                    })
                };
                // The form sets the backups' schedule and retention; the previous copy's
                // retention, set with `elzevir operations policy`, stays as it is.
                let mut policy = crate::admin::operations(&info)?.policy;
                policy.keep = keep.parse().map_err(|_| "invalid retention")?;
                policy.daily = daily;
                crate::admin::backup_policy(&info, policy)?;
            }
            Operation::Cloud(_)
            | Operation::Publication(_)
            | Operation::Server(_)
            | Operation::Settings { .. }
            | Operation::TimeZone { .. }
            | Operation::Network { .. }
            | Operation::NetworkCertificate { .. }
            | Operation::ApplyRestore(_)
            | Operation::Restore { .. }
            | Operation::Restart { .. }
            | Operation::Reboot
            | Operation::RemoveExpiredCopies
            | Operation::Update { .. }
            | Operation::RecoverUpdate
            | Operation::Reopen
            | Operation::CheckUpdates
            | Operation::InstallRclone => {
                return Err("invalid host operation dispatch".to_owned());
            }
            Operation::ExportKey { .. }
            | Operation::ExportArtifact { .. }
            | Operation::ExportCopy { .. } => {
                return Err("invalid export dispatch".to_owned());
            }
        }
        Ok(())
    }
}

impl Collector {
    /// Starts, stops or restarts a personal installation's server, which
    /// has no service manager to ask.
    fn server(&self, action: elzevir_panel::ServerAction) -> Result<(), String> {
        use elzevir_panel::ServerAction;
        if managed() {
            return Err("the service manager starts and stops this server".into());
        }
        if matches!(action, ServerAction::Stop | ServerAction::Restart) {
            crate::background::stop(&self.directory)?;
        }
        if matches!(action, ServerAction::Start | ServerAction::Restart) {
            let executable = crate::installation::program()
                .map_err(|_| "cannot locate the elzevir executable")?;
            let config = self
                .config
                .clone()
                .unwrap_or_else(|| self.directory.join(crate::first_use::CONFIG));
            crate::background::restart(&executable, &self.directory, &config)?;
        }
        Ok(())
    }

    /// Saves the settings form; the server applies it when it restarts.
    fn settings(&self, name: &str, listen: &str, language: &str) -> Result<(), String> {
        let config = self
            .config
            .as_deref()
            .ok_or("settings require a configuration file")?;
        crate::server_config::validate_name(name).map_err(|error| error.to_string())?;
        let listen: std::net::SocketAddr = listen
            .trim()
            .parse()
            .map_err(|_| "address must look like 127.0.0.1:7390")?;
        if listen.port() < elzevir_panel::MIN_PORT {
            return Err("port must be 1024 or above".into());
        }
        let language = language.trim();
        if !crate::server_config::LANGUAGES.contains(&language) {
            return Err("language must be en or pt-BR".into());
        }
        let current = crate::server_config::ServeArgs::for_status(Some(config.to_owned()), None)
            .resolve()
            .map_err(|error| error.to_string())?;
        // The running server holds its own address; any other must be free.
        if listen != current.listen && !crate::listen_port::free(listen) {
            return Err("the new address is in use".into());
        }
        crate::listen_port::rewrite(config, |source| {
            crate::server_config::with_settings(
                source,
                crate::server_config::Edit {
                    name: name.to_owned(),
                    listen,
                    lang: language.to_owned(),
                },
            )
        })
    }

    fn export_task(
        &self,
        id: &str,
        folder: &Path,
        password: &str,
    ) -> Result<crate::host_jobs::Task, String> {
        if !crate::local_artifacts::ids(&self.directory)?
            .iter()
            .any(|entry| entry == id)
        {
            return Err("catalogued backup no longer retained".into());
        }
        if !folder.is_absolute() || folder == self.directory.join("backups") {
            return Err("choose an additional export directory".into());
        }
        Ok(crate::host_jobs::Task::ExportBackup {
            id: id.to_owned(),
            folder: folder.to_owned(),
            password: (!password.is_empty()).then(|| password.to_owned().into()),
        })
    }

    fn host_operation(
        &self,
        operation: &elzevir_panel::Operation,
    ) -> Result<Option<crate::host_jobs::Task>, String> {
        use elzevir_panel::Operation;
        Ok(match operation {
            Operation::ExportArtifact { id, folder } => {
                Some(self.export_task(id, Path::new(folder), "")?)
            }
            Operation::ExportCopy {
                id,
                folder,
                password,
            } => Some(self.export_task(id, Path::new(folder), password)?),
            Operation::InstallRclone => Some(crate::host_jobs::Task::InstallTool {
                tool: crate::managed_tools::Tool::Rclone,
            }),
            Operation::Update { version } => Some(self.program.update(
                &self.directory,
                self.config.as_deref(),
                version,
                self.no_self_update,
            )?),
            Operation::RecoverUpdate => Some(
                self.program
                    .recover(&self.directory, self.config.as_deref())?,
            ),
            Operation::Restart { name } => {
                Some(crate::host_jobs::Task::Restart { name: name.clone() })
            }
            Operation::Reboot => Some(crate::host_jobs::Task::Reboot),
            _ => None,
        })
    }
}

fn job_time(at: &str) -> String {
    at.parse::<jiff::Timestamp>()
        .map_or_else(|_| at.to_owned(), |t| t.strftime("%F %R UTC").to_string())
}

fn observe_schedule(
    directory: &Path,
    view: &crate::operations::View,
    result: &mut elzevir_panel::Operations,
) {
    result.keep = Some(view.policy.keep);
    result.plan_attempts = Some(plan_attempts(&view.jobs));
    result.daily = view
        .policy
        .daily
        .as_ref()
        .map(|daily| format!("{:02}:{:02} {}", daily.hour, daily.minute, daily.time_zone));
    result.days = view
        .policy
        .daily
        .as_ref()
        .map_or_else(Default::default, |daily| daily.days);
    result.next_daily = crate::operations::next_daily(directory, view, jiff::Timestamp::now());
    result.failed_backup = failed_backup(view, jiff::Timestamp::now());
    // Queue order survives clock corrections. Uploads have separate outcomes.
    result.last_local_request = view
        .jobs
        .iter()
        .rev()
        .find(|job| matches!(job.task, crate::operations::Task::Backup { .. }))
        .map(|job| (job_time(&job.at), job_state(job.state)));
}

/// What the panel says while the automatic backup has not succeeded.
fn failed_backup(
    view: &crate::operations::View,
    now: jiff::Timestamp,
) -> Option<elzevir_panel::FailedBackup> {
    use crate::{backup_retries::Retry, operations::Task};
    let retry = crate::backup_retries::local(&view.policy, &view.jobs, now)?;
    let last = view
        .jobs
        .iter()
        .rev()
        .find(|job| matches!(job.task, Task::Backup { .. }))?;
    Some(elzevir_panel::FailedBackup {
        full_disk: last.storage_failure.is_some(),
        retry: match retry {
            Retry::At(at) => Some(job_time(&at.to_string())),
            Retry::Exhausted => None,
        },
    })
}

fn plan_attempts(
    jobs: &[crate::operations::Job],
) -> std::collections::BTreeMap<String, elzevir_panel::PlanAttempt> {
    // The durable queue appends on acceptance. Wall-clock adjustments can reorder timestamps.
    let mut latest = std::collections::BTreeMap::new();
    for job in jobs {
        if let crate::operations::Task::CloudBackup { plan, target } = &job.task {
            latest.insert(
                plan.clone(),
                elzevir_panel::PlanAttempt {
                    id: job.id.clone(),
                    at: job_time(&job.at),
                    state: job_state(job.state),
                    target: target.clone(),
                },
            );
        }
    }
    latest
}

fn webdav_attempts(
    jobs: &[crate::operations::Job],
    ops: &elzevir_panel::Operations,
) -> Vec<elzevir_panel::WebdavAttempt> {
    use crate::operations::{State, StorageFailure, Task};
    let Some((_, current)) = &ops.object_destination else {
        return Vec::new();
    };
    // Keep queue order even if the clock moved backwards between attempts.
    jobs.iter()
        .rev()
        .filter_map(|job| {
            let (Task::ManualWebdav { archive, binding }
            | Task::ScheduledWebdav { archive, binding }) = &job.task
            else {
                return None;
            };
            if current != binding {
                return None;
            }
            let state = match (job.state, job.storage_failure) {
                (State::Queued, _) => "op-queued",
                (State::Running, _) => "dav-sending",
                (State::Completed, _)
                    if ops.recovery_copies.iter().any(|(id, _)| id == archive) =>
                {
                    "dav-confirmed"
                }
                (State::Interrupted, _) => "dav-interrupted",
                (State::Failed, Some(StorageFailure::Integrity)) => "dav-corrupt",
                (State::Failed, Some(StorageFailure::RemoteDenied)) => "dav-denied-upload",
                (State::Failed, Some(StorageFailure::UploadLimit)) => "dav-limit",
                (State::Failed, Some(StorageFailure::RemoteFull)) => "dav-full",
                (State::Failed, Some(StorageFailure::ReadInterrupted)) => "dav-slow",
                _ => "dav-unconfirmed",
            };
            Some(elzevir_panel::WebdavAttempt {
                job: job.id.clone(),
                archive: archive.clone(),
                state,
                damaged: job.damaged_object.clone(),
            })
        })
        .collect()
}

fn observe_recovery(
    directory: &Path,
    recovery_job: Option<&(String, elzevir_panel::CloudOperation)>,
    jobs: &[crate::operations::Job],
    result: &mut elzevir_panel::Operations,
) {
    // Keep local paths in the requesting panel. After restart only the original
    // account and its receipts can identify an attempt in the worker history.
    result.webdav_recoveries = jobs
        .iter()
        .rev()
        .filter_map(|job| {
            let crate::operations::Task::RecoverWebdav { archive, binding } = &job.task else {
                return None;
            };
            has_receipt(result, binding, archive).then(|| elzevir_panel::WebdavAttempt {
                job: job.id.clone(),
                archive: archive.clone(),
                state: recovery_state(job, None),
                damaged: None,
            })
        })
        .collect();
    result.recovery_result = recovery_job.and_then(|(job_id, action)| {
        let elzevir_panel::CloudOperation::RecoverObject {
            id,
            folder,
            binding,
            ..
        } = action
        else {
            return None;
        };
        if !has_receipt(result, binding, id)
            || result
                .webdav_recoveries
                .iter()
                .find(|a| a.archive == *id)
                .is_some_and(|latest| latest.job != *job_id)
        {
            return None;
        }
        // Never substitute a directory if the receipt disappeared between observations.
        let receipt = crate::object_storage::recovery_receipt(directory, id, binding).ok()?;
        let path = Path::new(folder).join(receipt.format.filename(id));
        let job = jobs.iter().find(|job| &job.id == job_id)?;
        let state = recovery_state(job, Some(&path));
        Some(elzevir_panel::WebdavRecovery {
            archive: id.clone(),
            path: path.display().to_string(),
            state,
            retry: matches!(
                job.state,
                crate::operations::State::Failed | crate::operations::State::Interrupted
            )
            .then(|| action.clone()),
        })
    });
}

fn recovery_state(job: &crate::operations::Job, path: Option<&Path>) -> &'static str {
    use crate::operations::{State, StorageFailure};
    match (job.state, job.storage_failure) {
        (State::Completed, _) if path.is_some_and(|p| !matches!(regular_size(p), Some(1..))) => {
            "storage-recovered-unavailable"
        }
        (State::Failed, Some(StorageFailure::DestinationUnavailable)) => {
            "storage-folder-unavailable"
        }
        (State::Failed, Some(StorageFailure::PublicationUncertain)) => {
            "storage-publication-uncertain"
        }
        (State::Failed, Some(StorageFailure::DestinationFull)) => "storage-folder-full",
        (State::Failed, Some(StorageFailure::DestinationUnwritable)) => "storage-folder-unwritable",
        (State::Failed, Some(StorageFailure::Occupied)) => "storage-failed-occupied",
        (State::Failed, Some(StorageFailure::Integrity)) => "storage-failed-integrity",
        (State::Failed, Some(StorageFailure::RemoteDenied)) => "storage-failed-denied",
        (State::Failed, Some(StorageFailure::RemoteMissing)) => "storage-failed-missing",
        (State::Failed, Some(StorageFailure::ReadInterrupted)) => "storage-failed-read",
        _ => job_state(job.state),
    }
}

fn has_receipt(observed: &elzevir_panel::Operations, binding: &str, id: &str) -> bool {
    observed
        .object_destination
        .as_ref()
        .is_some_and(|(_, current)| current == binding)
        && observed.recovery_copies.iter().any(|(copy, _)| copy == id)
}

fn job_state(state: crate::operations::State) -> &'static str {
    match state {
        crate::operations::State::Queued => "op-queued",
        crate::operations::State::Running => "op-running",
        crate::operations::State::Completed => "op-completed",
        crate::operations::State::Failed => "op-failed",
        crate::operations::State::Interrupted => "op-interrupted",
    }
}
fn receipt_time(seconds: i64) -> Option<String> {
    (seconds > 0)
        .then(|| jiff::Timestamp::from_second(seconds).ok())
        .flatten()
        .map(|t| t.strftime("%F %R UTC").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_requires_the_original_receipt_and_only_retries_finished_failures() {
        use crate::operations::State;
        let dir = tempfile::tempdir().unwrap();
        let id = "a".repeat(32);
        let folder = dir.path().join("São José");
        std::fs::create_dir(&folder).unwrap();
        let path = folder.join(elzevir_panel::BackupFormat::Zstandard.filename(&id));
        let request = (
            "job".into(),
            elzevir_panel::CloudOperation::RecoverObject {
                id: id.clone(),
                binding: "one".into(),
                destination: "WebDAV".into(),
                folder: folder.to_str().unwrap().into(),
            },
        );
        let mut jobs = [crate::operations::Job {
            id: "job".into(),
            task: crate::operations::Task::ConfigureCloud,
            at: String::new(),
            state: State::Completed,
            phase: None,
            storage_failure: None,
            damaged_object: None,
        }];
        let mut ops = elzevir_panel::Operations {
            object_destination: Some(("WebDAV".into(), "one".into())),
            recovery_copies: vec![(id.clone(), "previous".into())],
            ..Default::default()
        };
        let observe = |ops: &mut elzevir_panel::Operations, jobs: &[crate::operations::Job]| {
            observe_recovery(dir.path(), Some(&request), jobs, ops);
            ops.recovery_result.as_ref().map(|result| result.state)
        };
        assert_eq!(observe(&mut ops, &jobs), None);
        let receipt = serde_json::json!({
            "binding":"one", "sha256":"f".repeat(64), "format":elzevir_panel::BackupFormat::Zstandard
        });
        std::fs::write(
            dir.path().join(format!("webdav-copy-{id}.json")),
            receipt.to_string(),
        )
        .unwrap();
        assert_eq!(
            observe(&mut ops, &jobs),
            Some("storage-recovered-unavailable")
        );
        std::fs::create_dir(&path).unwrap();
        assert_eq!(
            observe(&mut ops, &jobs),
            Some("storage-recovered-unavailable")
        );
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, b"fixture").unwrap();
        assert_eq!(observe(&mut ops, &jobs), Some("op-completed"));
        assert_eq!(Path::new(&ops.recovery_result.as_ref().unwrap().path), path);
        for state in [
            State::Completed,
            State::Queued,
            State::Running,
            State::Failed,
            State::Interrupted,
        ] {
            jobs[0].state = state;
            assert_eq!(observe(&mut ops, &jobs), Some(job_state(state)));
            let retry = ops.recovery_result.as_ref().unwrap().retry.as_ref();
            assert_eq!(
                retry,
                matches!(state, State::Failed | State::Interrupted).then_some(&request.1)
            );
            ops.object_destination = Some(("WebDAV".into(), "two".into()));
            assert_eq!(observe(&mut ops, &jobs), None);
            ops.object_destination = Some(("WebDAV".into(), "one".into()));
            ops.recovery_copies[0].0 = "b".repeat(32);
            assert_eq!(observe(&mut ops, &jobs), None);
            ops.recovery_copies[0].0 = id.clone();
        }
        ops.recovery_copies.clear();
        assert_eq!(observe(&mut ops, &jobs), None);
    }

    #[test]
    fn recovered_history_uses_queue_order_and_only_current_receipts() {
        use crate::operations::{Job, State, Task};
        let mut ops = elzevir_panel::Operations {
            object_destination: Some(("Library".into(), "current".into())),
            recovery_copies: vec![("copy".into(), "previous".into())],
            ..Default::default()
        };
        let first = Job {
            id: "older".into(),
            at: "2026-12-02T10:00:00Z".into(),
            state: State::Completed,
            phase: None,
            storage_failure: None,
            damaged_object: None,
            task: Task::RecoverWebdav {
                archive: "copy".into(),
                binding: "current".into(),
            },
        };
        let jobs = [
            first.clone(),
            Job {
                id: "newer".into(),
                at: "2026-12-02T09:00:00Z".into(),
                state: State::Interrupted,
                ..first.clone()
            },
            Job {
                task: Task::ConfigureCloud,
                ..first.clone()
            },
            Job {
                task: Task::RecoverWebdav {
                    archive: "copy".into(),
                    binding: "other".into(),
                },
                ..first
            },
        ];
        let dir = tempfile::tempdir().unwrap();
        observe_recovery(dir.path(), None, &jobs, &mut ops);
        assert!(ops.recovery_result.is_none());
        assert_eq!(ops.webdav_recoveries.len(), 2);
        assert_eq!(ops.webdav_recoveries[0].job, "newer");
        assert_eq!(ops.webdav_recoveries[0].state, "op-interrupted");
        assert_eq!(ops.webdav_recoveries[1].state, "op-completed");
        let mut full = jobs[1].clone();
        full.state = State::Failed;
        full.storage_failure = Some(crate::operations::StorageFailure::DestinationFull);
        observe_recovery(dir.path(), None, std::slice::from_ref(&full), &mut ops);
        assert_eq!(ops.webdav_recoveries[0].state, "storage-folder-full");
        full.storage_failure = Some(crate::operations::StorageFailure::PublicationUncertain);
        observe_recovery(dir.path(), None, &[full], &mut ops);
        assert_eq!(
            ops.webdav_recoveries[0].state,
            "storage-publication-uncertain"
        );
        assert!(ops.recovery_result.is_none());
        ops.recovery_copies.clear();
        observe_recovery(dir.path(), None, &jobs, &mut ops);
        assert!(ops.webdav_recoveries.is_empty());
    }

    #[test]
    fn webdav_attempts_use_acceptance_order_and_require_a_receipt_in_this_folder() {
        use crate::operations::{Job, State, Task};
        let mut ops = elzevir_panel::Operations {
            object_destination: Some(("Library".into(), "current".into())),
            ..Default::default()
        };
        let first = Job {
            id: "daily".into(),
            at: "2026-01-01T08:00:00Z".into(),
            state: State::Completed,
            phase: None,
            storage_failure: None,
            damaged_object: None,
            task: Task::ScheduledWebdav {
                archive: "backup".into(),
                binding: "current".into(),
            },
        };
        let jobs = [
            first.clone(),
            Job {
                id: "manual".into(),
                at: "2026-01-01T07:00:00Z".into(),
                state: State::Interrupted,
                task: Task::ManualWebdav {
                    archive: "backup".into(),
                    binding: "current".into(),
                },
                ..first.clone()
            },
            Job {
                id: "other".into(),
                task: Task::ManualWebdav {
                    archive: "backup".into(),
                    binding: "old".into(),
                },
                ..first
            },
        ];
        let attempts = webdav_attempts(&jobs, &ops);
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts[0].state, "dav-interrupted");
        assert_eq!(attempts[1].state, "dav-unconfirmed");
        ops.recovery_copies.push(("backup".into(), "prior".into()));
        let attempts = webdav_attempts(&jobs, &ops);
        assert_eq!(attempts[0].state, "dav-interrupted");
        assert_eq!(attempts[1].state, "dav-confirmed");
    }

    #[test]
    fn schedule_forecast_needs_matching_history_and_keeps_local_results_separate() {
        use crate::operations::{History, Job, State, Task, View};
        use crate::operations_config::{Daily, Policy};
        let root = tempfile::tempdir().unwrap();
        let directory = root.path();
        let path = directory.join("operations-history.json");
        let job = |n: u8, state, task, at: &str| Job {
            id: format!("{n:032x}"),
            state,
            task,
            at: at.into(),
            phase: None,
            storage_failure: None,
            damaged_object: None,
        };
        let local = || Task::Backup {
            options: elzevir_panel::BackupOptions::default(),
        };
        let view = View {
            policy: Policy {
                daily: Some(Daily {
                    hour: 10,
                    minute: 0,
                    time_zone: "UTC".into(),
                    days: elzevir_panel::Weekdays::default(),
                }),
                ..Policy::default()
            },
            jobs: vec![
                job(1, State::Completed, local(), "2026-12-17T10:15:00Z"),
                job(2, State::Interrupted, local(), "2026-12-17T10:12:00Z"),
                job(
                    3,
                    State::Completed,
                    Task::ScheduledWebdav {
                        archive: format!("{:032x}", 1),
                        binding: "b".repeat(64),
                    },
                    "2026-12-17T10:30:00Z",
                ),
            ],
            authorization_uri: None,
        };
        let mut result = elzevir_panel::Operations::default();
        observe_schedule(directory, &view, &mut result);
        assert_eq!(
            result.last_local_request,
            Some(("2026-12-17 10:12 UTC".into(), "op-interrupted"))
        );
        let now = "2026-12-17T10:30:00Z".parse().unwrap();
        let next = || crate::operations::next_daily(directory, &view, now);
        assert!(next().is_none());
        let mut history = History {
            jobs: view.jobs.clone(),
            last_daily: Some("2026-12-17".parse().unwrap()),
            ..History::default()
        };
        std::fs::write(&path, serde_json::to_vec(&history).unwrap()).unwrap();
        assert_eq!(
            next(),
            Some(elzevir_panel::DailyRun::At(
                "2026-12-18T10:00".parse().unwrap()
            ))
        );
        history.jobs.pop();
        std::fs::write(&path, serde_json::to_vec(&history).unwrap()).unwrap();
        assert!(next().is_none());
        std::fs::write(&path, b"unreadable").unwrap();
        assert!(next().is_none());
    }

    #[test]
    fn a_failed_automatic_backup_tells_the_panel_its_reason_and_next_attempt() {
        use crate::operations::{Job, State, StorageFailure, Task, View};
        use crate::operations_config::{Daily, Policy};
        let failed = |at: &str| Job {
            id: "a".repeat(32),
            state: State::Failed,
            task: Task::Backup {
                options: elzevir_panel::BackupOptions::default(),
            },
            at: at.into(),
            phase: None,
            storage_failure: Some(StorageFailure::DestinationFull),
            damaged_object: None,
        };
        let mut view = View {
            policy: Policy {
                daily: Some(Daily {
                    hour: 10,
                    minute: 0,
                    time_zone: "UTC".into(),
                    days: elzevir_panel::Weekdays::default(),
                }),
                ..Policy::default()
            },
            jobs: vec![failed("2026-12-22T10:00:05Z")],
            authorization_uri: None,
        };
        let now = "2026-12-22T10:01:00Z".parse().unwrap();
        let told = failed_backup(&view, now).unwrap();
        assert!(told.full_disk);
        assert_eq!(told.retry.as_deref(), Some("2026-12-22 10:10 UTC"));
        for at in ["10:10:10", "11:11:00", "15:11:30"] {
            view.jobs.push(failed(&format!("2026-12-22T{at}Z")));
        }
        assert_eq!(failed_backup(&view, now).unwrap().retry, None);
        view.jobs.last_mut().unwrap().state = State::Completed;
        assert_eq!(failed_backup(&view, now), None);
    }

    #[test]
    fn plan_attempts_follow_acceptance_order_and_keep_the_observed_destination() {
        use crate::operations::{Job, State, Task};
        let target = elzevir_panel::CloudTarget {
            plan: "p".into(),
            connection: "c".into(),
            folder: "old".into(),
        };
        let first = Job {
            id: "first".into(),
            at: "2026-01-01T12:02:00Z".into(),
            phase: None,
            storage_failure: None,
            damaged_object: None,
            state: State::Completed,
            task: Task::CloudBackup {
                plan: "p".into(),
                target: None,
            },
        };
        let second = Job {
            id: "second".into(),
            at: "2026-01-01T12:01:00Z".into(),
            state: State::Failed,
            task: Task::CloudBackup {
                plan: "p".into(),
                target: Some(target.clone()),
            },
            ..first.clone()
        };
        let legacy = Job {
            task: Task::CloudBackup {
                plan: "other".into(),
                target: None,
            },
            ..first.clone()
        };
        let discovery = Job {
            task: Task::ConfigureCloud,
            ..first.clone()
        };
        let attempts = plan_attempts(&[first, second, legacy, discovery]);
        assert_eq!(attempts.len(), 2);
        assert_eq!(attempts["p"].id, "second");
        assert_eq!(attempts["p"].state, "op-failed");
        assert_eq!(attempts["p"].at, "2026-01-01 12:01 UTC");
        assert_eq!(attempts["p"].target.as_ref(), Some(&target));
        assert_eq!(attempts["other"].target, None);
    }

    #[test]
    fn a_different_valid_archive_cannot_replace_the_recovered_copy_during_review() {
        let dir = tempfile::tempdir().unwrap();
        let data = crate::open_store(dir.path()).unwrap();
        let mut collector = Collector::new(dir.path().into());
        let id = "a".repeat(32);
        let path = dir
            .path()
            .join(elzevir_panel::BackupFormat::Zstandard.filename(&id));
        let other = dir
            .path()
            .join(elzevir_panel::BackupFormat::Zstandard.filename(&"b".repeat(32)));
        let manifest =
            crate::backup_archive::create(dir.path(), "", &other, Some(data.store.readers()))
                .unwrap();
        assert_ne!(manifest.id, id);
        std::fs::rename(other, &path).unwrap();
        let input = path.to_str().unwrap();
        collector.validate_restore(input, "").unwrap();
        collector.recovery_job = Some((
            "job".into(),
            elzevir_panel::CloudOperation::RecoverObject {
                id,
                destination: "WebDAV".into(),
                binding: "one".into(),
                folder: dir.path().to_str().unwrap().into(),
            },
        ));
        collector.observe_request(&ObservationRequest::Operate(
            elzevir_panel::Operation::Restore {
                input: input.into(),
                key: String::new(),
            },
        ));
        assert!(collector.restore.is_none());
        assert_eq!(
            collector.operation_result,
            Some("storage-recovered-changed")
        );
        assert!(collector.recovery_job.is_none());
        assert!(!dir.path().join("host-jobs").exists());
        data.store.shutdown().unwrap();
    }

    #[test]
    fn the_panel_deletes_only_the_copies_whose_time_has_passed() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("library");
        std::fs::create_dir(&directory).unwrap();
        crate::open_store(&directory)
            .unwrap()
            .store
            .shutdown()
            .unwrap();
        let image = root.path().join("one.elzevir.zst");
        crate::backup_cli::snapshot_zst(&directory, Some(image.clone()), false, None).unwrap();
        crate::backup_cli::restore(&image, Path::new(""), &directory, None).unwrap();
        let mut collector = Collector::new(directory.clone());
        let kept = || {
            crate::previous_copies::list(&directory, false)
                .unwrap()
                .len()
        };
        // The copy of today stays, whatever the operator confirmed.
        collector.observe_request(&ObservationRequest::Operate(
            elzevir_panel::Operation::RemoveExpiredCopies,
        ));
        assert_eq!(collector.operation_result, Some("previous-removed"));
        assert_eq!(kept(), 1);
        let later = jiff::Timestamp::now()
            .checked_add(jiff::SignedDuration::from_hours(31 * 24))
            .unwrap();
        collector.remove_expired_copies(later).unwrap();
        assert_eq!(kept(), 0);
        assert!(directory.join("elzevir.db").is_file() && image.is_file());
    }

    #[test]
    fn a_restore_refused_for_missing_rights_is_not_shown_as_a_stale_review() {
        assert_eq!(
            restore_refusal(crate::restore_access::NEEDS_ADMINISTRATOR),
            "restore-administrator"
        );
        assert_eq!(restore_refusal("restore review expired"), "restore-stale");
    }

    #[test]
    fn personal_restore_rechecks_the_archive_configuration_and_lock_before_publication() {
        use crate::backup_cli::{lock, restore_personal};
        use crate::managed_restore::{BEFORE, PENDING};

        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("Target library");
        let config = directory.join("server.toml");
        let original = "[server]\ndata_dir = '.'\n[institution]\nname = 'Target'\n";
        let source = root.path().join("Cópia.elzevir.zst");
        let replacement = root.path().join("another.elzevir.zst");
        {
            let data = crate::open_store(&directory).unwrap();
            std::fs::write(&config, original).unwrap();
            for path in [&source, &replacement] {
                crate::backup_archive::create(
                    &directory,
                    "[institution]\nname = 'Recovered'\n",
                    path,
                    Some(data.store.readers()),
                )
                .unwrap();
            }
            data.store.shutdown().unwrap();
        }
        let mut collector = Collector::new(directory.clone());
        collector.config = Some(config.clone());
        let validate = |collector: &mut Collector| {
            collector
                .validate_restore(source.to_str().unwrap(), "")
                .unwrap();
            collector.restore.as_ref().unwrap().review.clone()
        };
        let submit = |collector: &mut Collector, review| {
            collector.operate(&elzevir_panel::Operation::ApplyRestore(review))
        };
        let busy = lock(&directory).unwrap();
        let read_only = validate(&mut collector);
        assert!(!read_only.personal_offline);
        drop(busy);
        assert!(submit(&mut collector, read_only).is_err());
        let review = validate(&mut collector);
        assert!(review.personal_offline);
        let Some(crate::host_jobs::Task::PersonalRestore {
            input,
            key,
            config: target,
            reviewed,
        }) = collector.restore.as_ref().unwrap().task.clone()
        else {
            panic!("the offline review must have a personal task");
        };
        let apply = || restore_personal(&directory, &input, &key, &target, &reviewed);
        let busy = lock(&directory).unwrap();
        assert_eq!(apply().unwrap_err(), BEFORE);
        assert!(submit(&mut collector, review.clone()).is_err());
        drop(busy);
        assert!(submit(&mut collector, review).is_err());
        assert!(!directory.join("host-jobs").exists());

        let journal = directory.join("elzevir-restore.json");
        std::fs::write(&journal, b"pending").unwrap();
        assert_eq!(apply().unwrap_err(), PENDING);
        assert_eq!(std::fs::read(&journal).unwrap(), b"pending");
        std::fs::remove_file(journal).unwrap();

        let wal = directory.join("elzevir.db-wal");
        assert!(!wal.exists());
        std::fs::write(&wal, b"changed").unwrap();
        assert_eq!(apply().unwrap_err(), BEFORE);
        std::fs::remove_file(wal).unwrap();
        std::fs::write(&config, original.replace("Target", "Changed")).unwrap();
        assert_eq!(apply().unwrap_err(), BEFORE);
        std::fs::write(&config, original).unwrap();
        std::fs::rename(&source, root.path().join("saved")).unwrap();
        std::fs::rename(&replacement, &source).unwrap();
        assert_eq!(apply().unwrap_err(), BEFORE);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), original);
        std::fs::rename(&source, &replacement).unwrap();
        std::fs::rename(root.path().join("saved"), &source).unwrap();
        apply().unwrap();
        assert!(
            std::fs::read_to_string(config)
                .unwrap()
                .contains("Recovered")
        );
        assert_eq!(crate::status::inspect(&directory).state, "stopped");
        assert!(!crate::restore_journal::pending(&directory));
        let images = root
            .path()
            .read_dir()
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().join("database.sqlite").is_file())
            .count();
        assert_eq!(images, 1);
        elzevir_store::inspect_snapshot(&directory.join("elzevir.db")).unwrap();
    }

    fn invalid_archive(path: &Path, schema: u8, database_schema: i64) {
        let manifest = serde_json::json!({
            "schema":schema, "scope":"database", "id":"a".repeat(32),
            "created_at":"2026-01-01T00:00:00Z", "version":"test", "database_schema":database_schema,
            "entries":[{"name":"database.sqlite", "bytes":4, "sha256":"0".repeat(64)}]
        });
        let json = serde_json::to_vec(&manifest).unwrap();
        let output = std::fs::File::create(path).unwrap();
        let mut archive = tar::Builder::new(zstd::Encoder::new(output, 1).unwrap());
        for (name, bytes) in [
            ("manifest.json", json.as_slice()),
            ("database.sqlite", b"test"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(bytes.len() as u64);
            header.set_cksum();
            archive.append_data(&mut header, name, bytes).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn restore_failure_notices_revoke_the_previous_review() {
        let dir = tempfile::tempdir().unwrap();
        let data = crate::open_store(dir.path()).unwrap();
        let mut collector = Collector::new(dir.path().into());
        let good = dir.path().join("good.elzevir.zst");
        crate::backup_archive::create(dir.path(), "", &good, Some(data.store.readers())).unwrap();
        let source = dir.path().join("private-name.elzevir.zst");
        let future = elzevir_store::supported_schema_version() + 1;
        for (format, database, notice) in [
            (None, 1, "restore-input-unavailable"),
            (Some(0), 1, "restore-invalid"),
            (Some(4), 1, "restore-newer"),
            (Some(2), future, "restore-newer"),
            (Some(2), 1, "restore-checksum"),
        ] {
            collector
                .validate_restore(good.to_str().unwrap(), "")
                .unwrap();
            let review = collector.restore.as_ref().unwrap().review.clone();
            if let Some(schema) = format {
                invalid_archive(&source, schema, database);
            }
            collector.observe_request(&ObservationRequest::Operate(
                elzevir_panel::Operation::Restore {
                    input: source.to_str().unwrap().into(),
                    key: String::new(),
                },
            ));
            assert_eq!(collector.operation_result, Some(notice));
            assert!(collector.restore.is_none());
            assert!(
                collector
                    .operate(&elzevir_panel::Operation::ApplyRestore(review))
                    .is_err()
            );
            assert!(!dir.path().join("host-jobs").exists());
        }
        data.store.shutdown().unwrap();
    }

    #[test]
    fn validating_a_replaced_archive_leaves_the_active_institution_and_clears_review() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        let mut collector = Collector::new(directory.path().into());
        let source = directory.path().join("old.age");
        let key = directory.path().join("fixture.key");
        crate::backup_archive::write_new(
            &source,
            include_bytes!("../tests/data/gzip-v1/library.age"),
        )
        .unwrap();
        crate::backup_archive::write_new(&key, include_bytes!("../tests/data/gzip-v1/fixture.key"))
            .unwrap();
        collector
            .validate_restore(source.to_str().unwrap(), key.to_str().unwrap())
            .unwrap();
        let reviewed = collector.restore.as_ref().unwrap().review.clone();
        assert!(!reviewed.managed);
        std::fs::write(&source, b"partial archive").unwrap();
        assert!(
            collector
                .validate_restore(source.to_str().unwrap(), key.to_str().unwrap())
                .is_err()
        );
        assert!(
            collector
                .operate(&elzevir_panel::Operation::ApplyRestore(reviewed))
                .is_err()
        );
        assert!(!directory.path().join("host-jobs").exists());
        assert!(crate::backup_cli::lock(directory.path()).is_err());
        data.store.shutdown().unwrap();
    }

    #[test]
    fn sampling_neither_initializes_nor_opens_a_database() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        let mut collector = Collector::new(missing.clone());
        let unknown = collector.collect(&ObservationRequest::Poll);
        assert!(matches!(unknown.status, ServerStatus::Unavailable));
        assert!(!missing.exists());
        let file = root.path().join("elzevir.db");
        std::fs::write(&file, "not a database").unwrap();
        let observed = Collector::new(root.path().to_owned()).collect(&ObservationRequest::Poll);
        assert_eq!(observed.storage.database_bytes, Some(14));
        assert_eq!(observed.storage.wal_bytes, Some(0));
        assert!(observed.host.cpu_percent.is_none());
        assert_eq!(std::fs::read_to_string(file).unwrap(), "not a database");
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 1);
    }
}
