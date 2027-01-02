// SPDX-License-Identifier: GPL-3.0-or-later
//! What each task of the server does, the loops that run them, and the run a staff member
//! asks for (docs/specs/operations/tasks.md, items 2 and 17). The loops and the request go
//! through the same door, one run of a task at a time.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::clock_hold;
use elzevir_app::harvest_sources::{HarvestSource, HarvestSources as _};
use elzevir_app::modules::Module;
use elzevir_app::patrons::Retention;
use elzevir_app::search::SearchIndex;
use elzevir_app::serial_issues::LateNumbering;
use elzevir_app::staff::StaffId;
use elzevir_app::tasks::{
    AskedRun, IndexState, Task, TaskEnd, TaskHistory as _, TaskRunner, TaskSchedule, TaskSwitch,
};
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_store::ElzevirStore;
use elzevir_web::{AppState, scheduled_reports_due};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};

use crate::bin_purge_run::{self, Asked};
use crate::clock_watch::{self, Clock};
use crate::covers_config::CoverSettings;
use crate::edi_servers::Servers;
use crate::health::Probe;
use crate::import_config::ImportRetention;
use crate::task_copies::Copies;
use crate::task_runs::{Tasks, Tried};
use crate::{
    age_run, cover_run, database_check, edi_run, embargo_run, harvest_run, import_expiry_run,
    late_issues_run, online_access_run, overdue_run, report_schedule_run, restore_rehearsal,
    subscription_batch_run, temporary_place_run,
};

/// How long between the tries of a task.
const EVERY: Duration = Duration::from_hours(1);
/// How long after the start the tasks of [`later`] wait, so that a server opened for a
/// moment, as in a test, changes nothing of theirs.
const FIRST: Duration = Duration::from_mins(10);
/// How long after the start the first look for a report on a schedule waits: a day missed
/// runs as soon as the server is back.
const FIRST_LOOK: Duration = Duration::from_secs(5);
/// How long between the looks for a report on a schedule.
const EACH_LOOK: Duration = Duration::from_mins(1);
/// How long the screen waits for the end of the run it asked for.
const PATIENCE: Duration = Duration::from_secs(5);

/// The tasks of the hourly round. As in Koha's night, the renewals come before the fines, so
/// that the fine of one day does not stop the renewal that would have ended it where the
/// library renews nothing for who owes, and both come before the notices. The holds go first: one
/// that ended today stops no renewal.
///
/// Koha: `debian/koha-common.cron.daily`.
const ROUND: [Task; 19] = [
    Task::ExpiredHolds,
    Task::SuspendedHolds,
    Task::AnyEditionRequests,
    Task::Bookings,
    Task::AutoRenewals,
    Task::Fines,
    Task::OverdueNotices,
    Task::DueNotices,
    Task::ExpiryNotices,
    Task::HoldReminders,
    Task::UnusedImages,
    Task::Embargoes,
    Task::ReturnClaims,
    Task::AccountClosing,
    Task::AgeMoves,
    Task::Retention,
    Task::LongOverdue,
    Task::OnlineAccess,
    Task::TemporaryPlaces,
];

/// The tasks that wait [`FIRST`] after the start, each in a loop of its own: a slow outside
/// source of covers holds no other task.
const LATER: [Task; 9] = [
    Task::LateIssues,
    Task::SubscriptionBatches,
    Task::BinPurge,
    Task::ImportBatches,
    Task::Harvests,
    Task::EdiFiles,
    Task::Covers,
    Task::DatabaseCheck,
    Task::RestoreRehearsal,
];

/// What the tasks need of the installation's settings.
pub(crate) struct WorkSettings {
    /// The library's time zone.
    pub time_zone: TimeZone,
    /// Whether the library has a channel to phones.
    pub phone: bool,
    /// The long overdue rule; without it the task is off.
    pub long_overdue: Option<LongOverdueSettings>,
    /// The retention periods of patrons' data.
    pub retention: Retention,
    /// The category the file says new patrons from the OPAC wait in, while the library marks
    /// none.
    pub waiting: Option<PatronCategoryId>,
    /// Whether the installation has the address of the library's privacy policy.
    pub policy_published: bool,
    /// Reads the numbers of issues staff never typed.
    pub numbering: LateNumbering,
    /// Where the staged import batches are.
    pub data_dir: PathBuf,
    /// How long a staged import batch stays.
    pub import_retention: ImportRetention,
    /// The outside sources of covers; without one the task is off.
    pub covers: CoverSettings,
    /// Where the folders of vendors are; without it none of their files comes or goes.
    pub edi_folder: Option<PathBuf>,
}

