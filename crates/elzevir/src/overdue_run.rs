// SPDX-License-Identifier: GPL-3.0-or-later
//! The run of overdue fines, overdue notices, long overdue Items and expired holds while the
//! server is up (docs/specs/circulation/account.md, docs/specs/circulation/notices.md,
//! docs/specs/circulation/holds.md).
//!
//! Koha runs `misc/cronjobs/fines.pl`, `automatic_renewals.pl -c`, `overdue_notices.pl -t`,
//! `advance_notices.pl -c`,
//! `longoverdue.pl` and
//! `holds/cancel_expired_holds.pl` from cron, and `batch_anonymise.pl` and
//! `cleanup_database.pl` for the retention periods (docs/specs/circulation/lgpd.md); here the
//! server runs
//! them when it starts and then every hour, so no system scheduler is needed. The same run
//! removes the images of news and pages that no text mentions. A run only
//! changes a fine when its cents change, and an Item already lost is left alone, so
//! running more often than daily charges the same.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::content_images::unused_before;
use elzevir_app::contents::{ContentCommand, ContentOutput};
use elzevir_app::patrons::{PatronCommand, PatronOutput, Retention};
use elzevir_app::return_claims::ReturnClaimCommand;
use elzevir_app::tasks::{Task, TaskEnd};
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_domain::policy::CirculationPolicy;
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;

use crate::logging::{self, Event};
use crate::task_runs::{Tasks, Tried};

/// How long between runs.
const EVERY: Duration = Duration::from_hours(1);

/// Submits one command and waits for what it did; `None` when it failed.
async fn submit(
    store: &Arc<ElzevirStore>,
    command: CirculationCommand,
) -> Option<CirculationOutput> {
    let store = Arc::clone(store);
    let done = tokio::task::spawn_blocking(move || {
        store
            .submit(WriteCommand::Circulation(command))
            .map(elzevir_store::Pending::wait)
    })
    .await;
    match done {
        Ok(Ok(Ok(WriteOutput::Circulation(output)))) => Some(output),
        _ => None,
    }
}

/// Removes the images of news and pages that no text mentions any more and that were
/// uploaded more than a day ago (docs/specs/interface/news-and-pages.md, item 19).
async fn forget_images(store: &Arc<ElzevirStore>, instance: &str) -> TaskEnd {
    let store = Arc::clone(store);
    let command = ContentCommand::ForgetImages {
        uploaded_before: unused_before(jiff::Timestamp::now()),
    };
    let done = tokio::task::spawn_blocking(move || {
        store
            .submit(WriteCommand::Content(command))
            .map(elzevir_store::Pending::wait)
    })
    .await;
    if let Ok(Ok(Ok(WriteOutput::Content(ContentOutput::Forgotten(removed))))) = done {
        // A run that removes nothing is the usual case and stays out of the log.
        if removed > 0 {
            logging::emit(instance, Event::ImagesForgotten(Some(count(removed))));
        }
        TaskEnd::done(count(removed))
    } else {
        logging::emit(instance, Event::ImagesForgotten(None));
        TaskEnd::FAILED
    }
}

/// Applies the retention periods, once a day. It runs with no period set too: the audit
/// log never keeps who had an Item when the patron keeps no reading history
/// (docs/specs/circulation/lgpd.md, item 37).
async fn retain(
    store: &Arc<ElzevirStore>,
    today: jiff::civil::Date,
    retention: Retention,
    instance: &str,
) -> TaskEnd {
    let store = Arc::clone(store);
    let done = tokio::task::spawn_blocking(move || {
        store
            .submit(WriteCommand::Patrons(PatronCommand::ApplyRetention {
                today,
                retention,
            }))
            .map(elzevir_store::Pending::wait)
    })
    .await;
    if let Ok(Ok(Ok(WriteOutput::Patrons(PatronOutput::RetentionApplied(applied))))) = done {
        if applied.ran {
            logging::emit(
                instance,
                Event::RetentionApplied {
                    history: count(applied.history),
                    log_lines: count(applied.log_lines),
                    anonymized: count(applied.anonymized + applied.waiting),
                    kept: count(applied.kept),
                    suggestions: count(applied.suggestions),
                    donors: count(applied.donors),
                },
            );
        }
        let handled = applied.history
            + applied.log_lines
            + applied.anonymized
            + applied.waiting
            + applied.suggestions
            + applied.donors;
        TaskEnd::done(count(handled)).leaving(count(applied.kept))
    } else {
        logging::emit(instance, Event::RetentionFailed);
        TaskEnd::FAILED
    }
}

