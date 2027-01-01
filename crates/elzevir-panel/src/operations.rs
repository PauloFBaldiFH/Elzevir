// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit operator intentions and safe projections of background jobs.

use crate::Weekdays;

/// An operation confirmed by the user, delivered once to the composition boundary.
#[derive(Clone, PartialEq, Eq)]
pub enum Operation {
    /// Cloud configuration through the limited service worker.
    Cloud(crate::CloudOperation),
    /// Publishing on the internet with the server's own HTTPS.
    Publication(crate::PublicationAction),
    /// Install or update the verified official rclone binary.
    InstallRclone,
    /// Fetch metadata for the latest official release.
    CheckUpdates,
    /// Finish or undo the update of this program that stopped halfway.
    RecoverUpdate,
    /// Install a release of this program.
    Update {
        /// Version tag, or `latest` when no release was observed yet.
        version: String,
    },
    /// Leave this panel for the one of the version just installed.
    Reopen,
    /// Start, stop or restart the background server of a personal
    /// installation, which has no service manager.
    Server(ServerAction),
    /// Change the institution's name, listen address and language in its
    /// configuration file; the server applies them when it restarts.
    Settings {
        /// Institution name shown in the catalog.
        name: String,
        /// Listen address, host and port.
        listen: String,
        /// Interface language, `en` or `pt-BR`.
        language: String,
    },
    /// Choose who opens the library on its own network; the server applies it when it restarts.
    Network {
        /// `here`, `catalog`, `protected` or `all`: nobody else, the catalog alone, or the
        /// staff area too, with or without encryption.
        reach: String,
    },
    /// Save the public certificate that the other computers of the network install.
    NetworkCertificate {
        /// User-selected destination.
        output: String,
    },
    /// Choose the library's time zone in its data folder; the server applies it when it restarts.
    TimeZone {
        /// IANA name, such as `America/Bahia`.
        name: String,
    },
    /// Restart the selected managed service.
    Restart {
        /// Managed service name.
        name: String,
    },
    /// Request an operating-system reboot.
    Reboot,
    /// Delete the copies that earlier restores kept and whose time has passed.
    RemoveExpiredCopies,
    /// Create an encrypted managed backup.
    BackupNow {
        /// Scope and compression.
        options: crate::BackupOptions,
        /// Optional export directory on the operator's host.
        folder: String,
    },
    /// Recheck this specific catalogue entry.
    VerifyArtifact(String),
    /// Export the selected entry to a directory on the operator host.
    ExportArtifact {
        /// Stable catalogue identity.
        id: String,
        /// Additional destination directory.
        folder: String,
    },
    /// Export the selected entry to a directory, after saying what it holds, with a password
    /// when the person wants one.
    ExportCopy {
        /// Stable catalogue identity.
        id: String,
        /// Additional destination directory.
        folder: String,
        /// Empty for a copy without one. It never enters debug output or the history of tasks.
        password: zeroize::Zeroizing<String>,
    },
    /// Authenticate the newest completed managed backup.
    VerifyLatest,
    /// Export a completed encrypted backup to a new file.
    ExportLatest {
        /// User-selected destination.
        output: String,
    },
    /// Export the recovery key to a new private file.
    ExportKey {
        /// User-selected destination.
        output: String,
    },
    /// Restore an authenticated backup to a stopped institution.
    Restore {
        /// Encrypted archive path.
        input: String,
        /// Private recovery key path.
        key: String,
    },
    /// Apply the session-bound review after confirmation.
    ApplyRestore(RestoreReview),
    /// Replace local retention and optional daily scheduling.
    Policy {
        /// Number of snapshots retained.
        keep: String,
        /// Optional time, HH:MM; empty disables it.
        time: String,
        /// Days on which it runs.
        days: Weekdays,
        /// Explicit IANA time zone.
        zone: String,
    },
}

// An operation may carry a password, so only its name enters debug output.
impl std::fmt::Debug for Operation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.key())
    }
}

impl Operation {
    /// Whether open staff sessions end when this runs.
    pub(crate) const fn interrupts(&self) -> bool {
        matches!(
            self,
            Self::Server(ServerAction::Stop | ServerAction::Restart)
                | Self::Restart { .. }
                | Self::Reboot
                | Self::Update { .. }
                | Self::RecoverUpdate
        )
    }

