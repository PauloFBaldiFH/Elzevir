// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run that marks late the serial issues that did not come by their date plus
//! grace, as Koha's `misc/cronjobs/serialsUpdate.pl -c` does from `cron.daily`
//! (docs/specs/serials/late-issues.md, items 3 and 7). The server tries every hour and the
//! store lets only the day's first run mark issues. The first try waits ten minutes after
//! the server starts, so a server opened for a moment, as in a test, changes no issue.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::serial_issues::{IssueCommand, IssueOutput, LateNumbering, LateRun};
use elzevir_app::tasks::{Task, TaskEnd};
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;

use crate::logging::{self, Event, LateEvent};
use crate::task_runs::Tasks;

/// How long after the start the first try waits.
const FIRST: Duration = Duration::from_mins(10);
/// How long between tries.
const EVERY: Duration = Duration::from_hours(1);

/// Submits the run for `today`; `None` when the writer could not run it.
async fn mark_late(
    store: &Arc<ElzevirStore>,
    today: jiff::civil::Date,
    numbering: &LateNumbering,
    carry_notes: bool,
) -> Option<LateRun> {
    let store = Arc::clone(store);
    let command = IssueCommand::MarkLate {
        today,
        carry_notes,
        numbering: Box::new(numbering.clone()),
    };
    let done = tokio::task::spawn_blocking(move || {
        store
            .submit(WriteCommand::Issues(command))
            .map(elzevir_store::Pending::wait)
    })
    .await;
    match done {
        Ok(Ok(Ok(WriteOutput::Issues(IssueOutput::MarkedLate(run))))) => Some(run),
        _ => None,
    }
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// What a run did, for the history of the tasks.
fn end(run: Option<&LateRun>) -> TaskEnd {
    run.map_or(TaskEnd::FAILED, |run| {
        TaskEnd::done(count(run.marked.len())).leaving(count(run.failed.len()))
    })
}

/// Logs what a try did: nothing on the day's later tries, the counts on the first, and
/// each subscription that failed (item 7).
fn log(instance: &str, run: Option<LateRun>) {
    match run {
        Some(run) if run.ran => {
            logging::emit(
                instance,
                Event::LateIssues(LateEvent::Marked {
                    marked: count(run.marked.len()),
                    failed: count(run.failed.len()),
                }),
            );
            for subscription in run.failed {
                logging::emit(
                    instance,
                    Event::LateIssues(LateEvent::SubscriptionFailed {
                        subscription: subscription.0,
                    }),
                );
            }
        }
        Some(_) => {}
        None => logging::emit(instance, Event::LateIssues(LateEvent::RunFailed)),
    }
}

/// Tries the late run ten minutes after the start and then every hour, with today in the
/// library's time zone, until `shutdown` turns true. `numbering` reads the numbers staff
/// never typed (item 8); `carry_notes` is `[serials] carry_notes`.
pub(crate) async fn run(
    (tasks, store): (Tasks, Arc<ElzevirStore>),
    time_zone: TimeZone,
    (numbering, carry_notes): (LateNumbering, bool),
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let mut wait = FIRST;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        wait = EVERY;
        let at = jiff::Timestamp::now().to_zoned(time_zone.clone());
        let work = async {
            let run = mark_late(&store, at.date(), &numbering, carry_notes).await;
            let end = end(run.as_ref());
            log(&instance, run);
            end
        };
        tasks.run(Task::LateIssues, &at, work).await;
    }
}