/// Every task of this server.
pub(crate) struct Works {
    tasks: Tasks,
    store: Arc<ElzevirStore>,
    /// The date of the computer: while it is in doubt most tasks wait
    /// (docs/specs/operations/clock.md, item 4).
    clock: Arc<Clock>,
    settings: WorkSettings,
    instance: String,
    /// When this server started.
    up_since: Timestamp,
    /// The next try of each task, once its loop said it.
    next: Mutex<BTreeMap<Task, Timestamp>>,
    /// The staff interface, which runs the reports; it holds this door, so it is taken back
    /// when the server closes.
    reports: Mutex<Option<AppState>>,
    /// Held while a task runs, so that it never runs twice at once.
    running: BTreeMap<Task, tokio::sync::Mutex<()>>,
    /// Turns true when the server is closing.
    closing: tokio::sync::watch::Receiver<bool>,
}

/// What the installation's file decides about whether a task runs.
#[derive(Clone, Copy)]
struct Set {
    long_overdue: bool,
    covers: bool,
    backup: bool,
}

impl WorkSettings {
    fn set(&self) -> Set {
        Set {
            long_overdue: self.long_overdue.is_some(),
            covers: !self.covers.sources.is_empty(),
            backup: restore_rehearsal::possible(&self.data_dir),
        }
    }
}

impl Works {
    /// The tasks of a server that starts now; closes the runs a stopped one left open.
    pub(crate) fn open(
        (store, clock): (Arc<ElzevirStore>, Arc<Clock>),
        settings: WorkSettings,
        instance: String,
        closing: tokio::sync::watch::Receiver<bool>,
    ) -> Self {
        Self {
            tasks: Tasks::open(Arc::clone(&store), instance.clone()),
            store,
            clock,
            settings,
            instance,
            up_since: Timestamp::now(),
            next: Mutex::default(),
            reports: Mutex::default(),
            running: Task::ALL
                .iter()
                .map(|task| (*task, tokio::sync::Mutex::default()))
                .collect(),
            closing,
        }
    }

    /// The loops that try the tasks until the server closes.
    pub(crate) fn spawn(
        self: &Arc<Self>,
        runtime: &tokio::runtime::Runtime,
    ) -> Vec<tokio::task::JoinHandle<()>> {
        let mut loops = vec![runtime.spawn(round(Arc::clone(self)))];
        for task in LATER {
            loops.push(runtime.spawn(later(Arc::clone(self), task)));
        }
        loops.push(runtime.spawn(reports_due(Arc::clone(self))));
        loops.push(runtime.spawn(clock_looks(Arc::clone(self))));
        loops
    }

    /// The date of the computer, for whoever else depends on it.
    pub(crate) fn clock(&self) -> Arc<Clock> {
        Arc::clone(&self.clock)
    }

    /// Whether the date is in doubt, after one more look: a clock that jumps while the server
    /// runs is found before the task that would follow it.
    async fn date_in_doubt(&self) -> bool {
        let clock = self.clock();
        tokio::task::spawn_blocking(move || clock.is_held())
            .await
            .unwrap_or(true)
    }

    /// Gives the interface that runs the reports on a schedule, or takes it back.
    pub(crate) fn reports_by(&self, state: Option<AppState>) {
        *self.reports.lock().unwrap_or_else(PoisonError::into_inner) = state;
    }