    /// Translation key identifying this action in its confirmation.
    #[must_use]
    pub const fn key(&self) -> &'static str {
        match self {
            Self::Cloud(action) => action.key(),
            Self::Publication(action) => action.key(),
            Self::InstallRclone => "op-install-rclone",
            Self::CheckUpdates => "op-update-check",
            Self::RecoverUpdate => "op-update-recover",
            Self::Reopen => "version-reopen",
            Self::Update { .. } => "op-update",
            Self::Server(action) => action.key(),
            Self::Settings { .. } => "op-settings",
            Self::TimeZone { .. } => "zone-title",
            Self::Network { .. } => "network-title",
            Self::NetworkCertificate { .. } => "network-certificate-title",
            Self::Restart { .. } => "op-restart",
            Self::Reboot => "op-reboot",
            Self::RemoveExpiredCopies => "op-previous-remove",
            Self::BackupNow { .. } => "op-backup-now",
            Self::VerifyArtifact(_) => "bc-verify-selected",
            Self::VerifyLatest => "op-backup-verify",
            Self::ExportArtifact { .. } => "bc-copy-selected",
            Self::ExportCopy { .. } => "bc-copy-protect",
            Self::ExportLatest { .. } => "op-backup-export",
            Self::ExportKey { .. } => "op-key-export",
            Self::Restore { .. } => "restore-validate",
            Self::ApplyRestore(_) => "op-restore",
            Self::Policy { .. } => "op-policy",
        }
    }
}

/// What to do with a personal installation's server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerAction {
    /// Start it in the background; nothing happens when it already runs.
    Start,
    /// Stop it in order; the catalog and the staff interface go offline.
    Stop,
    /// Stop, then start again.
    Restart,
}

impl ServerAction {
    pub(crate) fn applies_to(self, status: Option<&crate::ServerStatus>) -> bool {
        use crate::ServerStatus::{Degraded, Running, Stopped};
        matches!(
            (self, status),
            (Self::Start, Some(Stopped))
                | (Self::Stop | Self::Restart, Some(Running(_) | Degraded(_)))
        )
    }

    /// Translation key of the confirmation.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Start => "op-server-start",
            Self::Stop => "op-server-stop",
            Self::Restart => "op-server-restart",
        }
    }
}

/// One safe job observation; arbitrary server messages do not enter the UI.
#[derive(Debug, Clone)]
pub struct Job {
    /// Last durable backup phase, including the phase of failure.
    pub phase: Option<&'static str>,
    /// Random job identity.
    pub id: String,
    /// Known translation key for the action.
    pub action: &'static str,
    /// Known translation key for the outcome.
    pub state: &'static str,
    /// Validated timestamp.
    pub at: String,
}

/// Public metadata of a fully authenticated archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreReview {
    /// One-use handle bound to the operator session.
    pub token: String,
    /// Name of the library in the backup, when the backup holds its settings.
    pub library: Option<String>,
    /// The backup holds cloud connections or schedules, which wait after the restore.
    pub cloud: bool,
    /// Archive identity.
    pub id: String,
    /// Format verified while opening the archive.
    pub format: BackupFormat,
    /// Archive basename.
    pub file: String,
    /// Manifest timestamp.
    pub created: String,
    /// Authenticated backup scope.
    pub scope: crate::BackupScope,
    /// The personal installation was stopped and bound to its configuration at validation.
    pub personal_offline: bool,
    /// The artifact belongs to the selected institution's catalog.
    pub managed: bool,
}

/// Local evidence of backups authenticated before publication.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocalBackup {
    /// Catalog or corresponding artifact could not be confirmed.
    #[default]
    Unknown,
    /// No managed or unclassified artifacts in the backup directory.
    Empty,
    /// The latest catalog entry corresponds to a published regular file.
    Verified,
}

/// Format of a managed backup. Receipts written before Zstandard used age.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackupFormat {
    /// Encrypted historical backup.
    #[default]
    Age,
    /// Keyless Zstandard archive.
    Zstandard,
}