/// Closes the accounts of the patrons whose days to change their mind are over, one command
/// each so that every patron's History tells it
/// (docs/specs/opac/privacy-policy-consent.md, items 14 to 18).
async fn close_accounts(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    policy_published: bool,
    instance: &str,
) -> TaskEnd {
    let (store, at) = (Arc::clone(store), at.clone());
    let done = tokio::task::spawn_blocking(move || {
        let mut closed = 0_u64;
        for close in store.accounts_to_close(&at, policy_published).ok()? {
            let command = WriteCommand::Patrons(PatronCommand::CloseAccount(close));
            match store.submit(command).ok()?.wait() {
                Ok(_) => closed += 1,
                // The patron changed their mind in the meantime (edge case 5).
                Err(elzevir_store::CommandFailed::Rejected(_)) => {}
                Err(_) => return None,
            }
        }
        Some(closed)
    })
    .await;
    let closed = done.ok().flatten();
    // A run that closes nothing is the usual case and stays out of the log.
    if closed != Some(0) {
        logging::emit(instance, Event::AccountsClosed(closed));
    }
    closed.map_or(TaskEnd::FAILED, TaskEnd::done)
}

/// Gives up the Items whose claim reached the library's term, each by its own command so
/// that every History tells it, and erases the settled claims past the days they are kept
/// (docs/specs/circulation/return-claims.md, items 12 and 16).
async fn settle_claims(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let (store, at) = (Arc::clone(store), at.clone());
    let done = tokio::task::spawn_blocking(move || {
        let due = store.claims_due(&at).ok()?;
        let mut lost = 0_u64;
        for claim in due.lost {
            let command = CirculationCommand::ReturnClaim(ReturnClaimCommand::Settle(claim));
            match store
                .submit(WriteCommand::Circulation(command))
                .ok()?
                .wait()
            {
                Ok(_) => lost += 1,
                // Somebody settled it, or the book turned up, in the meantime.
                Err(elzevir_store::CommandFailed::Rejected(_)) => {}
                Err(_) => return None,
            }
        }
        if due.old > 0 {
            let command = CirculationCommand::ForgetReturnClaims { at };
            store
                .submit(WriteCommand::Circulation(command))
                .ok()?
                .wait()
                .ok()?;
        }
        Some((lost, count(due.old)))
    })
    .await;
    let done = done.ok().flatten();
    // A run with nothing to do is the usual case and stays out of the log.
    if done != Some((0, 0)) {
        logging::emit(instance, Event::ReturnClaims(done));
    }
    done.map_or(TaskEnd::FAILED, |(lost, old)| TaskEnd::done(lost + old))
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// What a task did, from its line of the log: `None` when it failed.
fn told(instance: &str, (event, handled): (Event, Option<usize>)) -> TaskEnd {
    logging::emit(instance, event);
    handled.map_or(TaskEnd::FAILED, |handled| TaskEnd::done(count(handled)))
}

/// Charges the fines of the overdue loans.
async fn charge(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::ChargeOverdues { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::OverduesCharged(charged)) => (
            Event::OverdueFinesCharged {
                overdue: count(charged.overdue),
                charged: count(charged.charged),
            },
            Some(charged.charged),
        ),
        _ => (Event::OverdueFinesFailed, None),
    };
    told(instance, done)
}

