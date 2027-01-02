// SPDX-License-Identifier: GPL-3.0-or-later
//! One durable operational worker per institution; UI clients only submit and observe.

use crate::{backup_archive as archive, operations_config::Policy};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::Duration,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Task {
    Backup {
        #[serde(default)]
        options: elzevir_panel::BackupOptions,
    },
    ConfigureCloud,
    RecoverWebdav {
        archive: String,
        binding: String,
    },
    ManualWebdav {
        archive: String,
        binding: String,
    },
    ScheduledWebdav {
        archive: String,
        binding: String,
    },
    CloudBackup {
        plan: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<elzevir_panel::CloudTarget>,
    },
    Verify {
        id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Queued,
    Running,
    Completed,
    Failed,
    Interrupted,
}
impl State {
    pub(crate) fn active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StorageFailure {
    Occupied,
    Integrity,
    ReadInterrupted,
    RemoteMissing,
    RemoteDenied,
    UploadLimit,
    DestinationUnavailable,
    DestinationUnwritable,
    DestinationFull,
    PublicationUncertain,
    AuthorizationRefused,
    AuthorizationExpired,
    RemoteFull,
    AuthorizationKey,
    NoCopies,
}

/// The family of the failure a job ended with, for the log: the words can name a file.
fn cause(error: &str) -> &'static str {
    match error {
        "database snapshot failed" | "backup database integrity failed" => "database",
        "cannot prepare operation directory"
        | "operation directory unavailable"
        | "cannot prepare backup"
        | "cannot prepare backup output"
        | "cannot publish backup without replacement" => "folder_unwritable",
        _ if error.starts_with("backup checksum mismatch") => "copy_damaged",
        _ => "other",
    }
}

impl Task {
    /// What the log calls it.
    fn kind(&self) -> &'static str {
        match self {
            Self::Backup { .. } => "backup",
            Self::ConfigureCloud | Self::RecoverWebdav { .. } => "cloud_settings",
            Self::ManualWebdav { .. } | Self::ScheduledWebdav { .. } | Self::CloudBackup { .. } => {
                "cloud_copy"
            }
            Self::Verify { .. } => "verify",
        }
    }
}