impl BackupFormat {
    /// Filename derived solely from the institution-issued ID and format.
    #[must_use]
    pub fn filename(self, id: &str) -> String {
        match self {
            Self::Age => format!("elzevir-{id}.age"),
            Self::Zstandard => format!("elzevir-{id}.elzevir.zst"),
        }
    }

    /// Read the identity and format from an exact managed filename.
    #[must_use]
    pub fn parse_filename(name: &str) -> Option<(&str, Self)> {
        let stem = name.strip_prefix("elzevir-")?;
        let (id, format) = stem
            .strip_suffix(".elzevir.zst")
            .map(|id| (id, Self::Zstandard))
            .or_else(|| stem.strip_suffix(".age").map(|id| (id, Self::Age)))?;
        (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some((id, format))
    }

    /// Format inferred from a managed archive path.
    #[must_use]
    pub fn from_path(path: &std::path::Path) -> Self {
        if path.extension().is_some_and(|ext| ext == "zst") {
            Self::Zstandard
        } else {
            Self::Age
        }
    }
}

/// A retained catalogue entry, newest entries first.
#[derive(Debug, Clone, Default)]
pub struct BackupArtifact {
    /// Storage format observed for this entry.
    pub format: BackupFormat,
    /// Stable identifier assigned by the institution.
    pub id: String,
    /// Byte count of a regular published archive, absent when inaccessible.
    pub bytes: Option<u64>,
    /// Filesystem modification time in UTC.
    pub modified: Option<String>,
    /// Latest attributable export receipt, when the latest result is unambiguous.
    pub export: Option<&'static str>,
    /// Creation time of the most recent attributable export request.
    pub export_at: Option<String>,
    /// Latest explicit recheck observed for this archive in the daemon history.
    pub recheck: Option<&'static str>,
}
/// Latest cloud-backup request accepted for one plan in the retained worker history.
#[derive(Debug, Clone)]
pub struct PlanAttempt {
    /// Job ID shared with its managed local archive.
    pub id: String,
    /// Acceptance time displayed in UTC.
    pub at: String,
    /// Known translation key for the durable job state.
    pub state: &'static str,
    /// Destination captured by the request when available.
    pub target: Option<crate::CloudTarget>,
}
/// A transfer for the currently configured account and folder.
#[derive(Debug, Clone)]
pub struct WebdavAttempt {
    /// Durable request ID, separate from the archive ID.
    pub job: String,
    /// Identity of the managed local archive.
    pub archive: String,
    /// Observed outcome, using a known translation key.
    pub state: &'static str,
    /// The object of the remote folder to delete, when it is the one that is damaged.
    pub damaged: Option<String>,
}

/// Last recovery requested by this panel for the current `WebDAV` destination.
#[derive(Debug, Clone)]
pub struct WebdavRecovery {
    /// Archive ID from the reviewed receipt.
    pub archive: String,
    /// Expected local output, including the filename.
    pub path: String,
    /// Translation key for the worker outcome or file availability.
    pub state: &'static str,
    /// Previous inputs for explicit review after failure or interruption.
    pub retry: Option<crate::CloudOperation>,
}

/// Next local backup eligibility in the policy's time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DailyRun {
    /// Today's time has passed and the worker has not claimed it yet.
    Due,
    /// The next eligible wall clock time. The worker may be busy then.
    At(jiff::civil::DateTime),
}

/// An automatic backup that failed and what the server does next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedBackup {
    /// The disk had no room for it.
    pub full_disk: bool,
    /// UTC time of the next attempt, absent when the server waits for the next date.
    pub retry: Option<String>,
}