/// Resumes the suspended holds whose day came. Always on, as Koha's cron job: only a hold
/// suspended until a day has a day to come.
async fn resume_holds(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::ResumeSuspendedHolds { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::SuspendedHoldsResumed { resumed }) => (
            Event::SuspendedHoldsResumed {
                resumed: count(resumed),
            },
            Some(resumed),
        ),
        _ => (Event::SuspendedHoldsFailed, None),
    };
    told(instance, done)
}

/// Renews the loans marked for automatic renewal, before the notices as in Koha's
/// `cron.daily`; the base and the notices are the store's policy.
async fn auto_renew(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::AutoRenew { at: at.clone() };
    let (done, left) = match submit(store, run).await {
        Some(CirculationOutput::AutoRenewed { renewed, refused }) => (
            (
                Event::AutoRenewed {
                    renewed: count(renewed),
                    refused: count(refused),
                },
                Some(renewed),
            ),
            refused,
        ),
        _ => ((Event::AutoRenewFailed, None), 0),
    };
    told(instance, done).leaving(count(left))
}

/// Queues the overdue notices.
async fn overdue_notices(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::QueueOverdueNotices { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::OverdueNoticesQueued { queued }) => (
            Event::OverdueNoticesQueued {
                queued: count(queued),
            },
            Some(queued),
        ),
        _ => (Event::OverdueNoticesFailed, None),
    };
    told(instance, done)
}

/// Queues the notices before and on the due date.
async fn due_notices(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::QueueDueNotices { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::DueNoticesQueued { queued }) => (
            Event::DueNoticesQueued {
                queued: count(queued),
            },
            Some(queued),
        ),
        _ => (Event::DueNoticesFailed, None),
    };
    told(instance, done)
}

/// Queues the notices of the enrolments about to end; `phone` says whether the library has a
/// channel to phones.
async fn expiry_notices(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    phone: bool,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::QueueExpiryNotices {
        at: at.clone(),
        phone,
    };
    let done = match submit(store, run).await {
        Some(CirculationOutput::ExpiryNoticesQueued { queued }) => (
            Event::ExpiryNoticesQueued {
                queued: count(queued),
            },
            Some(queued),
        ),
        _ => (Event::ExpiryNoticesFailed, None),
    };
    told(instance, done)
}

/// Queues the reminders of the holds waiting, and drops those no longer true.
async fn hold_reminders(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::QueueHoldReminders { at: at.clone() };
    let (done, queued) = match submit(store, run).await {
        Some(CirculationOutput::HoldRemindersQueued { queued, dropped }) => {
            (Some((count(queued), count(dropped))), Some(queued))
        }
        _ => (None, None),
    };
    told(instance, (Event::HoldReminders { done }, queued))
}

/// Cancels the holds past their last day to pick up.
async fn expire_holds(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::ExpireHolds { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::HoldsExpired { cancelled }) => (
            Event::HoldsExpired {
                cancelled: count(cancelled),
            },
            Some(cancelled),
        ),
        _ => (Event::HoldsExpiryFailed, None),
    };
    told(instance, done)
}

/// Marks the long overdue Items as lost.
async fn long_overdue(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    settings: LongOverdueSettings,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::MarkLongOverdue {
        at: at.clone(),
        settings,
    };
    let done = match submit(store, run).await {
        Some(CirculationOutput::LongOverdueMarked(marked)) => (
            Event::LongOverdueMarked {
                lost: count(marked.lost),
                charged: count(marked.charged),
            },
            Some(marked.lost),
        ),
        _ => (Event::LongOverdueFailed, None),
    };
    told(instance, done)
}

/// The choices of the library, read at each round
/// (docs/specs/operations/policy-choices.md, item 31); `None` when they could not be read.
async fn policy(store: &Arc<ElzevirStore>) -> Option<CirculationPolicy> {
    let store = Arc::clone(store);
    tokio::task::spawn_blocking(move || store.policy_in_force().ok())
        .await
        .ok()
        .flatten()
}