impl StorageFailure {
    /// Its name in the log, which does not change.
    fn as_str(self) -> &'static str {
        match self {
            Self::Occupied => "name_taken",
            Self::Integrity => "copy_damaged",
            Self::ReadInterrupted => "no_connection",
            Self::RemoteMissing => "remote_missing",
            Self::RemoteDenied => "remote_denied",
            Self::UploadLimit => "upload_limit",
            Self::DestinationUnavailable => "folder_missing",
            Self::DestinationUnwritable => "folder_unwritable",
            Self::DestinationFull => "disk_full",
            Self::PublicationUncertain => "publication_uncertain",
            Self::AuthorizationRefused | Self::AuthorizationKey => "key_refused",
            Self::AuthorizationExpired => "key_expired",
            Self::RemoteFull => "remote_full",
            Self::NoCopies => "no_copies",
        }
    }

    fn from_error(error: &str) -> Option<Self> {
        if crate::object_storage::damaged_object(error).is_some() {
            return Some(Self::Integrity);
        }
        match error {
            crate::object_storage::OCCUPIED => Some(Self::Occupied),
            crate::object_storage::CORRUPT => Some(Self::Integrity),
            crate::object_storage::FOLDER_MISSING => Some(Self::DestinationUnavailable),
            crate::object_storage::PUBLICATION_UNCERTAIN => Some(Self::PublicationUncertain),
            crate::object_storage::FOLDER_FULL => Some(Self::DestinationFull),
            crate::object_storage::FOLDER_UNWRITABLE => Some(Self::DestinationUnwritable),
            crate::object_storage::UPLOAD_LIMIT => Some(Self::UploadLimit),
            crate::object_storage::DENIED => Some(Self::RemoteDenied),
            crate::object_storage::MISSING => Some(Self::RemoteMissing),
            crate::object_storage::INTERRUPTED | crate::object_storage::SLOW => {
                Some(Self::ReadInterrupted)
            }
            crate::object_storage::REFUSED => Some(Self::AuthorizationRefused),
            crate::object_storage::EXPIRED => Some(Self::AuthorizationExpired),
            crate::object_storage::FULL => Some(Self::RemoteFull),
            crate::object_storage::WRONG_KEY => Some(Self::AuthorizationKey),
            crate::object_storage::NONE => Some(Self::NoCopies),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Job {
    pub id: String,
    pub task: Task,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<archive::Phase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_failure: Option<StorageFailure>,
    /// The object of the remote folder that a person has to delete, while the server that
    /// found it runs: [`save_history`] leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damaged_object: Option<String>,
    pub at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct History {
    pub jobs: Vec<Job>,
    pub last_daily: Option<jiff::civil::Date>,
    #[serde(default)]
    pub last_cloud: std::collections::BTreeMap<String, jiff::civil::Date>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct View {
    pub policy: Policy,
    pub jobs: Vec<Job>,
    pub authorization_uri: Option<String>,
}

struct Shared {
    store: Arc<elzevir_store::ElzevirStore>,
    account_slot: Arc<tokio::sync::Semaphore>,
    cancellation: crate::cancellation::Cancellation,
    state: Mutex<WorkerState>,
    wake: Condvar,
    directory: PathBuf,
}
struct WorkerState {
    history: History,
    stopping: bool,
}
#[derive(Clone)]
pub(crate) struct Client(Arc<Shared>);

pub(crate) struct Worker {
    client: Client,
    thread: Option<JoinHandle<Result<(), String>>>,
}

fn read_history(directory: &Path) -> Result<History, String> {
    let path = directory.join("operations-history.json");
    if !path
        .try_exists()
        .map_err(|_| "operational history unavailable")?
    {
        return Ok(History::default());
    }
    existing_history(&path)
}

fn existing_history(path: &Path) -> Result<History, String> {
    if archive::regular(path)? > 65_536 {
        return Err("operational history exceeds limit".to_owned());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(65_537).read_to_string(&mut text))
        .map_err(|_| "operational history unavailable")?;
    let history: History =
        serde_json::from_str(&text).map_err(|_| "invalid operational history")?;
    if history.jobs.len() > 64
        || history.jobs.iter().any(|job| {
            !crate::cloud::valid_id(&job.id) || job.at.parse::<jiff::Timestamp>().is_err()
        })
    {
        return Err("invalid operational history".to_owned());
    }
    Ok(history)
}

/// Cross-check the worker's bounded history before using its private daily
/// claim. An older server needs no change to its IPC or persisted format.
pub(crate) fn next_daily(
    directory: &Path,
    view: &View,
    now: jiff::Timestamp,
) -> Option<elzevir_panel::DailyRun> {
    view.policy.daily.as_ref()?;
    let history = existing_history(&directory.join("operations-history.json")).ok()?;
    if !history
        .jobs
        .iter()
        .map(|j| &j.id)
        .eq(view.jobs.iter().map(|j| &j.id))
    {
        return None;
    }
    view.policy.next(now, history.last_daily)
}

fn save_history(directory: &Path, history: &History) -> Result<(), String> {
    let path = directory.join("operations-history.json");
    if std::fs::symlink_metadata(&path).is_ok() {
        archive::regular(&path)?;
    }
    // A server of before refuses a history with a field that it does not know, and it has to
    // start after an update is undone.
    let mut kept = history.clone();
    for job in &mut kept.jobs {
        job.damaged_object = None;
    }
    let bytes = serde_json::to_vec(&kept).map_err(|_| "cannot encode operational history")?;
    if bytes.len() > 65_536 {
        return Err("operational history exceeds limit".to_owned());
    }
    let mut staged = tempfile::NamedTempFile::new_in(directory)
        .map_err(|_| "cannot prepare operational history")?;
    staged
        .write_all(&bytes)
        .and_then(|()| staged.as_file().sync_all())
        .map_err(|_| "cannot write operational history")?;
    staged
        .persist(path)
        .map_err(|_| "cannot publish operational history")?;
    Ok(())
}

impl Client {
    pub(crate) async fn create_administrator(
        &self,
        login: String,
        password: zeroize::Zeroizing<String>,
    ) -> Result<(), ()> {
        let guard = Arc::clone(&self.0.account_slot)
            .try_acquire_owned()
            .map_err(|_| ())?;
        let store = Arc::clone(&self.0.store);
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            crate::init::create_administrator(&store, &login, &password)
        })
        .await
        .map_err(|_| ())?
    }

    /// Records, through the writer, that the operator's tools removed a previous copy.
    pub(crate) async fn record_previous_copy_removal(
        &self,
        removal: elzevir_app::previous_copy::PreviousCopyRemoval,
    ) -> Result<(), String> {
        let store = Arc::clone(&self.0.store);
        tokio::task::spawn_blocking(move || crate::previous_copies::record(&store, removal))
            .await
            .map_err(|_| "recording worker failed".to_owned())?
    }

    pub(crate) fn view(&self) -> Result<View, String> {
        let policy = crate::operations_config::load(&self.0.directory)?;
        let state = self
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        Ok(View {
            policy,
            jobs: state.history.jobs.clone(),
            authorization_uri: state
                .history
                .jobs
                .iter()
                .find(|job| matches!(job.task, Task::ConfigureCloud) && job.state.active())
                .and_then(|job| crate::cloud::authorization(&self.0.directory, &job.id)),
        })
    }
    /// The date of the last scheduled backup the worker took on.
    pub(crate) fn last_daily(&self) -> Result<Option<jiff::civil::Date>, String> {
        let state = self
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        Ok(state.history.last_daily)
    }
    pub(crate) fn submit(&self, task: Task) -> Result<Job, String> {
        self.enqueue(task, None)
    }
    pub(crate) fn cloud(&self, action: &crate::cloud::Action) -> Result<Job, String> {
        if let crate::cloud::Action::Remote {
            target,
            command: elzevir_panel::RemoteCommand::Create,
        } = action
        {
            return self.submit(Task::CloudBackup {
                plan: target.plan.clone(),
                target: Some(target.clone()),
            });
        }
        if let crate::cloud::Action::RunPlan { id } = action {
            crate::cloud_plans::get(&self.0.directory, id)?;
            return self.submit(Task::CloudBackup {
                plan: id.clone(),
                target: None,
            });
        }
        if let crate::cloud::Action::StoreObject { id, binding }
        | crate::cloud::Action::RecoverObject { id, binding, .. } = action
        {
            // Only a checked archive ID and the current destination fingerprint enter history.
            if !crate::cloud::valid_id(id)
                || crate::object_storage::descriptor(&self.0.directory)
                    .is_none_or(|((_, current), _)| current != *binding)
            {
                return Err("Review the backup and WebDAV folder again.".into());
            }
            if let crate::cloud::Action::RecoverObject { folder, .. } = action {
                if !folder.is_absolute() {
                    return Err(crate::object_storage::FOLDER_MISSING.into());
                }
                crate::object_storage::recovery_receipt(&self.0.directory, id, binding)?;
                return self.enqueue(
                    Task::RecoverWebdav {
                        archive: id.clone(),
                        binding: binding.clone(),
                    },
                    Some(action),
                );
            }
            return self.submit(Task::ManualWebdav {
                archive: id.clone(),
                binding: binding.clone(),
            });
        }
        self.enqueue(Task::ConfigureCloud, Some(action))
    }
    fn enqueue(&self, task: Task, action: Option<&crate::cloud::Action>) -> Result<Job, String> {
        if matches!(task, Task::ConfigureCloud | Task::RecoverWebdav { .. }) && action.is_none() {
            return Err("private cloud input is required".to_owned());
        }
        if let Task::Verify { id } = &task {
            archive::regular(&crate::backup_cli::artifact(&self.0.directory, id)?)?;
        }
        let mut state = self
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        if state.stopping || state.history.jobs.iter().any(|job| job.state.active()) {
            return Err("operational worker is busy or stopping".to_owned());
        }
        let job = Job {
            id: archive::identifier()?,
            task,
            phase: None,
            storage_failure: None,
            damaged_object: None,
            state: State::Queued,
            at: jiff::Timestamp::now().to_string(),
        };
        if let Some(action) = action {
            crate::cloud::queue(&self.0.directory, &job.id, action)?;
        }
        let mut history = state.history.clone();
        push(&mut history, job.clone());
        if let Err(error) = save_history(&self.0.directory, &history) {
            if action.is_some() {
                std::fs::remove_file(crate::cloud::request_path(&self.0.directory, &job.id)?)
                    .map_err(|_| "cannot discard unaccepted private cloud input")?;
            }
            return Err(error);
        }
        state.history = history;
        self.0.wake.notify_one();
        Ok(job)
    }
    pub(crate) fn policy(&self, policy: &Policy) -> Result<View, String> {
        let mut state = self
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        if state.stopping {
            return Err("operational worker stopping".to_owned());
        }
        let previous = crate::operations_config::load(&self.0.directory)?;
        let mut history = state.history.clone();
        restart(
            &mut history.last_daily,
            previous.daily.as_ref(),
            policy.daily.as_ref(),
            jiff::Timestamp::now(),
        );
        if history.last_daily != state.history.last_daily {
            save_history(&self.0.directory, &history)?;
            state.history = history;
        }
        crate::operations_config::save(&self.0.directory, policy)?;
        drop(state);
        self.0.wake.notify_one();
        self.view()
    }
}

fn push(history: &mut History, job: Job) {
    if history.jobs.len() >= 64 {
        history.jobs.remove(0);
    }
    history.jobs.push(job);
}

impl Worker {
    pub(crate) fn start(
        directory: PathBuf,
        config: String,
        store: Arc<elzevir_store::ElzevirStore>,
    ) -> Result<Self, String> {
        crate::operations_config::load(&directory)?;
        crate::cloud_plans::load(&directory)?;
        let mut history = read_history(&directory)?;
        for job in &mut history.jobs {
            if job.state.active() {
                job.state = State::Interrupted;
                if matches!(job.task, Task::ConfigureCloud | Task::RecoverWebdav { .. }) {
                    let path = crate::cloud::request_path(&directory, &job.id)?;
                    if path.exists() {
                        std::fs::remove_file(path)
                            .map_err(|_| "cannot discard interrupted private cloud input")?;
                    }
                }
            }
        }
        save_history(&directory, &history)?;
        crate::logging::leftovers_removed(&crate::backup_leftovers::remove(&directory));
        let client = Client(Arc::new(Shared {
            store: Arc::clone(&store),
            account_slot: Arc::new(tokio::sync::Semaphore::new(1)),
            cancellation: crate::cancellation::Cancellation::default(),
            state: Mutex::new(WorkerState {
                history,
                stopping: false,
            }),
            wake: Condvar::new(),
            directory,
        }));
        let runner = client.clone();
        let thread = std::thread::Builder::new()
            .name("elzevir-operations".to_owned())
            .spawn(move || {
                let result = runner.work(&config, &store);
                if result.is_err()
                    && let Ok(mut state) = runner.0.state.lock()
                {
                    runner.0.cancellation.stop();
                    state.stopping = true;
                }
                result
            })
            .map_err(|_| "cannot start operational worker")?;
        Ok(Self {
            client,
            thread: Some(thread),
        })
    }
    pub(crate) fn client(&self) -> Client {
        self.client.clone()
    }
    pub(crate) fn finish(mut self) -> Result<(), String> {
        self.stop()
    }
    fn stop(&mut self) -> Result<(), String> {
        let mut state = self
            .client
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        self.client.0.cancellation.stop();
        state.stopping = true;
        drop(state);
        self.client.0.wake.notify_one();
        self.thread.take().map_or(Ok(()), |thread| {
            thread.join().map_err(|_| "operational worker failed")?
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        // Preserve the writer/lock lifetime even if another server component fails.
        if self.stop().is_err() {
            tracing::error!(event = "operations.shutdown_failed");
        }
    }
}

impl Client {
    /// Runs until the server stops. A failure of one round is reported and the next round tries
    /// again, because a full disk or a damaged file must not end every later backup.
    fn work(&self, config: &str, store: &elzevir_store::ElzevirStore) -> Result<(), String> {
        let mut problems = Problems::default();
        let mut cleaning = crate::deleted_data::Cleaning::new();
        loop {
            let mut state = self
                .0
                .state
                .lock()
                .map_err(|_| "operational worker unavailable")?;
            // An unreadable policy schedules nothing and, above all, deletes nothing.
            let policy =
                problems.report("policy", crate::operations_config::load(&self.0.directory));
            if problems.pending("history") {
                problems.report("history", save_history(&self.0.directory, &state.history));
            }
            if let Some(policy) = &policy
                && !state.stopping
                && !state.history.jobs.iter().any(|job| job.state.active())
            {
                let now = jiff::Timestamp::now();
                let claimed = claim_due(&self.0.directory, &mut state.history, policy, now);
                if problems.report("schedule", claimed).is_none() {
                    // What was claimed is in memory. The next round writes it again.
                    problems.defer("history");
                }
            }
            let queued = state
                .history
                .jobs
                .iter_mut()
                .find(|job| job.state == State::Queued);
            if let Some(job) = queued {
                job.state = State::Running;
                let job = job.clone();
                // The memory leads. The file is written again after the job.
                problems.report("history", save_history(&self.0.directory, &state.history));
                drop(state);
                let before = problems
                    .report("plans", schedules(&self.0.directory, &job))
                    .unwrap_or_default();
                let result = self.execute(&job, config, store);
                self.finish_job(&job, &before, &result, &mut problems)?;
                if result.is_ok()
                    && let Some(policy) = &policy
                    && matches!(job.task, Task::Backup { .. } | Task::CloudBackup { .. })
                {
                    // An empty library beside older backups is a sign that its database was
                    // lost, so its own backups never push those out.
                    match store.readers().has_registered_anything() {
                        Ok(true) => self.retain(policy.keep)?,
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(event = "backup.retention_failed", %error);
                        }
                    }
                }
                continue;
            }
            if state.stopping {
                break;
            }
            if cleaning.is_due(&self.0.directory, store) {
                drop(state);
                cleaning.run(store);
                continue;
            }
            // Waits are interruptible by submission and shutdown; they never block the UI.
            drop(
                self.0
                    .wake
                    .wait_timeout(state, Duration::from_secs(30))
                    .map_err(|_| "operational worker unavailable")?,
            );
        }
        Ok(())
    }

    /// Records how a job ended and where the schedules it changed start.
    fn finish_job(
        &self,
        job: &Job,
        before: &std::collections::BTreeMap<String, Option<crate::operations_config::Daily>>,
        result: &Result<(), String>,
        problems: &mut Problems,
    ) -> Result<(), String> {
        let interrupted = (self.0.cancellation.control())();
        let mut state = self
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        let changed = problems
            .report("plans", schedules(&self.0.directory, job))
            .unwrap_or_default();
        for (id, daily) in changed {
            let mut claim = state.history.last_cloud.get(&id).copied();
            let previous = before.get(&id).and_then(Option::as_ref);
            restart(&mut claim, previous, daily.as_ref(), jiff::Timestamp::now());
            if let Some(claim) = claim {
                state.history.last_cloud.insert(id, claim);
            }
        }
        let entry = state
            .history
            .jobs
            .iter_mut()
            .find(|entry| entry.id == job.id)
            .ok_or("operational job lost")?;
        entry.state = if result.is_ok() {
            State::Completed
        } else if interrupted {
            State::Interrupted
        } else {
            State::Failed
        };
        if entry.state == State::Failed
            && matches!(
                job.task,
                Task::ConfigureCloud
                    | Task::RecoverWebdav { .. }
                    | Task::ScheduledWebdav { .. }
                    | Task::ManualWebdav { .. }
            )
        {
            entry.storage_failure = result
                .as_ref()
                .err()
                .and_then(|e| StorageFailure::from_error(e));
            entry.damaged_object = result
                .as_ref()
                .err()
                .and_then(|e| crate::object_storage::damaged_object(e))
                .map(str::to_owned);
        }
        if entry.state == State::Failed && matches!(job.task, Task::Backup { .. }) {
            entry.storage_failure = archive::short_of_space(&self.0.directory)
                .then_some(StorageFailure::DestinationFull);
        }
        if entry.state == State::Failed
            && let Err(error) = result
        {
            let cause = entry
                .storage_failure
                .or_else(|| StorageFailure::from_error(error))
                .map_or_else(|| cause(error), StorageFailure::as_str);
            let phase = entry.phase.map(archive::Phase::as_str);
            crate::logging::copy_failed(&job.id, job.task.kind(), phase, cause);
        }
        problems.report("history", save_history(&self.0.directory, &state.history));
        Ok(())
    }

    fn retain(&self, keep: u16) -> Result<(), String> {
        let state = self
            .0
            .state
            .lock()
            .map_err(|_| "operational worker unavailable")?;
        let opens = crate::local_artifacts::opens;
        if retain(&self.0.directory, &state.history, keep, opens).is_err() {
            // The completed, synced artifact remains valid when cleanup fails.
            tracing::warn!(event = "backup.retention_failed");
        }
        Ok(())
    }
    fn backup_phase(&self, id: &str, phase: archive::Phase) -> Result<(), String> {
        let mut state = self.0.state.lock().map_err(|_| "worker unavailable")?;
        let entry = state
            .history
            .jobs
            .iter_mut()
            .find(|j| j.id == id)
            .ok_or("backup job unavailable")?;
        entry.phase = Some(phase);
        tracing::info!(target: "elzevir::ops",event="backup.phase", job_id=id, ?phase);
        save_history(&self.0.directory, &state.history)
    }
    fn execute(
        &self,
        job: &Job,
        config: &str,
        store: &elzevir_store::ElzevirStore,
    ) -> Result<(), String> {
        let control = self.0.cancellation.control();
        match &job.task {
            Task::CloudBackup { plan, target } => {
                if let Some(t) = target {
                    crate::cloud_plans::reviewed(&self.0.directory, t)?;
                }
                crate::cloud_plans::execute(
                    &self.0.directory,
                    plan,
                    &job.id,
                    config,
                    store.readers(),
                    Arc::clone(&control),
                )?;
            }
            Task::ManualWebdav { archive, binding } => {
                let progress: crate::process_runner::Progress =
                    Arc::new(move |_| crate::cancellation::check(&control));
                crate::cloud::execute(
                    &self.0.directory,
                    &crate::cloud::Action::StoreObject {
                        id: archive.clone(),
                        binding: binding.clone(),
                    },
                    Some(progress),
                )?;
            }
            Task::ScheduledWebdav { archive, binding } => {
                let progress: crate::process_runner::Progress =
                    Arc::new(move |_| crate::cancellation::check(&control));
                crate::object_storage::send_daily(
                    &self.0.directory,
                    archive,
                    binding,
                    Some(&progress),
                )?;
            }
            Task::ConfigureCloud | Task::RecoverWebdav { .. } => {
                let recovery = match &job.task {
                    Task::RecoverWebdav { archive, binding } => {
                        Some((archive.as_str(), binding.as_str()))
                    }
                    _ => None,
                };
                crate::cloud::execute_queued(&self.0.directory, &job.id, recovery, control)?;
            }
            Task::Backup { options } => {
                crate::backup_cli::make_directory(&self.0.directory.join("backups"))?;
                archive::create_selected(
                    &self.0.directory,
                    config,
                    &crate::backup_cli::artifact(&self.0.directory, &job.id)?,
                    Some(store.readers()),
                    &control,
                    *options,
                    |phase| self.backup_phase(&job.id, phase),
                )?;
                self.backup_phase(&job.id, archive::Phase::Catalog)?;
                crate::local_artifacts::record(&self.0.directory, &job.id)?;
            }
            Task::Verify { id } => {
                archive::verify_controlled(
                    &crate::backup_cli::artifact(&self.0.directory, id)?,
                    &self.0.directory.join("backup.key"),
                    Arc::clone(&control),
                    Some(&self.0.directory),
                )?;
            }
        }
        Ok(())
    }
}

/// The failures of the worker's rounds, each written to the log once until it changes.
#[derive(Default)]
struct Problems(std::collections::BTreeMap<&'static str, String>);

impl Problems {
    fn pending(&self, stage: &str) -> bool {
        self.0.contains_key(stage)
    }

    fn defer(&mut self, stage: &'static str) {
        self.0.entry(stage).or_default();
    }

    fn report<T>(&mut self, stage: &'static str, result: Result<T, String>) -> Option<T> {
        match result {
            Ok(value) => {
                self.0.remove(stage);
                Some(value)
            }
            Err(error) => {
                if self.0.get(stage) != Some(&error) {
                    tracing::error!(target: "elzevir::ops",event="operations.round_failed",stage,%error);
                    self.0.insert(stage, error);
                }
                None
            }
        }
    }
}

/// The schedule of each cloud plan, read around the one job that can change them.
fn schedules(
    directory: &Path,
    job: &Job,
) -> Result<std::collections::BTreeMap<String, Option<crate::operations_config::Daily>>, String> {
    if !matches!(job.task, Task::ConfigureCloud) {
        return Ok(std::collections::BTreeMap::new());
    }
    Ok(crate::cloud_plans::load(directory)?
        .into_iter()
        .map(|plan| (plan.id, plan.daily))
        .collect())
}

/// A new, changed or resumed schedule does not make up for what came due before today.
fn restart(
    claim: &mut Option<jiff::civil::Date>,
    previous: Option<&crate::operations_config::Daily>,
    chosen: Option<&crate::operations_config::Daily>,
    now: jiff::Timestamp,
) {
    if let Some(chosen) = chosen
        && previous != Some(chosen)
    {
        *claim = (*claim).max(chosen.start(now));
    }
}

fn claim_due(
    directory: &Path,
    history: &mut History,
    policy: &Policy,
    at: jiff::Timestamp,
) -> Result<(), String> {
    let mut started = begin(&mut history.last_daily, policy.daily.as_ref(), at);
    // A damaged list of cloud plans must not hold the local backup.
    let plans = crate::cloud_plans::load(directory);
    if let Ok(plans) = &plans {
        history
            .last_cloud
            .retain(|id, _| plans.iter().any(|plan| plan.id == *id));
        for plan in plans {
            let mut claim = history.last_cloud.get(&plan.id).copied();
            if begin(&mut claim, plan.daily.as_ref(), at)
                && let Some(claim) = claim
            {
                history.last_cloud.insert(plan.id.clone(), claim);
                started = true;
            }
        }
    }
    let binding = crate::object_storage::daily_binding(directory);
    let task = if let Some(date) = policy.due(at, history.last_daily) {
        history.last_daily = Some(date);
        Some(automatic())
    } else if crate::backup_retries::local(policy, &history.jobs, at).is_some_and(|r| r.due(at)) {
        Some(automatic())
    } else if plans.is_ok()
        && let Some((id, date)) = crate::cloud_plans::due(directory, at, &history.last_cloud)?
    {
        history.last_cloud.insert(id.clone(), date);
        Some(Task::CloudBackup {
            plan: id,
            target: None,
        })
    } else if let Some(binding) = &binding
        && let Some((archive, retry)) = crate::backup_retries::upload(&history.jobs, binding, at)
        && retry.due(at)
        && crate::local_artifacts::ids(directory)?.contains(&archive)
    {
        Some(Task::ScheduledWebdav {
            archive,
            binding: binding.clone(),
        })
    } else {
        None
    };
    if let Some(task) = task {
        let id = archive::identifier()?;
        let upload = binding
            .filter(|_| matches!(task, Task::Backup { .. }))
            .map(|binding| Task::ScheduledWebdav {
                archive: id.clone(),
                binding,
            });
        let queued = |id, task| Job {
            id,
            task,
            phase: None,
            storage_failure: None,
            damaged_object: None,
            state: State::Queued,
            at: at.to_string(),
        };
        push(history, queued(id, task));
        if let Some(upload) = upload {
            push(history, queued(archive::identifier()?, upload));
        }
        started = true;
    }
    if started {
        save_history(directory, history)?;
    }
    plans.map(|_| ())
}

fn automatic() -> Task {
    Task::Backup {
        options: elzevir_panel::BackupOptions::default(),
    }
}

/// Turns on the daily backup of a library that was just created and never started
/// (docs/specs/operations/scheduler.md, "A new library"). One created after the hour of the
/// backup starts on the next day, since it has nothing to lose yet.
pub(crate) fn start_daily(
    directory: &Path,
    zone: &jiff::tz::TimeZone,
    now: jiff::Timestamp,
) -> Result<(), String> {
    let policy = Policy::starting(zone);
    crate::operations_config::save(directory, &policy)?;
    let yesterday = policy.daily.as_ref().and_then(|daily| daily.start(now));
    if let Some(today) = policy.due(now, yesterday) {
        let history = History {
            last_daily: Some(today),
            ..History::default()
        };
        save_history(directory, &history)?;
    }
    Ok(())
}

/// Gives a schedule its first claim, and a new one when the clock was wrong at the last.
///
/// A schedule written by hand or by an earlier version has none. Recording where it starts
/// lets a later start of the computer find what it missed.
fn begin(
    claim: &mut Option<jiff::civil::Date>,
    daily: Option<&crate::operations_config::Daily>,
    at: jiff::Timestamp,
) -> bool {
    let Some(daily) = daily else {
        return false;
    };
    if claim.is_some_and(|claim| !daily.astray(claim, at)) {
        return false;
    }
    *claim = daily.start(at);
    claim.is_some()
}

fn retain(
    directory: &Path,
    history: &History,
    keep: u16,
    opens: impl Fn(&Path, &str) -> bool,
) -> Result<(), String> {
    // Migrate retained ownership from earlier versions before presentation history is truncated.
    for job in &history.jobs {
        if matches!(job.task, Task::Backup { .. } | Task::CloudBackup { .. })
            && job.state == State::Completed
            && crate::backup_cli::artifact(directory, &job.id)?.is_file()
        {
            crate::local_artifacts::record(directory, &job.id)?;
        }
    }
    crate::local_artifacts::retain(directory, keep, opens)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webdav_recovery_history_survives_restart_without_private_inputs_or_replay() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let data = crate::open_store(root).unwrap();
        let store = Arc::new(data.store);
        std::fs::write(
            root.join("object-storage.json"),
            br#"{"endpoint":"https://example.org/dav","username":"private-account"}"#,
        )
        .unwrap();
        let (_, binding) = crate::object_storage::descriptor(root).unwrap().0;
        let archive = "b".repeat(32);
        let folder = root.join("private-output-folder");
        let action = crate::cloud::Action::RecoverObject {
            id: archive.clone(),
            binding: binding.clone(),
            folder: folder.clone(),
        };
        let worker = Worker::start(root.into(), String::new(), Arc::clone(&store)).unwrap();
        assert!(worker.client().cloud(&action).is_err(), "no receipt");
        let receipt = serde_json::json!({"binding": binding, "sha256": "a".repeat(64)});
        std::fs::write(
            root.join(format!("webdav-copy-{archive}.json")),
            receipt.to_string(),
        )
        .unwrap();
        let accepted = worker.client().cloud(&action).unwrap();
        worker.finish().unwrap();
        let job = serde_json::to_value(&accepted).unwrap();
        assert_eq!(job["task"]["type"], "recover_webdav");
        assert_eq!(job["task"]["archive"], archive);
        assert_eq!(job["task"]["binding"], binding);
        let request = crate::cloud::request_path(root, &accepted.id).unwrap();
        assert!(!request.exists());
        for state in [State::Queued, State::Running] {
            let mut history = read_history(root).unwrap();
            history.jobs[0].state = state;
            save_history(root, &history).unwrap();
            if state == State::Queued {
                crate::cloud::queue(root, &accepted.id, &action).unwrap();
            }
            let worker = Worker::start(root.into(), String::new(), Arc::clone(&store)).unwrap();
            let view = worker.client().view().unwrap();
            assert_eq!(view.jobs.len(), 1);
            assert_eq!(view.jobs[0].state, State::Interrupted);
            worker.finish().unwrap();
            assert!(!request.exists() && !folder.exists());
            let saved = std::fs::read_to_string(root.join("operations-history.json")).unwrap();
            for private in ["private-output-folder", "private-account", "example.org"] {
                assert!(!saved.contains(private));
                assert!(!serde_json::to_string(&view).unwrap().contains(private));
            }
        }
    }

    #[test]
    fn manual_webdav_records_only_the_reviewed_archive_and_destination() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let data = crate::open_store(root).unwrap();
        std::fs::write(
            root.join("object-storage.json"),
            br#"{"endpoint":"https://example.org/dav","username":"private-account"}"#,
        )
        .unwrap();
        let (_, binding) = crate::object_storage::descriptor(root).unwrap().0;
        let worker = Worker::start(root.to_owned(), String::new(), Arc::new(data.store)).unwrap();
        let send = |id: &str, target: &str| {
            worker.client().cloud(&crate::cloud::Action::StoreObject {
                id: id.into(),
                binding: target.into(),
            })
        };
        let id = "a".repeat(32);
        assert!(send("private-input", &binding).is_err());
        assert!(send(&id, "private-input").is_err());
        let job = send(&id, &binding).unwrap();
        worker.finish().unwrap();
        let history = read_history(root).unwrap();
        let saved = history.jobs.last().unwrap();
        assert_eq!(job.id, saved.id);
        assert_eq!(
            serde_json::to_value(&saved.task).unwrap(),
            serde_json::json!({
                "type":"manual_webdav", "archive":id, "binding":binding
            })
        );
        assert!(
            !std::fs::read_to_string(root.join("operations-history.json"))
                .unwrap()
                .contains("private-")
        );
        assert!(!crate::cloud::request_path(root, &job.id).unwrap().exists());
    }

    #[test]
    fn daily_webdav_copy_is_explicit_and_bound_to_the_local_job() {
        let dir = tempfile::tempdir().unwrap();
        let at = "2026-12-11T08:00:00Z".parse().unwrap();
        let policy = Policy {
            daily: Some(crate::operations_config::Daily {
                hour: 7,
                minute: 0,
                time_zone: "UTC".into(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Policy::default()
        };
        for enabled in [false, true] {
            let mut settings =
                serde_json::json!({"endpoint":"https://example.org/dav","username":"library"});
            if enabled {
                settings["copy_daily_backups"] = true.into();
            }
            std::fs::write(dir.path().join("object-storage.json"), settings.to_string()).unwrap();
            let mut history = History::default();
            claim_due(dir.path(), &mut history, &policy, at).unwrap();
            let mut history = read_history(dir.path()).unwrap();
            claim_due(dir.path(), &mut history, &policy, at).unwrap();
            assert_eq!(history.jobs.len(), if enabled { 2 } else { 1 });
            assert!(matches!(history.jobs[0].task, Task::Backup { .. }));
            if enabled {
                let Task::ScheduledWebdav { archive, binding } = &history.jobs[1].task else {
                    panic!("expected an independent upload request");
                };
                assert_eq!(archive, &history.jobs[0].id);
                assert_eq!(
                    Some(binding.clone()),
                    crate::object_storage::daily_binding(dir.path())
                );
                settings["copy_daily_backups"] = false.into();
                std::fs::write(dir.path().join("object-storage.json"), settings.to_string())
                    .unwrap();
                assert!(
                    crate::object_storage::send_daily(dir.path(), archive, binding, None)
                        .unwrap_err()
                        .contains("authorization")
                );
            }
        }
    }

    #[test]
    fn a_missed_backup_is_made_once_and_a_resumed_schedule_starts_today() {
        let dir = tempfile::tempdir().unwrap();
        let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap();
        let daily = crate::operations_config::Daily {
            hour: 22,
            minute: 0,
            time_zone: "UTC".into(),
            days: elzevir_panel::Weekdays::default(),
        };
        let policy = Policy {
            daily: Some(daily.clone()),
            ..Policy::default()
        };
        // Written by hand at 10:00: nothing yet, but the start is recorded.
        let mut history = History::default();
        claim_due(
            dir.path(),
            &mut history,
            &policy,
            at("2026-12-21T10:00:00Z"),
        )
        .unwrap();
        let mut history = read_history(dir.path()).unwrap();
        assert!(history.jobs.is_empty());
        // Off at 22:00, on again the next morning, and restarted twice.
        for _ in 0..2 {
            claim_due(
                dir.path(),
                &mut history,
                &policy,
                at("2026-12-22T09:00:00Z"),
            )
            .unwrap();
            history = read_history(dir.path()).unwrap();
            assert_eq!(history.jobs.len(), 1);
        }
        let date = |s: &str| Some(s.parse::<jiff::civil::Date>().unwrap());
        // A month later the schedule is resumed: what was not due today is not made up for.
        let resumed = at("2027-01-22T09:00:00Z");
        let mut claim = history.last_daily;
        restart(&mut claim, None, Some(&daily), resumed);
        assert_eq!(claim, date("2027-01-21"));
        assert_eq!(policy.due(resumed, claim), None);
        // Saving the same schedule again, or pausing it, forgets nothing.
        let mut claim = date("2027-01-19");
        restart(&mut claim, Some(&daily), Some(&daily), resumed);
        restart(&mut claim, Some(&daily), None, resumed);
        assert_eq!(claim, date("2027-01-19"));
        // A claim already ahead of the clock never goes back.
        let mut claim = date("2027-02-01");
        restart(&mut claim, None, Some(&daily), resumed);
        assert_eq!(claim, date("2027-02-01"));
    }

    #[test]
    fn a_failed_backup_and_a_failed_upload_are_queued_again_after_the_wait() {
        let dir = tempfile::tempdir().unwrap();
        let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap();
        let policy = Policy {
            daily: Some(crate::operations_config::Daily {
                hour: 22,
                minute: 0,
                time_zone: "UTC".into(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Policy::default()
        };
        let mut history = History {
            last_daily: Some("2026-12-20".parse().unwrap()),
            ..History::default()
        };
        let mut count = |now: &str, end: State| {
            claim_due(dir.path(), &mut history, &policy, at(now)).unwrap();
            history.jobs.iter_mut().for_each(|job| job.state = end);
            history.jobs.len()
        };
        assert_eq!(count("2026-12-21T22:00:00Z", State::Failed), 1);
        assert_eq!(count("2026-12-21T22:09:00Z", State::Failed), 1);
        assert_eq!(count("2026-12-21T22:10:00Z", State::Failed), 2);
        assert_eq!(count("2026-12-21T23:00:00Z", State::Failed), 2);
        assert_eq!(count("2026-12-21T23:10:00Z", State::Completed), 3);
        assert_eq!(count("2026-12-22T21:59:00Z", State::Completed), 3);
        assert_eq!(count("2026-12-22T22:00:00Z", State::Completed), 4);
        // The claim of a clock that was years ahead does not hold the schedule until then.
        history.last_daily = Some("2099-01-01".parse().unwrap());
        claim_due(
            dir.path(),
            &mut history,
            &policy,
            at("2026-12-23T09:00:00Z"),
        )
        .unwrap();
        assert_eq!(history.last_daily, Some("2026-12-22".parse().unwrap()));
        assert_eq!(history.jobs.len(), 4);
        claim_due(
            dir.path(),
            &mut history,
            &policy,
            at("2026-12-23T22:00:00Z"),
        )
        .unwrap();
        assert_eq!(history.jobs.len(), 5);
    }

    fn eventually(what: &str, mut met: impl FnMut() -> bool) {
        for _ in 0..600 {
            if met() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("{what}");
    }

    #[test]
    fn a_damaged_policy_or_an_unwritable_history_does_not_end_the_worker() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let data = crate::open_store(root).unwrap();
        let worker = Worker::start(root.to_owned(), String::new(), Arc::new(data.store)).unwrap();
        let client = worker.client();
        let policy = root.join("operations.toml");
        std::fs::write(&policy, "keep = \"many\"").unwrap();
        let requested = client.submit(automatic()).unwrap();
        let state = |client: &Client, id: &str| {
            let state = client.0.state.lock().unwrap();
            let job = state.history.jobs.iter().find(|job| job.id == id);
            job.map(|job| job.state)
        };
        eventually("a request runs without a readable policy", || {
            state(&client, &requested.id) == Some(State::Completed)
        });
        // Nothing can be recorded, as on a full disk, and a schedule comes due.
        let record = root.join("operations-history.json");
        eventually("the request is recorded", || {
            read_history(root).is_ok_and(|h| h.jobs.iter().all(|job| !job.state.active()))
        });
        std::fs::remove_file(&record).unwrap();
        std::fs::create_dir(&record).unwrap();
        std::fs::write(
            &policy,
            "[daily]\nhour = 0\nminute = 0\ntime_zone = \"UTC\"\n",
        )
        .unwrap();
        client.0.wake.notify_one();
        eventually("the schedule runs without a history file", || {
            let state = client.0.state.lock().unwrap();
            state.history.jobs.len() == 2 && !state.history.jobs.iter().any(|j| j.state.active())
        });
        std::fs::remove_dir(&record).unwrap();
        eventually("the history is written again", || {
            client.0.wake.notify_one();
            read_history(root).is_ok_and(|history| history.jobs.len() == 2)
        });
        worker.finish().unwrap();
    }

    #[test]
    fn a_server_of_before_reads_the_history_of_a_damaged_object() {
        let directory = tempfile::tempdir().unwrap();
        let record = serde_json::json!({"id":"0123456789abcdef0123456789abcdef",
            "task":{"type":"configure_cloud"}, "state":"failed",
            "storage_failure":"integrity", "damaged_object":"abc.v1.3",
            "at":"2026-12-04T00:00:00Z"});
        let history = History {
            jobs: vec![serde_json::from_value(record).unwrap()],
            ..History::default()
        };
        save_history(directory.path(), &history).unwrap();
        let saved =
            std::fs::read_to_string(directory.path().join("operations-history.json")).unwrap();
        assert!(!saved.contains("damaged_object"), "{saved}");
        assert!(saved.contains("integrity"), "{saved}");
        assert!(read_history(directory.path()).is_ok());
    }

    #[test]
    fn storage_failure_history_uses_only_known_codes() {
        let record = serde_json::json!({"id":"test", "task":{"type":"configure_cloud"},
            "state":"failed", "at":"2026-12-04T00:00:00Z"});
        let mut job: Job = serde_json::from_value(record).unwrap();
        assert!(job.storage_failure.is_none());
        assert!(StorageFailure::from_error("private provider response").is_none());
        for (message, code) in [
            (crate::object_storage::OCCUPIED, "occupied"),
            (
                crate::object_storage::FOLDER_MISSING,
                "destination_unavailable",
            ),
            (
                crate::object_storage::FOLDER_UNWRITABLE,
                "destination_unwritable",
            ),
            (
                crate::object_storage::PUBLICATION_UNCERTAIN,
                "publication_uncertain",
            ),
            (crate::object_storage::FOLDER_FULL, "destination_full"),
            (crate::object_storage::CORRUPT, "integrity"),
            (crate::object_storage::DENIED, "remote_denied"),
            (crate::object_storage::MISSING, "remote_missing"),
            (crate::object_storage::INTERRUPTED, "read_interrupted"),
            (crate::object_storage::SLOW, "read_interrupted"),
        ] {
            job.storage_failure = StorageFailure::from_error(message);
            let saved = serde_json::to_value(&job).unwrap();
            assert_eq!(saved["storage_failure"], code);
        }
    }

    #[test]
    fn private_cloud_answers_are_consumed_without_entering_job_history() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        let worker = Worker::start(
            directory.path().to_owned(),
            "config".to_owned(),
            Arc::new(data.store),
        )
        .unwrap();
        let job = worker
            .client()
            .cloud(&crate::cloud::Action::Answer {
                id: "a".repeat(32),
                revision: "b".repeat(32),
                value: "fictional-private-provider-answer".to_owned(),
            })
            .unwrap();
        worker.finish().unwrap();
        assert!(
            !crate::cloud::request_path(directory.path(), &job.id)
                .unwrap()
                .exists()
        );
        let history =
            std::fs::read_to_string(directory.path().join("operations-history.json")).unwrap();
        assert!(!history.contains("fictional-private-provider-answer"));
        assert!(!history.contains("revision"));
        assert_eq!(
            read_history(directory.path())
                .unwrap()
                .jobs
                .first()
                .unwrap()
                .state,
            State::Failed
        );
    }
    #[test]
    fn accepted_backup_survives_client_drop_and_stop_releases_the_store() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        let store = Arc::new(data.store);
        let weak = Arc::downgrade(&store);
        let worker = Worker::start(
            directory.path().to_owned(),
            "[server]\ndata_dir='.'\n".to_owned(),
            store,
        )
        .unwrap();
        let client = worker.client();
        let job = client
            .submit(Task::Backup {
                options: elzevir_panel::BackupOptions::default(),
            })
            .unwrap();
        drop(client);
        worker.finish().unwrap();
        assert!(weak.upgrade().is_none());
        let history = read_history(directory.path()).unwrap();
        let finished = history
            .jobs
            .iter()
            .find(|entry| entry.id == job.id)
            .unwrap();
        assert_eq!(finished.state, State::Completed);
        assert!(
            crate::backup_cli::artifact(directory.path(), &job.id)
                .unwrap()
                .is_file()
        );
    }
    #[test]
    fn a_new_library_has_its_daily_backup_and_starts_it_at_the_next_hour_that_comes() {
        let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
        for (created, later, date) in [
            // In the morning: that same night.
            ("2026-12-10T13:00:00Z", "2026-12-10T23:00:00Z", "2026-12-10"),
            // After 20:00 in the library: the next night, and nothing at the first start.
            ("2026-12-11T01:00:00Z", "2026-12-11T23:00:00Z", "2026-12-11"),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let created = created.parse().unwrap();
            start_daily(directory.path(), &zone, created).unwrap();
            let policy = crate::operations_config::load(directory.path()).unwrap();
            assert_eq!(policy.keep, 7);
            let daily = policy.daily.as_ref().unwrap();
            assert_eq!((daily.hour, daily.minute), (20, 0));
            assert_eq!(daily.time_zone, "America/Sao_Paulo");
            assert!(daily.days.is_every());
            let mut history = read_history(directory.path()).unwrap();
            claim_due(directory.path(), &mut history, &policy, created).unwrap();
            assert!(history.jobs.is_empty(), "nothing at the first start");
            claim_due(
                directory.path(),
                &mut history,
                &policy,
                later.parse().unwrap(),
            )
            .unwrap();
            assert_eq!(history.jobs.len(), 1);
            assert_eq!(history.last_daily, Some(date.parse().unwrap()));
        }
    }
    #[test]
    fn an_empty_library_removes_no_older_backup() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::write(root.join("operations.toml"), "keep = 1").unwrap();
        // The good backup of the library whose database was replaced by a new one.
        let good = "a".repeat(32);
        std::fs::create_dir(root.join("backups")).unwrap();
        std::fs::write(crate::backup_cli::artifact(root, &good).unwrap(), "good").unwrap();
        crate::local_artifacts::record(root, &good).unwrap();
        let count = || std::fs::read_dir(root.join("backups")).unwrap().count();
        let store = {
            // Prepared aside, because this folder already holds the backup of a library.
            let new = tempfile::tempdir().unwrap();
            let crate::DataDir { store, _lock } = crate::open_store(new.path()).unwrap();
            store.shutdown().unwrap();
            std::fs::copy(new.path().join("elzevir.db"), root.join("elzevir.db")).unwrap();
            Arc::new(crate::open_store(root).unwrap().store)
        };
        let backup = || {
            let worker = Worker::start(
                root.to_owned(),
                "[server]\ndata_dir='.'\n".to_owned(),
                Arc::clone(&store),
            )
            .unwrap();
            worker
                .client()
                .submit(Task::Backup {
                    options: elzevir_panel::BackupOptions::default(),
                })
                .unwrap();
            worker.finish().unwrap();
        };
        backup();
        backup();
        assert_eq!(count(), 3, "an empty library removes nothing");
        rusqlite::Connection::open(root.join("elzevir.db"))
            .unwrap()
            .execute_batch(
                "INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro');
                 INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro');",
            )
            .unwrap();
        backup();
        assert_eq!(count(), 1, "a library with a record keeps its limit");
    }
    #[test]
    fn retention_preserves_unknown_files_and_the_latest_snapshot() {
        let directory = tempfile::tempdir().unwrap();
        let backups = directory.path().join("backups");
        std::fs::create_dir(&backups).unwrap();
        std::fs::write(backups.join("operator-notes.age"), "do not delete").unwrap();
        let mut history = History::default();
        for number in 0..3_u8 {
            let id = format!("{number:032x}");
            std::fs::write(
                crate::backup_cli::artifact(directory.path(), &id).unwrap(),
                "fixture",
            )
            .unwrap();
            history.jobs.push(Job {
                id,
                task: Task::Backup {
                    options: elzevir_panel::BackupOptions::default(),
                },
                phase: None,
                storage_failure: None,
                damaged_object: None,
                state: State::Completed,
                at: "2026-11-17T00:00:00Z".to_owned(),
            });
        }
        retain(directory.path(), &history, 1, |_, _| true).unwrap();
        assert!(
            crate::backup_cli::artifact(directory.path(), &format!("{:032x}", 2))
                .unwrap()
                .exists()
        );
        assert_eq!(std::fs::read_dir(backups).unwrap().count(), 2);
    }
}
