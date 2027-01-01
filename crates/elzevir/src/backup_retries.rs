// SPDX-License-Identifier: GPL-3.0-or-later
//! When the automatic backup is tried again after a failure (scheduler.md, "Failed runs").
//!
//! The answer comes from the recorded jobs alone, so it survives a restart and the history
//! file keeps the format that earlier versions read.

use crate::operations::{Job, State, StorageFailure, Task};
use crate::operations_config::Policy;

/// Minutes between an attempt that failed and the next one. A computer that lost its network
/// is often back within minutes, and a full disk needs a person.
const WAITS: [i64; 3] = [10, 60, 240];

/// What follows a run without success.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Retry {
    /// Another attempt, from this moment on.
    At(jiff::Timestamp),
    /// Every attempt of this run failed. The next scheduled run starts over.
    Exhausted,
}

impl Retry {
    pub(crate) fn due(self, now: jiff::Timestamp) -> bool {
        matches!(self, Self::At(at) if at <= now)
    }
}

/// Reads the attempts of one run, in queue order.
fn after<'a>(attempts: impl Iterator<Item = &'a Job>, now: jiff::Timestamp) -> Option<Retry> {
    let mut failures = 0;
    let mut last = None;
    for job in attempts {
        match job.state {
            State::Queued | State::Running | State::Completed => return None,
            State::Failed | State::Interrupted => {
                failures += 1;
                last = job.at.parse::<jiff::Timestamp>().ok();
            }
        }
    }
    let last = last?;
    let Some(minutes) = WAITS.get(failures - 1) else {
        return Some(Retry::Exhausted);
    };
    // A clock that went back must not turn a wait of minutes into one of months.
    let wait = jiff::SignedDuration::from_mins(*minutes);
    Some(Retry::At(
        last.min(now)
            .checked_add(wait)
            .unwrap_or(jiff::Timestamp::MAX),
    ))
}

/// The local backup of the latest scheduled time.
///
/// Any copy with all the data made since that time serves, also one that a person asked for.
pub(crate) fn local(policy: &Policy, jobs: &[Job], now: jiff::Timestamp) -> Option<Retry> {
    let since = policy.daily.as_ref()?.latest_moment(now)?;
    let full = |job: &&Job| {
        matches!(&job.task, Task::Backup { options } if options.scope == elzevir_panel::BackupScope::Full)
            && job
                .at
                .parse::<jiff::Timestamp>()
                .is_ok_and(|at| at >= since)
    };
    after(jobs.iter().filter(full), now)
}

