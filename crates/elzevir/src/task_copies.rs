// SPDX-License-Identifier: GPL-3.0-or-later
//! The backup and the copy that leaves the computer, as the tasks page shows them
//! (docs/specs/operations/tasks.md, item 21). The operations worker makes them and keeps
//! their history (docs/specs/operations/scheduler.md); this reads it, so that the staff's
//! page and the server's panel say the same.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use elzevir_app::commands::WriteCommand;
use elzevir_app::staff::StaffId;
use elzevir_app::tasks::{
    AskedRun, RUNS_PER_PAGE, RunsAsk, RunsPage, Task, TaskCommand, TaskEnd, TaskHistory,
    TaskOutcome, TaskPast, TaskReadError, TaskRun, TaskSchedule, TaskSwitch,
};
use elzevir_panel::{BackupScope, DailyRun};
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::backup_retries::{self, Retry};
use crate::operations::{Client, Job, State, Task as Work};
use crate::operations_config::Policy;

/// How long after its time a backup that is not done is late: its first two retries.
const LATE: SignedDuration = SignedDuration::from_hours(2);
/// How often [`Copies::back_up`] looks whether the copy is ready.
const LOOK: Duration = Duration::from_millis(200);

/// The copies of this installation.
#[derive(Clone)]
pub(crate) struct Copies {
    /// Where the installation's settings are.
    pub directory: PathBuf,
    /// The worker that makes the copies.
    pub worker: Client,
    /// The library's time zone.
    pub time_zone: TimeZone,
}

impl Copies {
    /// The copies of the installation in `directory`, made by `worker`.
    pub(crate) fn of(directory: &Path, worker: Client, time_zone: &TimeZone) -> Self {
        Self {
            directory: directory.to_owned(),
            worker,
            time_zone: time_zone.clone(),
        }
    }

    /// The jobs of `task`, the oldest first. The worker's messages may name a folder, so an
    /// error here has none of them.
    fn jobs(&self, task: Task) -> Result<Vec<Job>, TaskReadError> {
        let view = self.worker.view().map_err(|_| unread())?;
        let of_task = |job: &Job| match (&job.task, task) {
            (Work::Backup { options }, Task::Backup) => options.scope == BackupScope::Full,
            (
                Work::ScheduledWebdav { .. } | Work::ManualWebdav { .. } | Work::CloudBackup { .. },
                Task::RemoteCopy,
            ) => true,
            _ => false,
        };
        Ok(view.jobs.into_iter().filter(of_task).collect())
    }

    fn run(&self, job: &Job) -> Option<TaskRun> {
        let at: Timestamp = job.at.parse().ok()?;
        Some(TaskRun {
            day: at.to_zoned(self.time_zone.clone()).date(),
            started: at,
            // The worker keeps when a copy was asked for, and not when it was ready.
            ended: None,
            outcome: match job.state {
                State::Queued | State::Running => None,
                State::Completed => Some(TaskOutcome::Done),
                State::Failed => Some(TaskOutcome::Failed),
                State::Interrupted => Some(TaskOutcome::Interrupted),
            },
            handled: 0,
            left_out: 0,
            asked_by: None,
        })
    }

    /// Whether the library chose days for `task`.
    pub(crate) fn switch(&self, task: Task) -> TaskSwitch {
        if task == Task::Backup {
            return match self.worker.view() {
                Ok(view) if view.policy.daily.is_some() => TaskSwitch::On,
                Ok(_) => TaskSwitch::OnlyAsked,
                Err(_) => TaskSwitch::Unread,
            };
        }
        if crate::object_storage::daily_binding(&self.directory).is_some() {
            return TaskSwitch::On;
        }
        match crate::cloud_plans::load(&self.directory) {
            Ok(plans) if plans.iter().any(|plan| plan.daily.is_some()) => TaskSwitch::On,
            Ok(_) => TaskSwitch::Off,
            Err(_) => TaskSwitch::Unread,
        }
    }

    /// When `task` runs next, for a server that started at `up_since`.
    pub(crate) fn schedule(&self, task: Task, up_since: Timestamp, now: Timestamp) -> TaskSchedule {
        let unknown = TaskSchedule {
            up_since,
            next: None,
            expected: None,
        };
        if task != Task::Backup {
            return unknown;
        }
        let (Ok(view), Ok(claimed)) = (self.worker.view(), self.worker.last_daily()) else {
            return unknown;
        };
        TaskSchedule {
            next: next(&view.policy, &view.jobs, claimed, now),
            expected: expected(&view.policy, now, &self.time_zone),
            ..unknown
        }
    }

    /// Makes a backup for `staff`, and waits at most `patience` for its end.
    pub(crate) fn back_up(
        &self,
        store: &ElzevirStore,
        staff: StaffId,
        patience: Duration,
    ) -> AskedRun {
        let started = Instant::now();
        let busy = |jobs: &[Job]| {
            jobs.iter()
                .any(|job| matches!(job.state, State::Queued | State::Running))
        };
        match self.worker.view() {
            Ok(view) if busy(&view.jobs) => return AskedRun::Running,
            Ok(_) => {}
            Err(_) => return AskedRun::NotBegun,
        }
        // Who asked is recorded first: a copy nobody can be named for is not made.
        let asked = WriteCommand::Tasks(TaskCommand::AskCopy {
            task: Task::Backup,
            at: Timestamp::now(),
        });
        let asked = store
            .submit_as(staff.0, asked)
            .map(elzevir_store::Pending::wait);
        if !matches!(asked, Ok(Ok(_))) {
            return AskedRun::NotBegun;
        }
        let Ok(job) = self.worker.submit(Work::Backup {
            options: elzevir_panel::BackupOptions::default(),
        }) else {
            // The worker took another job in the meantime.
            return AskedRun::Running;
        };
        while started.elapsed() < patience {
            std::thread::sleep(LOOK);
            let Ok(view) = self.worker.view() else {
                return AskedRun::GoesOn;
            };
            let state = view.jobs.iter().find(|one| one.id == job.id);
            match state.map(|job| job.state) {
                Some(State::Queued | State::Running) => {}
                Some(State::Completed) => return AskedRun::Ran(TaskEnd::done(0)),
                Some(State::Failed | State::Interrupted) => {
                    return AskedRun::Ran(TaskEnd::FAILED);
                }
                // Newer jobs took its place in the history.
                None => return AskedRun::GoesOn,
            }
        }
        AskedRun::GoesOn
    }
}