/// Operational state from the selected institution.
#[derive(Debug, Clone, Default)]
pub struct Operations {
    /// A legacy recovery key exists in this institution.
    pub has_legacy_key: bool,
    /// Uploads to the current folder in reverse acceptance order.
    pub webdav_attempts: Vec<WebdavAttempt>,
    /// Downloads with a matching recovery receipt, latest accepted request first.
    pub webdav_recoveries: Vec<WebdavAttempt>,
    /// Receipts for the currently authorized folder, newest first.
    pub recovery_copies: Vec<(String, String)>,
    /// Latest recovery requested in this panel and its worker state.
    pub recovery_result: Option<WebdavRecovery>,
    /// Authorized destination and byte limit for daily local backups.
    pub daily_webdav: Option<(String, u64)>,
    /// Optional manual `WebDAV` destination (display name and identity).
    pub object_destination: Option<(String, String)>,
    /// The library read again, after a restore or a setting saved here.
    pub reread_institution: Option<crate::Institution>,
    /// The newest previous copy a restore kept beside the institution: its folder and
    /// the end of its retention (backup.md, "The previous copy").
    pub previous_copy: Option<(String, String)>,
    /// How many previous copies are past their retention.
    pub expired_previous_copies: usize,
    /// Completed validation awaiting review.
    pub review: Option<RestoreReview>,
    /// Result of checking the local catalog and the retained file.
    pub local_backup: LocalBackup,
    /// Whether the latest dated export receipt records a failure.
    pub latest_export_failed: Option<bool>,
    /// Identities in the institution's local ownership catalog.
    pub managed_ids: Vec<String>,
    /// Operator-visible default managed backup directory.
    pub backup_folder: Option<std::path::PathBuf>,
    /// Up to 365 recently retained entries, including missing files.
    pub artifacts: Vec<BackupArtifact>,
    /// Identity returned by this session's last manual creation request.
    pub manual_job: Option<String>,
    /// Export helper could not start after the server accepted the manual backup.
    pub manual_export_refused: bool,
    /// Retention, when the policy could be read.
    pub keep: Option<u16>,
    /// Daily wall-clock time and IANA time zone, when enabled.
    pub daily: Option<String>,
    /// Days of the week of that schedule.
    pub days: Weekdays,
    /// Daily forecast when both the policy and durable calendar were observed.
    pub next_daily: Option<DailyRun>,
    /// The automatic backup of the latest scheduled time has not succeeded yet.
    pub failed_backup: Option<FailedBackup>,
    /// UTC acceptance time and state of the last local request, manual or scheduled.
    pub last_local_request: Option<(String, &'static str)>,
    /// At most 64 recognized job observations.
    pub jobs: Vec<Job>,
    /// Latest request per plan, absent when the worker history could not be read.
    pub plan_attempts: Option<std::collections::BTreeMap<String, PlanAttempt>>,
    /// Most recent client action result, expressed by a known translation key.
    pub result: Option<&'static str>,
    /// Current server session count; absent when no trusted observation is available.
    pub sessions: Option<usize>,
    /// Latest version, only after a successful explicit metadata check.
    pub latest: Option<String>,
    /// The available release is newer than the installed program.
    pub update_available: bool,
    /// What is happening to the program itself.
    pub program: ProgramState,
    /// Bounded plain-text official release notes.
    pub release_notes: Option<String>,
    /// Worker-validated loopback URL for an active rclone authorization.
    pub cloud_authorization_uri: Option<String>,
    /// The publication, absent when no running server reports one.
    pub publication: Option<crate::Publication>,
    /// Safe cloud connection metadata.
    pub cloud: Option<crate::CloudView>,
}

/// What is happening to the installed program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProgramState {
    /// This panel runs the installed version.
    #[default]
    Settled,
    /// An update is at work, in this step.
    Updating(UpdateStep),
    /// An update stopped halfway and nobody is finishing it.
    Unfinished,
    /// Another version was installed after this panel opened.
    Replaced,
    /// A package manager or the desktop window updates this program.
    Elsewhere,
}

/// The steps of an update, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStep {
    /// The release is being downloaded and checked.
    Downloading,
    /// The library stopped for the backup.
    Copying,
    /// The new version takes the place of the old one.
    Exchanging,
    /// The new version starts and must answer.
    Starting,
    /// It did not work; the previous version and its data come back.
    Returning,
}

impl UpdateStep {
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Downloading => "version-downloading",
            Self::Copying => "version-copying",
            Self::Exchanging => "version-exchanging",
            Self::Starting => "version-starting",
            Self::Returning => "version-returning",
        }
    }
}