/// The copy of the latest scheduled backup to the authorized folder.
///
/// A refusal that only a person can solve is not repeated: a wrong password tried again and
/// again can lock the account.
pub(crate) fn upload(jobs: &[Job], binding: &str, now: jiff::Timestamp) -> Option<(String, Retry)> {
    let (archive, refused) = jobs.iter().rev().find_map(|job| match &job.task {
        Task::ScheduledWebdav {
            archive,
            binding: destination,
        } if destination == binding => Some((archive, job.storage_failure)),
        _ => None,
    })?;
    if matches!(
        refused,
        Some(
            StorageFailure::Occupied
                | StorageFailure::Integrity
                | StorageFailure::RemoteDenied
                | StorageFailure::UploadLimit
                | StorageFailure::RemoteFull
        )
    ) {
        return None;
    }
    let same = |job: &&Job| {
        matches!(&job.task,
            Task::ScheduledWebdav { archive: id, binding: destination }
            | Task::ManualWebdav { archive: id, binding: destination }
                if id == archive && destination == binding)
    };
    after(jobs.iter().filter(same), now).map(|retry| (archive.clone(), retry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations_config::Daily;

    fn at(s: &str) -> jiff::Timestamp {
        s.parse().unwrap()
    }

    fn policy() -> Policy {
        Policy {
            daily: Some(Daily {
                hour: 22,
                minute: 0,
                time_zone: "America/Bahia".into(),
                days: elzevir_panel::Weekdays::default(),
            }),
            ..Policy::default()
        }
    }

    fn job(task: Task, state: State, moment: &str) -> Job {
        Job {
            id: "a".repeat(32),
            task,
            state,
            phase: None,
            storage_failure: None,
            damaged_object: None,
            at: moment.into(),
        }
    }

    fn backup(state: State, moment: &str) -> Job {
        let options = elzevir_panel::BackupOptions::default();
        job(Task::Backup { options }, state, moment)
    }

    /// 22:00 in Bahia is 01:00 UTC.
    #[test]
    fn a_failed_backup_is_tried_again_three_times_and_then_waits_for_the_next_date() {
        let mut jobs = vec![backup(State::Completed, "2026-12-21T01:00:10Z")];
        let now = at("2026-12-22T01:00:30Z");
        assert_eq!(local(&policy(), &jobs, now), None);
        for (failed, next) in [
            ("2026-12-22T01:00:10Z", "2026-12-22T01:10:10Z"),
            ("2026-12-22T01:10:40Z", "2026-12-22T02:10:40Z"),
            ("2026-12-22T02:11:00Z", "2026-12-22T06:11:00Z"),
        ] {
            jobs.push(backup(State::Failed, failed));
            let retry = local(&policy(), &jobs, at(failed)).unwrap();
            assert_eq!(retry, Retry::At(at(next)));
            assert!(!retry.due(at(failed)));
            assert!(retry.due(at(next)));
        }
        jobs.push(backup(State::Interrupted, "2026-12-22T06:11:30Z"));
        let retry = local(&policy(), &jobs, at("2026-12-22T12:00:00Z")).unwrap();
        assert_eq!(retry, Retry::Exhausted);
        assert!(!retry.due(at("2026-12-22T12:00:00Z")));
        // The next scheduled time has its own attempts.
        assert_eq!(local(&policy(), &jobs, at("2026-12-23T01:00:00Z")), None);
        // Without a schedule nothing is tried again.
        assert_eq!(local(&Policy::default(), &jobs, now), None);
    }

    #[test]
    fn a_complete_copy_made_since_then_ends_the_attempts_and_a_partial_one_does_not() {
        let now = at("2026-12-22T12:00:00Z");
        let failed = backup(State::Failed, "2026-12-22T01:00:10Z");
        let partial = Task::Backup {
            options: elzevir_panel::BackupOptions {
                scope: elzevir_panel::BackupScope::Database,
                ..Default::default()
            },
        };
        let jobs = [
            failed.clone(),
            job(partial, State::Completed, "2026-12-22T11:00:00Z"),
        ];
        assert!(local(&policy(), &jobs, now).is_some());
        for state in [State::Completed, State::Queued, State::Running] {
            let jobs = [failed.clone(), backup(state, "2026-12-22T11:00:00Z")];
            assert_eq!(local(&policy(), &jobs, now), None);
        }
    }

    #[test]
    fn a_clock_that_went_back_keeps_the_wait_short() {
        let jobs = [backup(State::Failed, "2027-06-01T00:00:00Z")];
        assert_eq!(
            local(&policy(), &jobs, at("2026-12-22T12:00:00Z")),
            Some(Retry::At(at("2026-12-22T12:10:00Z")))
        );
    }

    #[test]
    fn an_upload_is_tried_again_only_for_the_latest_copy_and_a_passing_failure() {
        let folder = "b".repeat(64);
        let copy = |archive: &str, state, moment| {
            let task = Task::ScheduledWebdav {
                archive: archive.into(),
                binding: folder.clone(),
            };
            job(task, state, moment)
        };
        let now = at("2026-12-22T01:06:00Z");
        let mut jobs = vec![
            copy("old", State::Failed, "2026-12-21T01:05:00Z"),
            copy("new", State::Failed, "2026-12-22T01:05:00Z"),
        ];
        let expected = Some(("new".to_owned(), Retry::At(at("2026-12-22T01:15:00Z"))));
        assert_eq!(upload(&jobs, &folder, now), expected);
        // Another folder was authorized since.
        assert_eq!(upload(&jobs, &"c".repeat(64), now), None);
        for refusal in [
            StorageFailure::RemoteDenied,
            StorageFailure::Occupied,
            StorageFailure::Integrity,
            StorageFailure::UploadLimit,
            StorageFailure::RemoteFull,
        ] {
            jobs[1].storage_failure = Some(refusal);
            assert_eq!(upload(&jobs, &folder, now), None);
        }
        jobs[1].storage_failure = Some(StorageFailure::ReadInterrupted);
        assert_eq!(upload(&jobs, &folder, now), expected);
        // The person already sent the same copy by hand.
        let manual = Task::ManualWebdav {
            archive: "new".into(),
            binding: folder.clone(),
        };
        jobs.push(job(manual, State::Completed, "2026-12-22T01:05:30Z"));
        assert_eq!(upload(&jobs, &folder, now), None);
    }
}
