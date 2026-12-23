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
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_store::ElzevirStore;
use jiff::tz::TimeZone;

use crate::logging::{self, Event};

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
async fn forget_images(store: &Arc<ElzevirStore>, instance: &str) {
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
    match done {
        Ok(Ok(Ok(WriteOutput::Content(ContentOutput::Forgotten(removed))))) => {
            // A run that removes nothing is the usual case and stays out of the log.
            if removed > 0 {
                logging::emit(
                    instance,
                    Event::ImagesForgotten {
                        removed: count(removed),
                    },
                );
            }
        }
        _ => logging::emit(instance, Event::ImagesForgetFailed),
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
) {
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
    match done {
        Ok(Ok(Ok(WriteOutput::Patrons(PatronOutput::RetentionApplied(applied))))) => {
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
        }
        _ => logging::emit(instance, Event::RetentionFailed),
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
) {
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
}

/// Gives up the Items whose claim reached the library's term, each by its own command so
/// that every History tells it, and erases the settled claims past the days they are kept
/// (docs/specs/circulation/return-claims.md, items 12 and 16).
async fn settle_claims(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) {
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
}

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// Renews the loans marked for automatic renewal, once a day, before the notices as in
/// Koha's `cron.daily`; the base and the notices are the store's policy.
async fn auto_renew(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) {
    let event = match submit(store, CirculationCommand::AutoRenew { at: at.clone() }).await {
        Some(CirculationOutput::AutoRenewed { renewed, refused }) => Event::AutoRenewed {
            renewed: count(renewed),
            refused: count(refused),
        },
        _ => Event::AutoRenewFailed,
    };
    logging::emit(instance, event);
}

/// Queues the overdue notices, the notices before and on the due date, those of the
/// enrolments about to end and the reminders of holds waiting, each once a day; `phone` says whether the library has a channel
/// to phones.
async fn queue_notices(store: &Arc<ElzevirStore>, at: &jiff::Zoned, phone: bool, instance: &str) {
    let event = match submit(
        store,
        CirculationCommand::QueueOverdueNotices { at: at.clone() },
    )
    .await
    {
        Some(CirculationOutput::OverdueNoticesQueued { queued }) => Event::OverdueNoticesQueued {
            queued: count(queued),
        },
        _ => Event::OverdueNoticesFailed,
    };
    logging::emit(instance, event);
    let event = match submit(
        store,
        CirculationCommand::QueueDueNotices { at: at.clone() },
    )
    .await
    {
        Some(CirculationOutput::DueNoticesQueued { queued }) => Event::DueNoticesQueued {
            queued: count(queued),
        },
        _ => Event::DueNoticesFailed,
    };
    logging::emit(instance, event);
    let run = CirculationCommand::QueueExpiryNotices {
        at: at.clone(),
        phone,
    };
    let event = match submit(store, run).await {
        Some(CirculationOutput::ExpiryNoticesQueued { queued }) => Event::ExpiryNoticesQueued {
            queued: count(queued),
        },
        _ => Event::ExpiryNoticesFailed,
    };
    logging::emit(instance, event);
    let run = CirculationCommand::QueueHoldReminders { at: at.clone() };
    let done = match submit(store, run).await {
        Some(CirculationOutput::HoldRemindersQueued { queued, dropped }) => {
            Some((count(queued), count(dropped)))
        }
        _ => None,
    };
    logging::emit(instance, Event::HoldReminders { done });
}

/// Cancels the holds past their last day to pick up, when the library chose it; the choice
/// is read at each run (docs/specs/operations/policy-choices.md, item 31).
async fn expire_holds(store: &Arc<ElzevirStore>, at: &jiff::Zoned, instance: &str) {
    let settings = Arc::clone(store);
    let policy = tokio::task::spawn_blocking(move || settings.policy_in_force()).await;
    let event = match policy {
        Ok(Ok(policy)) if !policy.expire_waiting_holds().value => return,
        Ok(Ok(_)) => {
            match submit(store, CirculationCommand::ExpireHolds { at: at.clone() }).await {
                Some(CirculationOutput::HoldsExpired { cancelled }) => Event::HoldsExpired {
                    cancelled: count(cancelled),
                },
                _ => Event::HoldsExpiryFailed,
            }
        }
        Ok(Err(_)) | Err(_) => Event::HoldsExpiryFailed,
    };
    logging::emit(instance, event);
}

/// Runs the overdue fines, resumes the suspended holds whose day came and queues the overdue
/// notices, closes the accounts whose days to change one's mind are over, applies the
/// retention periods, and then the expired holds, when the library
/// chose it, and the long overdue Items, when they are configured, now and then every hour,
/// until `shutdown` turns true.
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    (time_zone, phone): (TimeZone, bool),
    (long_overdue, retention): (Option<LongOverdueSettings>, Retention),
    policy_published: bool,
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        let at = jiff::Timestamp::now().to_zoned(time_zone.clone());
        let event = match submit(
            &store,
            CirculationCommand::ChargeOverdues { at: at.clone() },
        )
        .await
        {
            Some(CirculationOutput::OverduesCharged(charged)) => Event::OverdueFinesCharged {
                overdue: count(charged.overdue),
                charged: count(charged.charged),
            },
            _ => Event::OverdueFinesFailed,
        };
        logging::emit(&instance, event);
        expire_holds(&store, &at, &instance).await;
        // Always on, as Koha's cron job: only a hold suspended until a day has a day to come.
        let event = match submit(
            &store,
            CirculationCommand::ResumeSuspendedHolds { at: at.clone() },
        )
        .await
        {
            Some(CirculationOutput::SuspendedHoldsResumed { resumed }) => {
                Event::SuspendedHoldsResumed {
                    resumed: count(resumed),
                }
            }
            _ => Event::SuspendedHoldsFailed,
        };
        logging::emit(&instance, event);
        auto_renew(&store, &at, &instance).await;
        queue_notices(&store, &at, phone, &instance).await;
        forget_images(&store, &instance).await;
        settle_claims(&store, &at, &instance).await;
        close_accounts(&store, &at, policy_published, &instance).await;
        retain(&store, at.date(), retention, &instance).await;
        if let Some(settings) = long_overdue {
            let event = match submit(&store, CirculationCommand::MarkLongOverdue { at, settings })
                .await
            {
                Some(CirculationOutput::LongOverdueMarked(marked)) => Event::LongOverdueMarked {
                    lost: count(marked.lost),
                    charged: count(marked.charged),
                },
                _ => Event::LongOverdueFailed,
            };
            logging::emit(&instance, event);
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