/// Bounded editing and confirmation, without access to operating-system resources.
pub struct Form {
    /// Action currently being prepared.
    pub operation: Operation,
    /// Current field, or confirmation when all fields have been entered.
    pub field: usize,
    /// Values under edit, at most eight fields of 512 Unicode scalar values each.
    pub values: Vec<String>,
    /// Current restore path check for each input.
    pub(crate) target_page: usize,
    pub(crate) checks: [crate::restore_paths::Checked; 2],
    /// The backup was picked in the list, so it is checked as soon as it proves readable.
    pub(crate) check_when_readable: bool,
    /// Localized paste feedback.
    pub(crate) notice: Option<&'static str>,
    /// Translation keys for the fields.
    pub labels: Vec<&'static str>,
}
/// The fewest characters of the password of an exported copy.
pub const COPY_PASSWORD_LENGTH: usize = 8;
/// The field with the password of a copy, masked.
pub(crate) const COPY_PASSWORD: &str = "copy-password";
/// The field where the same password is typed again, masked.
pub(crate) const COPY_PASSWORD_AGAIN: &str = "copy-password-again";
/// The field with the password of a copy to restore, masked.
pub(crate) const RESTORE_PASSWORD: &str = "restore-password";

/// The field that marks days of the week instead of picking one value.
pub(crate) const DAYS: &str = "op-days";

/// Fields answered by picking one of fixed values, with the translation
/// key of each value's button.
#[must_use]
pub(crate) fn choices(label: &str) -> Option<&'static [(&'static str, &'static str)]> {
    match label {
        crate::publication::DECISION => {
            Some(&[("back", "restore-back"), ("publish", "publish-start")])
        }
        crate::publication::REACH => Some(&[
            ("catalog", "publish-reach-catalog"),
            ("all", "publish-reach-all"),
        ]),
        crate::network_view::REACH => Some(crate::network_view::CHOICES),
        "restore-decision" => Some(&[("back", "restore-back"), ("apply", "restore-apply")]),
        crate::publication::ROUTE => Some(&[
            ("direct", "publish-route-direct"),
            ("tunnel", "publish-route-tunnel"),
        ]),
        crate::cloud::KIND => Some(&[
            ("google", "storage-google"),
            ("s3", "storage-s3"),
            ("webdav", "storage-webdav"),
        ]),
        crate::cloud::GOOGLE_DAILY => {
            Some(&[("yes", "google-daily-yes"), ("no", "google-daily-no")])
        }
        "backup-scope" => Some(&[("full", "backup-full"), ("database", "backup-db")]),
        "backup-compression" => Some(&[
            ("fast", "backup-fast"),
            ("balanced", "backup-balanced"),
            ("compact", "backup-compact"),
        ]),
        "settings-language" => Some(&[("en", "language-en"), ("pt-BR", "language-pt-BR")]),
        DAYS => Some(&[
            ("1", "day-1"),
            ("2", "day-2"),
            ("3", "day-3"),
            ("4", "day-4"),
            ("5", "day-5"),
            ("6", "day-6"),
            ("7", "day-7"),
        ]),
        _ => None,
    }
}

impl Form {
    /// Answers a field of fixed values: picks one, or marks and clears a day.
    pub(crate) fn choose(&mut self, index: usize, value: &str) {
        let days = self.labels.get(index).is_some_and(|label| *label == DAYS);
        let Some(field) = self.values.get_mut(index) else {
            return;
        };
        if days {
            *field = Weekdays::from_digits(field)
                .unwrap_or_default()
                .toggled(value)
                .digits();
        } else {
            value.clone_into(field);
        }
        self.field = index;
        if matches!(
            self.labels.get(index),
            Some(&(crate::cloud::KIND | crate::publication::ROUTE))
        ) {
            self.follow_kind();
            self.field = 1;
        }
    }

    /// Asks the fields of the kind of remote folder, or of the way to the internet, that was
    /// just chosen.
    pub(crate) fn follow_kind(&mut self) {
        if let Operation::Publication(crate::PublicationAction::Edit(draft)) = &self.operation {
            if let Some(draft) = crate::publication::follow_route(draft, &self.values) {
                *self = Self::new(Operation::Publication(crate::PublicationAction::Edit(
                    draft,
                )));
                self.field = 0;
            }
            return;
        }
        let Operation::Cloud(action) = &self.operation else {
            return;
        };
        let Some((asked, replaces)) = action.folder_kind() else {
            return;
        };
        if let Some(chosen) = self.values.first().filter(|kind| *kind != asked) {
            let action = crate::CloudOperation::configure(chosen, replaces.map(str::to_owned));
            *self = Self::new(Operation::Cloud(action));
        }
    }

