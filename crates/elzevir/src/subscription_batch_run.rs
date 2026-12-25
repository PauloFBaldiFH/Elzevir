// SPDX-License-Identifier: GPL-3.0-or-later
//! Makes the batches of subscriptions whose day came
//! (docs/specs/serials/subscription-batches.md, items 18 and 19). Each is made in the name of
//! who left it for the day, so the writer asks again for the permission of the change.

use std::sync::Arc;

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::subscription_batches::{DueBatch, Stopped, SubscriptionBatches};
use elzevir_app::subscriptions::{SubscriptionCommand, SubscriptionOutput, SubscriptionRefusal};
use elzevir_app::tasks::TaskEnd;
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::Zoned;

use crate::logging::{self, Event};

/// What became of one batch: how many subscriptions changed and how many were left.
type Made = Option<(u64, u64)>;

fn count(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The outcome of a command about a batch. The refusal is that of the whole batch.
fn submitted(
    store: &ElzevirStore,
    author: Option<i64>,
    command: SubscriptionCommand,
) -> Result<Made, Stopped> {
    let command = WriteCommand::Subscriptions(command);
    let pending = match author {
        Some(author) => store.submit_as(author, command),
        None => store.submit(command),
    };
    let Ok(pending) = pending else {
        return Ok(None);
    };
    match pending.wait() {
        Ok(WriteOutput::Subscriptions(SubscriptionOutput::Batch(done))) => {
            Ok(Some((count(done.changed.len()), count(done.left))))
        }
        Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(Stopped::NotAllowed),
        // Made or called off between the reading and this moment.
        Err(CommandFailed::Rejected(WriteRefusal::Subscriptions(
            SubscriptionRefusal::BatchNotWaiting,
        ))) => Ok(Some((0, 0))),
        Err(CommandFailed::Rejected(WriteRefusal::Subscriptions(refusal))) => {
            Stopped::of(&refusal).map_or(Ok(None), Err)
        }
        Ok(_) | Err(_) => Ok(None),
    }
}

/// Makes one batch, or closes it with the reason when it cannot be made.
fn make(store: &ElzevirStore, due: DueBatch, at: &Zoned) -> Made {
    let made = due.author.map_or(Err(Stopped::NotAllowed), |author| {
        let command = SubscriptionCommand::MakePlanned {
            batch: due.batch,
            renewal: due.renewal,
            today: at.date(),
            at: at.timestamp(),
        };
        submitted(store, Some(author.0), command)
    });
    made.unwrap_or_else(|why| {
        let command = SubscriptionCommand::StopPlanned {
            batch: due.batch,
            why,
            at: at.timestamp(),
        };
        submitted(store, None, command).unwrap_or(None)
    })
}

/// Makes every batch left for today or for a day the server was off. One that fails leaves the
/// others made, and is tried again the next hour.
pub(crate) async fn run(store: &Arc<ElzevirStore>, at: &Zoned, instance: &str) -> TaskEnd {
    let (writer, now) = (Arc::clone(store), at.clone());
    let all = tokio::task::spawn_blocking(move || {
        let due = writer.due_batches(now.date()).ok()?;
        let made = |due: DueBatch| (due.batch.0, make(&writer, due, &now));
        Some(due.into_iter().map(made).collect::<Vec<_>>())
    })
    .await;
    let Ok(Some(all)) = all else {
        logging::emit(instance, Event::SubscriptionBatchFailed(None));
        return TaskEnd::FAILED;
    };
    let mut end = TaskEnd::done(0);
    for (batch, made) in all {
        if let Some((changed, left)) = made {
            end.handled = end.handled.saturating_add(changed);
            end.left_out = end.left_out.saturating_add(left);
        } else {
            logging::emit(instance, Event::SubscriptionBatchFailed(Some(batch)));
            end.done = false;
        }
    }
    end
}