    fn reports(&self) -> Option<AppState> {
        let state = self.reports.lock();
        state.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn now(&self) -> Zoned {
        Timestamp::now().to_zoned(self.settings.time_zone.clone())
    }

    /// Runs `task` at `at` when the library wants it, after the run of it that is going on.
    async fn run(&self, task: Task, at: &Zoned) -> Tried {
        let Some(running) = self.running.get(&task) else {
            return Tried::NotBegun;
        };
        let _one = running.lock().await;
        self.begin(task, at, None).await
    }

    /// Runs `task` at `at` for `staff`, unless it is running at this moment.
    async fn ask(&self, task: Task, at: &Zoned, staff: StaffId) -> AskedRun {
        let Some(Ok(_one)) = self.running.get(&task).map(tokio::sync::Mutex::try_lock) else {
            return AskedRun::Running;
        };
        match self.begin(task, at, Some(staff)).await {
            Tried::Ran(end) => AskedRun::Ran(end),
            Tried::DoneToday => AskedRun::DoneToday,
            Tried::Off => AskedRun::Off,
            Tried::Held => AskedRun::Held,
            Tried::NotBegun => AskedRun::NotBegun,
        }
    }

    async fn begin(&self, task: Task, at: &Zoned, staff: Option<StaffId>) -> Tried {
        if clock_hold::waits(task) && self.date_in_doubt().await {
            return Tried::Held;
        }
        if self.asked(task, at).await == TaskSwitch::Off {
            return Tried::Off;
        }
        // On the heap: what every task keeps while it runs is large to carry around.
        let work = Box::pin(self.work(task, at));
        self.tasks.run(task, at, staff, work).await
    }

    /// Whether the library wants `task` to run at `at`.
    async fn asked(&self, task: Task, at: &Zoned) -> TaskSwitch {
        let (store, now) = (Arc::clone(&self.store), at.timestamp());
        let set = self.settings.set();
        tokio::task::spawn_blocking(move || switch(&store, set, task, now))
            .await
            .unwrap_or(TaskSwitch::Unread)
    }

    /// Whether the server should run `task` by itself at `at`. What the history cannot say
    /// is tried, and the start of the run then says that it cannot be written.
    async fn due(&self, task: Task, at: &Zoned) -> bool {
        let (store, today) = (Arc::clone(&self.store), at.date());
        tokio::task::spawn_blocking(move || {
            store
                .past(task)
                .map_or(true, |past| elzevir_app::tasks::due(task, &past, today))
        })
        .await
        .unwrap_or(false)
    }

    /// Does what `task` does, whether or not the history has it.
    async fn work(&self, task: Task, at: &Zoned) -> TaskEnd {
        let (store, instance, settings) = (&self.store, self.instance.as_str(), &self.settings);
        match task {
            Task::Fines => overdue_run::charge(store, at, instance).await,
            Task::ExpiredHolds => overdue_run::expire_holds(store, at, instance).await,
            Task::SuspendedHolds => overdue_run::resume_holds(store, at, instance).await,
            Task::AnyEditionRequests => overdue_run::follow_requests(store, at, instance).await,
            Task::Bookings => overdue_run::close_bookings(store, at, instance).await,
            Task::AutoRenewals => overdue_run::auto_renew(store, at, instance).await,
            Task::OverdueNotices => overdue_run::overdue_notices(store, at, instance).await,
            Task::DueNotices => overdue_run::due_notices(store, at, instance).await,
            Task::ExpiryNotices => {
                overdue_run::expiry_notices(store, at, settings.phone, instance).await
            }
            Task::HoldReminders => overdue_run::hold_reminders(store, at, instance).await,
            Task::LongOverdue => match settings.long_overdue.clone() {
                Some(rule) => overdue_run::long_overdue(store, at, rule, instance).await,
                None => TaskEnd::done(0),
            },
            Task::ReturnClaims => overdue_run::settle_claims(store, at, instance).await,
            Task::AccountClosing => {
                overdue_run::close_accounts(store, at, settings.policy_published, instance).await
            }
            Task::AgeMoves => age_run::run(store, at, settings.waiting, instance).await,
            Task::Retention => {
                let periods = (settings.retention, settings.waiting);
                overdue_run::retain(store, at.date(), periods, instance).await
            }
            Task::LateIssues => {
                late_issues_run::mark(store, at.date(), &settings.numbering, instance).await
            }
            Task::SubscriptionBatches => subscription_batch_run::run(store, at, instance).await,
            Task::UnusedImages => overdue_run::forget_images(store, instance).await,
            Task::OnlineAccess => online_access_run::follow(store, at.date()).await,
            Task::TemporaryPlaces => temporary_place_run::tell(store, at.date()).await,
            Task::Embargoes => embargo_run::run(store, &settings.data_dir, at).await,
            Task::EdiFiles => match self.reports() {
                Some(state) => {
                    let root = settings.edi_folder.clone();
                    let servers = Servers::new(Arc::clone(store), settings.data_dir.clone());
                    Box::pin(edi_run::round(store, (root, Arc::new(servers)), state)).await
                }
                None => TaskEnd::FAILED,
            },
            Task::BinPurge => {
                let closing = self.closing.clone();
                bin_purge_run::purge_day(store, at.timestamp(), closing, instance).await
            }
            Task::ImportBatches => {
                import_expiry_run::remove(&settings.data_dir, settings.import_retention, instance)
                    .await
            }
            Task::Harvests => harvest_run::ask_daily(store, at.timestamp()).await,
            Task::Covers => cover_run::look(store, &settings.covers, instance).await,
            Task::DatabaseCheck => database_check::run(store, self.closing.clone(), instance).await,
            Task::RestoreRehearsal => {
                let directory = settings.data_dir.clone();
                restore_rehearsal::run(directory, self.closing.clone(), instance).await
            }
            // The operations worker makes the copies, and nothing here begins them
            // (`task_copies.rs`).
            Task::Backup | Task::RemoteCopy => TaskEnd::FAILED,
            Task::ScheduledReports => match self.reports() {
                // Boxed: the state of the pages is most of what this future would hold.
                Some(state) => Box::pin(self.report_round(state)).await,
                None => TaskEnd::FAILED,
            },
        }
    }

    async fn report_round(&self, state: AppState) -> TaskEnd {
        report_schedule_run::round(&state, self.instance.as_str()).await
    }

    /// Says that `tasks` are tried again `wait` from now.
    fn next_in(&self, tasks: &[Task], wait: Duration) {
        let next = SignedDuration::try_from(wait)
            .ok()
            .and_then(|wait| Timestamp::now().checked_add(wait).ok());
        let mut all = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        for task in tasks {
            if let Some(next) = next {
                all.insert(*task, next);
            }
        }
    }

    /// Waits; `false` when the server is closing.
    async fn wait(&self, wait: Duration) -> bool {
        let mut closing = self.closing.clone();
        tokio::select! {
            () = tokio::time::sleep(wait) => true,
            changed = closing.wait_for(|closing| *closing) => {
                drop(changed);
                false
            }
        }
    }
}

/// Whether the library wants `task` to run `now` (item 11).
fn switch(store: &ElzevirStore, set: Set, task: Task, now: Timestamp) -> TaskSwitch {
    let on = |on: bool| if on { TaskSwitch::On } else { TaskSwitch::Off };
    match task {
        Task::ExpiryNotices | Task::HoldReminders | Task::ReturnClaims | Task::AgeMoves => {
            let Ok(policy) = store.policy_in_force() else {
                return TaskSwitch::Unread;
            };
            on(match task {
                Task::AgeMoves => policy.category_change_by_age().value,
                Task::ReturnClaims => policy.settles_claims_by_itself(),
                Task::ExpiryNotices => policy.membership_expiry_days_notice().value > 0,
                _ => policy.hold_reminder_days().value > 0,
            })
        }
        Task::LongOverdue => on(set.long_overdue),
        Task::Harvests => store
            .harvest_sources()
            .map_or(TaskSwitch::Unread, |sources| {
                on(sources.iter().any(HarvestSource::is_daily))
            }),
        Task::Bookings => on(store.module_switches().is_on(Module::Bookings)),
        Task::Covers => on(set.covers),
        Task::RestoreRehearsal => on(set.backup),
        Task::OnlineAccess => online_access_run::asked(store),
        Task::EdiFiles => edi_run::asked(store),
        Task::BinPurge => match bin_purge_run::asked(store, now) {
            Asked::Until(_) => TaskSwitch::On,
            Asked::No => TaskSwitch::Off,
            Asked::Unread => TaskSwitch::Unread,
        },
        _ => TaskSwitch::On,
    }
}

/// Runs [`ROUND`] when the server starts and then every hour. The two notices whose number
/// of days may be zero still work then, without a line in the history (item 11): that is how
/// turning them on again tells the patrons of the day only. The reminders also work after the
/// day's run, since each time drops the reminders that are no longer true
/// (docs/specs/circulation/hold-reminder.md, item 8).
async fn round(works: Arc<Works>) {
    works.next_in(&ROUND, Duration::ZERO);
    loop {
        let at = works.now();
        for task in ROUND {
            let again = match works.run(task, &at).await {
                Tried::Off => matches!(task, Task::ExpiryNotices | Task::HoldReminders),
                Tried::DoneToday => task == Task::HoldReminders,
                Tried::Ran(_) | Tried::NotBegun | Tried::Held => false,
            };
            if again {
                Box::pin(works.work(task, &at)).await;
            }
        }
        works.next_in(&ROUND, EVERY);
        tokio::select! {
            goes_on = works.wait(EVERY) => if !goes_on {
                return;
            },
            // What waited for the date does not wait an hour more.
            () = works.clock.trusted_again() => {}
        }
    }
}

/// Tries `task` ten minutes after the server starts and then every hour.
async fn later(works: Arc<Works>, task: Task) {
    let mut wait = FIRST;
    loop {
        works.next_in(&[task], wait);
        if !works.wait(wait).await {
            return;
        }
        wait = EVERY;
        let at = works.now();
        if works.due(task, &at).await {
            works.run(task, &at).await;
        }
    }
}

/// Looks at the clock every minute, so that the pages and the desk know at once.
async fn clock_looks(works: Arc<Works>) {
    while works.wait(clock_watch::EACH_LOOK).await {
        works.date_in_doubt().await;
    }
}

/// Looks every minute for a report whose day and time came. A look that finds none leaves no
/// line in the history, but for the one that says that a failure is over.
async fn reports_due(works: Arc<Works>) {
    let task = Task::ScheduledReports;
    let (mut wait, mut failed) = (FIRST_LOOK, false);
    loop {
        works.next_in(&[task], wait);
        if !works.wait(wait).await {
            return;
        }
        wait = EACH_LOOK;
        let Some(state) = works.reports() else {
            continue;
        };
        let look = scheduled_reports_due(&state).await;
        drop(state);
        let run = match look {
            Ok(due) => due || failed,
            Err(_) => !failed,
        };
        if run {
            let tried = works.run(task, &works.now()).await;
            failed = matches!(tried, Tried::Ran(end) if !end.done);
        }
    }
}

/// The tasks as the staff interface reaches them.
pub(crate) struct Runner {
    works: Arc<Works>,
    /// Where the run a staff member asks for goes on.
    runtime: tokio::runtime::Handle,
    copies: Copies,
    /// The catalog's index, which the others follow in the same round.
    index: Arc<dyn SearchIndex>,
    probe: Arc<Probe>,
}

impl Runner {
    /// The door to `works`, whose asked runs go on in `runtime`, to the copies, and to how
    /// the index is, as `probe` last saw it.
    pub(crate) fn new(
        works: &Arc<Works>,
        runtime: &tokio::runtime::Runtime,
        copies: Copies,
        (index, probe): (Arc<dyn SearchIndex>, Arc<Probe>),
    ) -> Self {
        Self {
            works: Arc::clone(works),
            runtime: runtime.handle().clone(),
            copies,
            index,
            probe,
        }
    }