    /// The first field of a remote folder that still needs an answer.
    pub(crate) fn missing_folder_field(&self) -> Option<usize> {
        if !matches!(&self.operation, Operation::Cloud(action) if action.folder_kind().is_some()) {
            return None;
        }
        self.labels
            .iter()
            .zip(&self.values)
            .position(|(label, value)| match *label {
                "dav-url" | "s3-url" => !value.trim().starts_with("https://"),
                "s3-region" => false,
                _ => value.trim().is_empty(),
            })
    }

    /// Creates the fields appropriate for one explicit action.
    #[must_use]
    pub fn new(operation: Operation) -> Self {
        let (labels, values) = match &operation {
            Operation::Cloud(action) => action.fields(),
            Operation::Publication(action) => action.fields(),
            Operation::Restart { name } => (vec!["op-service"], vec![name.clone()]),
            Operation::Settings {
                name,
                listen,
                language,
            } => (
                vec!["settings-name", "settings-listen", "settings-language"],
                vec![name.clone(), listen.clone(), language.clone()],
            ),
            Operation::TimeZone { name } => (vec!["zone-search"], vec![name.clone()]),
            Operation::Network { reach } => (vec![crate::network_view::REACH], vec![reach.clone()]),
            Operation::Server(_)
            | Operation::InstallRclone
            | Operation::CheckUpdates
            | Operation::RecoverUpdate
            | Operation::Update { .. }
            | Operation::Reopen
            | Operation::Reboot
            | Operation::RemoveExpiredCopies
            | Operation::VerifyArtifact(_)
            | Operation::VerifyLatest => (vec![], vec![]),
            Operation::ExportLatest { output } => {
                (vec!["backup-export-target"], vec![output.clone()])
            }
            Operation::ExportKey { output } | Operation::NetworkCertificate { output } => {
                (vec!["op-output"], vec![output.clone()])
            }
            Operation::BackupNow { options, folder } => (
                vec!["backup-scope", "backup-compression", "backup-folder"],
                vec![
                    match options.scope {
                        crate::BackupScope::Full => "full",
                        crate::BackupScope::Database => "database",
                    }
                    .into(),
                    match options.profile {
                        crate::BackupProfile::Fast => "fast",
                        crate::BackupProfile::Balanced => "balanced",
                        crate::BackupProfile::Compact => "compact",
                    }
                    .into(),
                    folder.clone(),
                ],
            ),
            Operation::ExportArtifact { folder, .. } => {
                (vec!["backup-folder"], vec![folder.clone()])
            }
            Operation::ExportCopy { .. } => (
                vec![COPY_PASSWORD, COPY_PASSWORD_AGAIN],
                vec![String::new(), String::new()],
            ),
            Operation::ApplyRestore(_) => (vec!["restore-decision"], vec!["back".into()]),
            Operation::Restore { input, key } => {
                (vec!["op-input", "op-key"], vec![input.clone(), key.clone()])
            }
            Operation::Policy {
                keep,
                time,
                days,
                zone,
            } => (
                vec!["op-keep", "op-time", DAYS, "op-zone"],
                vec![keep.clone(), time.clone(), days.digits(), zone.clone()],
            ),
        };
        let field = usize::from(match &operation {
            Operation::Restore { input, key } => !input.is_empty() && key.is_empty(),
            // The way that needs no other company is already chosen; the name is what is missing.
            Operation::Publication(crate::PublicationAction::Edit(_)) => true,
            _ => false,
        });
        Self {
            operation,
            field,
            target_page: 0,
            checks: Default::default(),
            check_when_readable: false,
            notice: None,
            values,
            labels,
        }
    }
    /// Whether the backup to restore is a copy that a password opens.
    pub(crate) fn restores_protected(&self) -> bool {
        matches!(self.operation, Operation::Restore { .. })
            && self
                .values
                .first()
                .is_some_and(|raw| self.checks[0].protected(raw))
    }

