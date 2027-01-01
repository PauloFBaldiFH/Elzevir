// SPDX-License-Identifier: GPL-3.0-or-later
//! What the tasks of overdue fines, overdue notices, long overdue Items and expired holds do
//! while the server is up (docs/specs/circulation/account.md, docs/specs/circulation/notices.md,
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

use elzevir_app::bookings::{BookingCommand, BookingOutput};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::circulation_settings::CirculationSettingsStore as _;
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::content_images::unused_before;
use elzevir_app::contents::{ContentCommand, ContentOutput};
use elzevir_app::patrons::{
    PatronCommand, PatronOutput, Retention, RetentionApplied, WaitingPatrons,
};
use elzevir_app::return_claims::ReturnClaimCommand;
use elzevir_app::self_registration::SelfRegistrations as _;
use elzevir_app::tasks::{Task, TaskEnd, Unread};
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_store::ElzevirStore;

use crate::logging::{self, Event};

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
pub(crate) async fn forget_images(store: &Arc<ElzevirStore>, instance: &str) -> TaskEnd {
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
pub(crate) async fn retain(
    store: &Arc<ElzevirStore>,
    today: jiff::civil::Date,
    (mut retention, waiting): (Retention, Option<PatronCategoryId>),
    instance: &str,
) -> TaskEnd {
    let store = Arc::clone(store);
    let done = tokio::task::spawn_blocking(move || {
        // Read at each run, so the library's choice holds without a restart
        // (docs/specs/opac/patron-account.md, item 45). While it cannot be read nobody is
        // removed, and tomorrow's run does it.
        let days = store.policies_in_force().map_or(0, |policies| {
            policies.opac.self_registration_waiting_days().value
        });
        let marked = if days > 0 {
            store.waiting_category()
        } else {
            Ok(None)
        };
        retention.waiting = marked
            .ok()
            .and_then(|marked| marked.or(waiting))
            .filter(|_| days > 0)
            .map(|category| WaitingPatrons { category, days });
        in_steps(&store, today, retention)
    })
    .await;
    if let Ok(Some(applied)) = done {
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
                    report_results: count(applied.report_results),
                },
            );
        }
        let handled = applied.history
            + applied.log_lines
            + applied.anonymized
            + applied.waiting
            + applied.suggestions
            + applied.donors
            + applied.report_results;
        TaskEnd::done(count(handled)).leaving(count(applied.kept))
    } else {
        logging::emit(instance, Event::RetentionFailed);
        TaskEnd::FAILED
    }
}

/// Applies the retention of the day, one command after the other while patrons are left, so
/// that the desk writes between two of them; `None` when one fails, and the next round goes
/// on from there.
fn in_steps(
    store: &ElzevirStore,
    today: jiff::civil::Date,
    retention: Retention,
) -> Option<RetentionApplied> {
    let mut whole = RetentionApplied::default();
    loop {
        let command = PatronCommand::ApplyRetention { today, retention };
        let done = store.submit(WriteCommand::Patrons(command)).ok()?.wait();
        let Ok(WriteOutput::Patrons(PatronOutput::RetentionApplied(step))) = done else {
            return None;
        };
        whole = RetentionApplied {
            ran: whole.ran || step.ran,
            more: step.more,
            history: whole.history + step.history,
            log_lines: whole.log_lines + step.log_lines,
            anonymized: whole.anonymized + step.anonymized,
            // Those who stay are counted again by each step.
            kept: step.kept,
            waiting: whole.waiting + step.waiting,
            suggestions: whole.suggestions + step.suggestions,
            donors: whole.donors + step.donors,
            report_results: whole.report_results + step.report_results,
        };
        if !step.more {
            return Some(whole);
        }
    }
}