fn unread() -> TaskReadError {
    TaskReadError("the history of the copies is not readable".to_owned())
}

/// The next automatic backup: another try of the one that failed, or the next chosen time.
fn next(
    policy: &Policy,
    jobs: &[Job],
    claimed: Option<jiff::civil::Date>,
    now: Timestamp,
) -> Option<Timestamp> {
    let daily = policy.daily.as_ref()?;
    let chosen = match policy.next(now, claimed)? {
        DailyRun::Due => now,
        DailyRun::At(at) => {
            let zone = TimeZone::get(&daily.time_zone).ok()?;
            at.to_zoned(zone).ok()?.timestamp()
        }
    };
    match backup_retries::local(policy, jobs, now) {
        Some(Retry::At(again)) => Some(again.min(chosen)),
        Some(Retry::Exhausted) | None => Some(chosen),
    }
}

/// The day, in the library's zone, of the latest chosen time that is past by [`LATE`].
fn expected(policy: &Policy, now: Timestamp, zone: &TimeZone) -> Option<jiff::civil::Date> {
    let moment = policy
        .daily
        .as_ref()?
        .latest_moment(now.checked_sub(LATE).ok()?)?;
    Some(moment.to_zoned(zone.clone()).date())
}

/// The history of every task: the store's, and the worker's for the copies.
pub(crate) struct History {
    /// The history the server writes.
    pub store: Arc<ElzevirStore>,
    /// The copies.
    pub copies: Copies,
}

impl TaskHistory for History {
    fn past(&self, task: Task) -> Result<TaskPast, TaskReadError> {
        if task.has_runs() {
            return self.store.past(task);
        }
        let runs = self.copies.jobs(task)?;
        let runs = runs.iter().rev().filter_map(|job| self.copies.run(job));
        let mut past = TaskPast::default();
        for run in runs {
            if run.outcome == Some(TaskOutcome::Done) {
                past.last_done = past.last_done.or(Some(run.day));
            }
            // The newest comes first, so the oldest is what stays.
            past.first_try = Some(run.day);
            past.last.get_or_insert(run);
        }
        Ok(past)
    }

    fn runs(&self, ask: &RunsAsk) -> Result<RunsPage, TaskReadError> {
        if ask.task.has_runs() {
            return self.store.runs(ask);
        }
        let jobs = self.copies.jobs(ask.task)?;
        let runs: Vec<TaskRun> = jobs
            .iter()
            .rev()
            .filter_map(|job| self.copies.run(job))
            .collect();
        Ok(RunsPage {
            kept: runs.len(),
            // Each made a copy, or failed to.
            eventful: runs.len(),
            runs: runs
                .into_iter()
                .skip(ask.page.saturating_sub(1).saturating_mul(RUNS_PER_PAGE))
                .take(RUNS_PER_PAGE)
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;
    use crate::operations_config::Daily;

    const ZONE: &str = "America/Sao_Paulo";

    fn at(text: &str) -> Timestamp {
        format!("{text}[{ZONE}]")
            .parse::<jiff::Zoned>()
            .unwrap()
            .timestamp()
    }

    /// Every day at two in the morning.
    fn policy() -> Policy {
        Policy {
            daily: Some(Daily {
                hour: 2,
                minute: 0,
                time_zone: ZONE.to_owned(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Policy::default()
        }
    }

    fn backup(state: State, moment: Timestamp) -> Job {
        Job {
            id: "a".repeat(32),
            task: Work::Backup {
                options: elzevir_panel::BackupOptions::default(),
            },
            state,
            phase: None,
            storage_failure: None,
            damaged_object: None,
            at: moment.to_string(),
        }
    }

    #[test]
    fn the_next_backup_is_the_chosen_time_or_the_next_try() {
        let now = at("2026-12-23T02:05:00");
        let claimed = Some(date(2026, 12, 23));
        let tried = |state| [backup(state, at("2026-12-23T02:00:00"))];
        let next = |jobs: &[Job]| next(&policy(), jobs, claimed, now);
        let tomorrow = Some(at("2026-12-24T02:00:00"));
        assert_eq!(next(&tried(State::Completed)), tomorrow);
        let again = Some(at("2026-12-23T02:10:00"));
        assert_eq!(next(&tried(State::Failed)), again);
        // Without chosen days there is no next one.
        assert_eq!(super::next(&Policy::default(), &[], None, now), None);
    }

    #[test]
    fn a_backup_is_expected_two_hours_after_its_time() {
        let zone = TimeZone::get(ZONE).unwrap();
        let expected = |now| expected(&policy(), now, &zone);
        let before = Some(date(2026, 12, 22));
        assert_eq!(expected(at("2026-12-23T03:59:00")), before);
        let after = Some(date(2026, 12, 23));
        assert_eq!(expected(at("2026-12-23T04:00:00")), after);
        assert_eq!(
            super::expected(&Policy::default(), at("2026-12-23T04:00:00"), &zone),
            None
        );
    }
}