    /// Asks for the password of a protected copy, or for the older key of another file.
    pub(crate) fn follow_protection(&mut self) {
        let label = if self.restores_protected() {
            RESTORE_PASSWORD
        } else {
            "op-key"
        };
        if matches!(self.operation, Operation::Restore { .. })
            && let Some(current) = self.labels.get_mut(1)
            && *current != label
        {
            *current = label;
            if let Some(typed) = self.values.get_mut(1) {
                typed.clear();
            }
        }
    }

    /// The first password of a copy that cannot be used, and why. Two empty ones ask for none.
    pub(crate) fn refused_password(&self) -> Option<(usize, &'static str)> {
        let Operation::ExportCopy { .. } = self.operation else {
            return None;
        };
        let [first, again] = self.values.as_slice() else {
            return None;
        };
        if first.is_empty() && again.is_empty() {
            None
        } else if first.chars().count() < COPY_PASSWORD_LENGTH {
            Some((0, "copy-password-short"))
        } else if first != again {
            Some((1, "copy-password-differs"))
        } else {
            None
        }
    }

    pub(crate) fn field_count(&self) -> usize {
        if matches!(self.operation, Operation::Restore { .. })
            && let Some(raw) = self.values.first()
        {
            let resolved = self.checks[0].resolved(raw);
            if self.restores_protected() {
                return self.labels.len();
            }
            let path = std::path::Path::new(resolved.as_deref().unwrap_or(raw));
            // Only an old encrypted file has a key; a path still being typed asks for none.
            if path.extension().is_none_or(|kind| kind != "age") {
                return 1;
            }
        }
        self.labels.len()
    }

    /// Whether `Enter` is the primary button here, and not the way to the next field.
    pub(crate) fn enter_submits(&self) -> bool {
        use crate::{CloudOperation, PublicationAction};
        let last = self.field + 1 >= self.field_count();
        match &self.operation {
            Operation::ApplyRestore(_)
            | Operation::Cloud(CloudOperation::AnswerGoogle { .. })
            | Operation::Publication(PublicationAction::Publish(_)) => true,
            Operation::Cloud(CloudOperation::AuthorizeGoogle { .. })
            | Operation::Publication(PublicationAction::Edit(_)) => last,
            _ => false,
        }
    }