/// Closes the accounts of the patrons whose days to change their mind are over, one command
/// each so that every patron's History tells it
/// (docs/specs/opac/privacy-policy-consent.md, items 14 to 18).
pub(crate) async fn close_accounts(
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

/// Ends the bookings nobody collected and gives another copy to those whose Item cannot be there
/// (docs/specs/circulation/bookings.md, items 5 and 9).
pub(crate) async fn close_bookings(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let command = BookingCommand::Close { at: at.clone() };
    let done = match submit(store, CirculationCommand::Booking(command)).await {
        Some(CirculationOutput::Booking(BookingOutput::Closed { ended, moved })) => {
            Some((count(ended.len()), count(moved.len())))
        }
        _ => None,
    };
    logging::emit(instance, Event::BookingsClosed(done));
    done.map_or(TaskEnd::FAILED, |(ended, moved)| {
        TaskEnd::done(ended + moved)
    })
}

/// Gives up the Items whose claim reached the library's term, each by its own command so
/// that every History tells it, and erases the settled claims past the days they are kept
/// (docs/specs/circulation/return-claims.md, items 12 and 16).
pub(crate) async fn settle_claims(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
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

/// Logs each record `task` could not read, by its number; how many
/// (docs/specs/operations/tasks.md, item 6a).
fn left(instance: &str, task: Task, unread: &[Unread]) -> u64 {
    for record in unread {
        logging::emit(
            instance,
            Event::TaskRecordUnread {
                task,
                record: *record,
            },
        );
    }
    count(unread.len())
}

/// Charges the fines of the overdue loans.
pub(crate) async fn charge(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) -> TaskEnd {
    let run = CirculationCommand::ChargeOverdues { at: at.clone() };
    let (done, unread) = match submit(store, run).await {
        Some(CirculationOutput::OverduesCharged(charged)) => (
            (
                Event::OverdueFinesCharged {
                    overdue: count(charged.overdue),
                    charged: count(charged.charged),
                },
                Some(charged.charged),
            ),
            charged.unread,
        ),
        _ => ((Event::OverdueFinesFailed, None), Vec::new()),
    };
    told(instance, done).leaving(left(instance, Task::Fines, &unread))
}

/// Resumes the suspended holds whose day came. Always on, as Koha's cron job: only a hold
/// suspended until a day has a day to come.
pub(crate) async fn resume_holds(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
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

/// Brings the requests for any edition to the editions their Works have now
/// (docs/specs/circulation/any-edition.md, item 10).
pub(crate) async fn follow_requests(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::FollowRequests { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::RequestsFollowed { joined, left }) => (
            Event::HoldRequestsFollowed(Some((count(joined), count(left)))),
            Some(joined + left),
        ),
        _ => (Event::HoldRequestsFollowed(None), None),
    };
    told(instance, done)
}

/// Renews the loans marked for automatic renewal, before the notices as in Koha's
/// `cron.daily`; the base and the notices are the store's policy.
pub(crate) async fn auto_renew(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::AutoRenew { at: at.clone() };
    let (done, refused, unread) = match submit(store, run).await {
        Some(CirculationOutput::AutoRenewed {
            renewed,
            refused,
            unread,
        }) => (
            (
                Event::AutoRenewed {
                    renewed: count(renewed),
                    refused: count(refused),
                },
                Some(renewed),
            ),
            refused,
            unread,
        ),
        _ => ((Event::AutoRenewFailed, None), 0, Vec::new()),
    };
    let unread = left(instance, Task::AutoRenewals, &unread);
    told(instance, done).leaving(count(refused) + unread)
}

/// Queues the overdue notices.
pub(crate) async fn overdue_notices(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::QueueOverdueNotices { at: at.clone() };
    let (done, unread) = match submit(store, run).await {
        Some(CirculationOutput::OverdueNoticesQueued { queued, unread }) => {
            let event = Event::OverdueNoticesQueued {
                queued: count(queued),
            };
            ((event, Some(queued)), unread)
        }
        _ => ((Event::OverdueNoticesFailed, None), Vec::new()),
    };
    told(instance, done).leaving(left(instance, Task::OverdueNotices, &unread))
}

/// Queues the notices before and on the due date.
pub(crate) async fn due_notices(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::QueueDueNotices { at: at.clone() };
    let (done, unread) = match submit(store, run).await {
        Some(CirculationOutput::DueNoticesQueued { queued, unread }) => {
            let event = Event::DueNoticesQueued {
                queued: count(queued),
            };
            ((event, Some(queued)), unread)
        }
        _ => ((Event::DueNoticesFailed, None), Vec::new()),
    };
    told(instance, done).leaving(left(instance, Task::DueNotices, &unread))
}

/// Queues the notices of the enrolments about to end; `phone` says whether the library has a
/// channel to phones.
pub(crate) async fn expiry_notices(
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
pub(crate) async fn hold_reminders(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::QueueHoldReminders { at: at.clone() };
    let (done, queued, unread) = match submit(store, run).await {
        Some(CirculationOutput::HoldRemindersQueued {
            queued,
            dropped,
            unread,
        }) => (Some((count(queued), count(dropped))), Some(queued), unread),
        _ => (None, None, Vec::new()),
    };
    told(instance, (Event::HoldReminders { done }, queued)).leaving(left(
        instance,
        Task::HoldReminders,
        &unread,
    ))
}

/// Cancels the holds past their last day in the queue, and those past their last day to
/// pick up when the library chose it; the choice is read at each run
/// (docs/specs/circulation/holds.md, item 18).
pub(crate) async fn expire_holds(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::ExpireHolds { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::HoldsExpired {
            cancelled,
            passed_on,
            ..
        }) => (
            Event::HoldsExpired {
                cancelled: count(cancelled),
                passed_on: count(passed_on.len()),
            },
            Some(cancelled),
        ),
        _ => (Event::HoldsExpiryFailed, None),
    };
    told(instance, done)
}

/// Marks the long overdue Items as lost.
pub(crate) async fn long_overdue(
    store: &Arc<ElzevirStore>,
    at: &jiff::Zoned,
    settings: LongOverdueSettings,
    instance: &str,
) -> TaskEnd {
    let run = CirculationCommand::MarkLongOverdue {
        at: at.clone(),
        settings,
    };
    let (done, unread) = match submit(store, run).await {
        Some(CirculationOutput::LongOverdueMarked(marked)) => (
            (
                Event::LongOverdueMarked {
                    lost: count(marked.lost),
                    charged: count(marked.charged),
                },
                Some(marked.lost),
            ),
            marked.unread,
        ),
        _ => ((Event::LongOverdueFailed, None), Vec::new()),
    };
    told(instance, done).leaving(left(instance, Task::LongOverdue, &unread))
}