    /// The date of the computer, for the staff pages.
    pub(crate) fn clock(&self) -> Arc<Clock> {
        self.works.clock()
    }

    /// When the server started, and how it was last seen, for the page of its health.
    pub(crate) fn server(&self) -> (Timestamp, Arc<Probe>) {
        (self.works.up_since, Arc::clone(&self.probe))
    }
}

impl TaskRunner for Runner {
    fn switch(&self, task: Task) -> TaskSwitch {
        if !task.has_runs() {
            return self.copies.switch(task);
        }
        let set = self.works.settings.set();
        switch(&self.works.store, set, task, Timestamp::now())
    }

    fn schedule(&self, task: Task) -> TaskSchedule {
        let up_since = self.works.up_since;
        if !task.has_runs() {
            return self.copies.schedule(task, up_since, Timestamp::now());
        }
        let next = self
            .works
            .next
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        TaskSchedule {
            up_since,
            next: next.get(&task).copied(),
            expected: None,
        }
    }

    fn index(&self) -> Option<IndexState> {
        let cursor = self.index.cursor().ok()?;
        Some(IndexState {
            waiting: self.works.store.effects_after(cursor).ok()?.into(),
            failed: self.probe.index_failed(),
        })
    }

    fn run_now(&self, task: Task, staff: StaffId) -> AskedRun {
        match task {
            Task::Backup => return self.copies.back_up(&self.works.store, staff, PATIENCE),
            // It follows the backup, or its own plan.
            Task::RemoteCopy => return AskedRun::Off,
            _ => {}
        }
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let works = Arc::clone(&self.works);
        self.runtime.spawn(async move {
            let ran = works.ask(task, &works.now(), staff).await;
            // Nobody listens any more when the run took longer than the screen waits; the
            // history has its end.
            send.send(ran).ok();
        });
        match receive.recv_timeout(PATIENCE) {
            Ok(ran) => ran,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => AskedRun::GoesOn,
            // The server is closing.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => AskedRun::NotBegun,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// EMP-9 of the audit of 2026-12: the fine of a day came before the renewal it then stopped
    /// (docs/specs/circulation/automatic-renewal.md, item 3).
    #[test]
    fn the_night_renews_before_it_charges_and_charges_before_it_tells() {
        let order = [
            Task::ExpiredHolds,
            Task::AutoRenewals,
            Task::Fines,
            Task::OverdueNotices,
        ];
        let places = order.map(|task| ROUND.iter().position(|other| *other == task).unwrap());
        assert!(places.is_sorted(), "{places:?}");
    }
}