    pub(crate) fn paste(&mut self, value: &str) {
        if self.confirming() {
            return;
        }
        let Some(field) = self.values.get_mut(self.field) else {
            return;
        };
        if self.labels.get(self.field) == Some(&crate::publication::CODE) {
            // People copy the whole command, sometimes with line breaks.
            let kept = crate::publication::code(value).unwrap_or(value);
            if kept.chars().count() <= 512 && !kept.chars().any(char::is_control) {
                kept.clone_into(field);
                self.notice = None;
            } else {
                self.notice = Some("publish-code-invalid");
            }
            return;
        }
        if matches!(
            self.operation,
            Operation::Cloud(crate::CloudOperation::AuthorizeGoogle { .. })
        ) {
            // The page copies each part with spaces or line breaks; the file has both parts.
            if let Some((id, secret)) = crate::cloud::google_file(value) {
                self.values = vec![id, secret];
                self.field = 1;
            } else if value.len() <= 512 {
                *field = value.split_whitespace().collect();
            }
            self.notice = None;
            return;
        }
        let recovery_folder = matches!(
            self.operation,
            Operation::Cloud(crate::CloudOperation::RecoverObject { .. })
        );
        if recovery_folder || matches!(self.operation, Operation::Restore { .. }) {
            let value = if recovery_folder {
                crate::restore_paths::clipboard_path(value)
            } else {
                value
            };
            if crate::restore_paths::single(value) {
                value.clone_into(field);
                self.notice = None;
            } else {
                field.clear();
                self.notice = Some("restore-single");
            }
        } else if self
            .labels
            .get(self.field)
            .is_some_and(|label| choices(label).is_none())
            && !value.chars().any(char::is_control)
            && field.chars().count() + value.chars().count() <= 512
        {
            field.push_str(value);
            self.notice = None;
        }
    }
    pub(crate) fn restore_files(&self) -> Option<(String, String)> {
        let raw = self.values.first()?;
        let input = self.checks[0].resolved(raw)?;
        let key = if self.checks[0].protected(raw) {
            self.values
                .get(1)
                .filter(|typed| !typed.is_empty())?
                .clone()
        } else if BackupFormat::from_path(std::path::Path::new(&input)) == BackupFormat::Zstandard {
            String::new()
        } else {
            self.checks[1].resolved(self.values.get(1)?)?
        };
        Some((input, key))
    }
    /// Whether all fields are ready for explicit confirmation.
    #[must_use]
    pub fn confirming(&self) -> bool {
        self.field >= self.field_count()
    }
    /// Commits the typed values into the intended operation.
    #[must_use]
    pub fn finish(self) -> Option<Operation> {
        if !self.confirming() {
            return None;
        }
        if let Operation::Cloud(action) = self.operation {
            return Some(Operation::Cloud(action.finish(self.values)?));
        }
        if let Operation::Publication(action) = self.operation {
            return Some(Operation::Publication(action.finish(&self.values)?));
        }
        if matches!(self.operation, Operation::Restore { .. }) {
            let (input, key) = self.restore_files()?;
            return Some(Operation::Restore { input, key });
        }
        let mut values = self.values.into_iter();
        Some(match self.operation {
            Operation::Cloud(_) | Operation::Publication(_) | Operation::Restore { .. } => {
                return None;
            }
            Operation::Server(action) => Operation::Server(action),
            Operation::InstallRclone => Operation::InstallRclone,
            Operation::CheckUpdates => Operation::CheckUpdates,
            Operation::RecoverUpdate => Operation::RecoverUpdate,
            Operation::Update { version } => Operation::Update { version },
            Operation::Reopen => Operation::Reopen,
            Operation::Restart { .. } => Operation::Restart {
                name: values.next()?,
            },
            Operation::Settings { .. } => Operation::Settings {
                name: values.next()?,
                listen: values.next()?,
                language: values.next()?,
            },
            Operation::Network { .. } => Operation::Network {
                reach: values.next()?,
            },
            Operation::TimeZone { .. } => Operation::TimeZone {
                name: values.next()?,
            },
            Operation::Reboot => Operation::Reboot,
            Operation::RemoveExpiredCopies => Operation::RemoveExpiredCopies,
            Operation::BackupNow { .. } => Operation::BackupNow {
                options: crate::BackupOptions {
                    scope: match values.next()?.as_str() {
                        "full" => crate::BackupScope::Full,
                        "database" => crate::BackupScope::Database,
                        _ => return None,
                    },
                    profile: match values.next()?.as_str() {
                        "fast" => crate::BackupProfile::Fast,
                        "balanced" => crate::BackupProfile::Balanced,
                        "compact" => crate::BackupProfile::Compact,
                        _ => return None,
                    },
                },
                folder: values.next()?,
            },
            Operation::VerifyArtifact(id) => Operation::VerifyArtifact(id),
            Operation::ExportArtifact { id, .. } => Operation::ExportArtifact {
                id,
                folder: values.next()?,
            },
            Operation::ExportCopy { id, folder, .. } => Operation::ExportCopy {
                id,
                folder,
                password: values.next()?.into(),
            },
            Operation::VerifyLatest => Operation::VerifyLatest,
            Operation::ExportLatest { .. } => Operation::ExportLatest {
                output: values.next()?,
            },
            Operation::ExportKey { .. } => Operation::ExportKey {
                output: values.next()?,
            },
            Operation::NetworkCertificate { .. } => Operation::NetworkCertificate {
                output: values.next()?,
            },
            Operation::ApplyRestore(review) => {
                if values.next()? != "apply" {
                    return None;
                }
                Operation::ApplyRestore(review)
            }
            Operation::Policy { .. } => Operation::Policy {
                keep: values.next()?,
                time: values.next()?,
                days: Weekdays::from_digits(&values.next()?)?,
                zone: values.next()?,
            },
        })
    }
}

impl std::fmt::Debug for Form {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Form")
            .field("field", &self.field)
            .finish_non_exhaustive()
    }
}