/// The notices of the day. The two whose number of days may be zero still run then, without
/// a line in the history (docs/specs/operations/tasks.md, item 11): that is how turning them
/// on again tells the patrons of the day only. The reminders also run after the day's run,
/// since each run drops the reminders that are no longer true
/// (docs/specs/circulation/hold-reminder.md, item 8).
async fn queue_notices(
    (tasks, store): (&Tasks, &Arc<ElzevirStore>),
    at: &jiff::Zoned,
    (policy, phone): (Option<&CirculationPolicy>, bool),
    instance: &str,
) {
    let overdue = overdue_notices(store, at, instance);
    tasks.run(Task::OverdueNotices, at, overdue).await;
    tasks
        .run(Task::DueNotices, at, due_notices(store, at, instance))
        .await;
    let expiry = expiry_notices(store, at, phone, instance);
    if policy.is_some_and(|policy| policy.membership_expiry_days_notice().value == 0) {
        expiry.await;
    } else {
        tasks.run(Task::ExpiryNotices, at, expiry).await;
    }
    let off = policy.is_some_and(|policy| policy.hold_reminder_days().value == 0);
    let reminders = || hold_reminders(store, at, instance);
    if off || tasks.run(Task::HoldReminders, at, reminders()).await == Tried::DoneToday {
        reminders().await;
    }
}

/// Runs the overdue fines, resumes the suspended holds whose day came and queues the overdue
/// notices, closes the accounts whose days to change one's mind are over, changes the
/// category of who grew past its ages when the library chose it, applies the
/// retention periods, and then the expired holds, when the library
/// chose it, and the long overdue Items, when they are configured, now and then every hour,
/// until `shutdown` turns true.
pub(crate) async fn run(
    (tasks, store): (Tasks, Arc<ElzevirStore>),
    (time_zone, phone): (TimeZone, bool),
    (overdue, retention): (Option<LongOverdueSettings>, Retention),
    policy_published: bool,
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        let at = &jiff::Timestamp::now().to_zoned(time_zone.clone());
        let (store, instance) = (&store, instance.as_str());
        tasks
            .run(Task::Fines, at, charge(store, at, instance))
            .await;
        let policy = policy(store).await;
        match &policy {
            Some(policy) if policy.expire_waiting_holds().value => {
                let expired = expire_holds(store, at, instance);
                tasks.run(Task::ExpiredHolds, at, expired).await;
            }
            Some(_) => {}
            None => logging::emit(instance, Event::HoldsExpiryFailed),
        }
        let resumed = resume_holds(store, at, instance);
        tasks.run(Task::SuspendedHolds, at, resumed).await;
        let renewed = auto_renew(store, at, instance);
        tasks.run(Task::AutoRenewals, at, renewed).await;
        queue_notices((&tasks, store), at, (policy.as_ref(), phone), instance).await;
        tasks
            .run(Task::UnusedImages, at, forget_images(store, instance))
            .await;
        match &policy {
            Some(policy) if policy.settles_claims_by_itself() => {
                let settled = settle_claims(store, at, instance);
                tasks.run(Task::ReturnClaims, at, settled).await;
            }
            Some(_) => {}
            None => logging::emit(instance, Event::ReturnClaims(None)),
        }
        let closed = close_accounts(store, at, policy_published, instance);
        tasks.run(Task::AccountClosing, at, closed).await;
        let waiting = retention.waiting.map(|waiting| waiting.category);
        let moved = crate::age_run::run(store, at, waiting, instance);
        match &policy {
            Some(policy) if policy.category_change_by_age().value => {
                tasks.run(Task::AgeMoves, at, moved).await;
            }
            Some(_) => {}
            // The run reads the choice again, and says so when it cannot.
            None => drop(moved.await),
        }
        let retained = retain(store, at.date(), retention, instance);
        tasks.run(Task::Retention, at, retained).await;
        if let Some(settings) = overdue {
            let lost = long_overdue(store, at, settings, instance);
            tasks.run(Task::LongOverdue, at, lost).await;
        }
        tokio::select! {
            () = tokio::time::sleep(EVERY) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
    }
}
