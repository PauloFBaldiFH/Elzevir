// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run that marks late the serial issues that did not come by their date plus
//! grace, as Koha's `misc/cronjobs/serialsUpdate.pl -c` does from `cron.daily`
//! (docs/specs/serials/late-issues.md, items 3 and 7). The server tries every hour and the
//! store lets only the day's first run mark issues. The first try waits ten minutes after
//! the server starts, so a server opened for a moment, as in a test, changes no issue.

use std::sync::Arc;

use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::serial_issues::{IssueCommand, IssueOutput, LateNumbering, LateRun};
use elzevir_app::tasks::TaskEnd;
use elzevir_store::ElzevirStore;

use crate::logging::{self, Event, LateEvent};

/// Submits the run for `today`; `None` when the writer could not run it.
async fn mark_late(
    store: &Arc<ElzevirStore>,
    today: jiff::civil::Date,
    numbering: &LateNumbering,
) -> Option<LateRun> {
    let store = Arc::clone(store);
    let numbering = Box::new(numbering.clone());
    let done = tokio::task::spawn_blocking(move || {
        let carry_notes = store
            .policies_in_force()
            .ok()?
            .technical
            .carry_notes()
            .value;
        let command = IssueCommand::MarkLate {
            today,
            carry_notes,
            numbering,
        };
        store
            .submit(WriteCommand::Issues(command))
            .map(elzevir_store::Pending::wait)
            .ok()
    })
    .await;
    match done {
        Ok(Some(Ok(WriteOutput::Issues(IssueOutput::MarkedLate(run))))) => Some(run),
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

/// Marks the late issues of `today` in the library's time zone. `numbering` reads the numbers
/// staff never typed (item 8); whether the next issue takes the note of the late one is the library's choice
/// (docs/specs/operations/policy-choices.md, item 130).
pub(crate) async fn mark(
    store: &Arc<ElzevirStore>,
    today: jiff::civil::Date,
    numbering: &LateNumbering,
    instance: &str,
) -> TaskEnd {
    let run = mark_late(store, today, numbering).await;
    let end = end(run.as_ref());
    log(instance, run);
    end
}
