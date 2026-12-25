// SPDX-License-Identifier: GPL-3.0-or-later
//! The batches of subscriptions left for a day to come, on SQLite
//! (docs/specs/serials/subscription-batches.md, items 16 to 20; item W4-15). A batch that waits
//! is a row of the register with no end; what it will change is in its `change`.

use elzevir_app::patron_batches::BatchId;
use elzevir_app::staff::StaffId;
use elzevir_app::subscription_batches::{
    BatchDecision, DueBatch, LeftOut, MAX_SUBSCRIPTIONS, NewSubscriptionBatch, Plan, Stopped,
    SubscriptionBatchDone, SubscriptionChange, WaitingSubscription, can_wait_for, decided,
};
use elzevir_app::subscriptions::{SubscriptionId, SubscriptionOutput, SubscriptionRefusal};
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::WriteTx;
use crate::subscription_batches::{
    Failed, check_change, json, refused, rule_of, storage, stored, write_one,
};
use crate::subscription_reads::read_subscription;
use crate::subscription_renewal::as_read;

fn number(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// Leaves a batch for the day `on`: the subscriptions it would change now, each with what it
/// holds. One that changed since it was shown refuses them all, as for a batch made at once.
pub(crate) fn plan(
    tx: &WriteTx<'_>,
    new: &NewSubscriptionBatch,
    on: Date,
) -> Result<SubscriptionOutput, Failed> {
    let connection = tx.connection();
    if new.picked.is_empty() || new.picked.len() > MAX_SUBSCRIPTIONS {
        return Err(refused(SubscriptionRefusal::BatchSize));
    }
    if !can_wait_for(on, new.today) {
        return Err(refused(SubscriptionRefusal::BatchDay));
    }
    check_change(connection, new.change)?;
    let mut waiting = Vec::with_capacity(new.picked.len());
    for picked in &new.picked {
        let subscription = as_read(connection, picked.id, picked.row_version)?;
        let rule = rule_of(connection, &subscription)?;
        if let BatchDecision::Changes(..) = decided(new.change, &subscription, rule, new.today) {
            waiting.push(WaitingSubscription {
                id: picked.id,
                before: new.change.held_by(&subscription),
                suggestion: picked.suggestion.clone(),
            });
        }
    }
    if waiting.is_empty() {
        return Err(refused(SubscriptionRefusal::BatchChangesNothing));
    }
    let left = new.picked.len() - waiting.len();
    let plan = Plan {
        on,
        change: new.change,
        waiting,
        left: Vec::new(),
        stopped: None,
    };
    connection
        .execute(
            "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
             VALUES ('subscriptions', ?1, ?2, ?3, ?4)",
            params![
                json(&plan)?,
                tx.actor(),
                new.at.as_second(),
                number(plan.waiting.len())
            ],
        )
        .map_err(storage)?;
    Ok(done(
        BatchId(connection.last_insert_rowid()),
        Vec::new(),
        left,
    ))
}

const fn done(batch: BatchId, changed: Vec<SubscriptionId>, left: usize) -> SubscriptionOutput {
    SubscriptionOutput::Batch(SubscriptionBatchDone {
        batch,
        changed,
        left,
    })
}

/// The plan of a batch that still waits.
fn waiting(connection: &Connection, batch: BatchId) -> Result<Plan, Failed> {
    let found: Option<(bool, Option<Plan>)> = connection
        .query_row(
            "SELECT finished_at IS NULL AND undone_at IS NULL, change FROM operation_batches
             WHERE id = ?1 AND domain = 'subscriptions'",
            [batch.0],
            |row| {
                let waits: bool = row.get(0)?;
                Ok((waits, if waits { Some(stored(row, 1)?) } else { None }))
            },
        )
        .optional()
        .map_err(storage)?;
    match found {
        Some((true, Some(plan))) => Ok(plan),
        Some(_) => Err(refused(SubscriptionRefusal::BatchNotWaiting)),
        None => Err(refused(SubscriptionRefusal::UnknownBatch)),
    }
}

/// The plan of a batch that still waits, when it is of the kind the command says, which is the
/// kind whose permission was asked.
fn waiting_of(connection: &Connection, batch: BatchId, renewal: bool) -> Result<Plan, Failed> {
    let plan = waiting(connection, batch)?;
    if plan.change.renews() == renewal {
        Ok(plan)
    } else {
        Err(refused(SubscriptionRefusal::UnknownBatch))
    }
}

/// Calls off a batch that waits (item 17). It stays in the register, undone before it was made.
pub(crate) fn call_off(
    tx: &WriteTx<'_>,
    batch: BatchId,
    renewal: bool,
    at: Timestamp,
) -> Result<SubscriptionOutput, Failed> {
    let plan = waiting_of(tx.connection(), batch, renewal)?;
    tx.connection()
        .execute(
            "UPDATE operation_batches SET undone_at = max(?2, started_at), undone_by = ?3
             WHERE id = ?1",
            params![batch.0, at.as_second(), tx.actor()],
        )
        .map_err(storage)?;
    Ok(done(batch, Vec::new(), plan.waiting.len()))
}

/// Closes a batch whose day came, with what came of it.
fn close(
    connection: &Connection,
    batch: BatchId,
    plan: &Plan,
    (changed, at): (usize, Timestamp),
) -> Result<(), Failed> {
    connection
        .execute(
            "UPDATE operation_batches SET change = ?2, changed = ?3,
                 finished_at = max(?4, started_at) WHERE id = ?1",
            params![batch.0, json(plan)?, number(changed), at.as_second()],
        )
        .map(drop)
        .map_err(storage)
}

/// Makes a batch whose day came. A subscription that no longer holds what it held, or cannot
/// take the change any more, leaves the batch with the reason; the others change (item 18).
pub(crate) fn make(
    tx: &WriteTx<'_>,
    batch: BatchId,
    renewal: bool,
    (today, at): (Date, Timestamp),
) -> Result<SubscriptionOutput, Failed> {
    let connection = tx.connection();
    let mut plan = waiting_of(connection, batch, renewal)?;
    if plan.on > today {
        return Err(refused(SubscriptionRefusal::BatchDay));
    }
    check_change(connection, plan.change)?;
    let mut changed = Vec::with_capacity(plan.waiting.len());
    for one in std::mem::take(&mut plan.waiting) {
        match make_one(tx, batch, (plan.change, today), &one)? {
            None => changed.push(one.id),
            Some(why) => plan.left.push((one.id, why)),
        }
    }
    close(connection, batch, &plan, (changed.len(), at))?;
    Ok(done(batch, changed, plan.left.len()))
}

/// Changes one subscription on the day, or says why it leaves the batch.
fn make_one(
    tx: &WriteTx<'_>,
    batch: BatchId,
    (change, today): (SubscriptionChange, Date),
    one: &WaitingSubscription,
) -> Result<Option<LeftOut>, Failed> {
    let connection = tx.connection();
    let Some(subscription) = read_subscription(connection, one.id).map_err(storage)? else {
        return Ok(Some(LeftOut::Gone));
    };
    let rule = rule_of(connection, &subscription)?;
    match decided(change, &subscription, rule, today) {
        BatchDecision::LeftAlone(why) => Ok(Some(LeftOut::Refused(why))),
        _ if change.held_by(&subscription) != one.before => Ok(Some(LeftOut::Changed)),
        BatchDecision::AlreadyRight => Ok(Some(LeftOut::Changed)),
        BatchDecision::Changes(after, form) => {
            let suggestion = one.suggestion.as_ref();
            write_one(
                tx,
                batch,
                (change, today),
                &subscription,
                (after, form),
                suggestion,
            )?;
            Ok(None)
        }
    }
}

/// Closes a batch whose day came and that cannot be made (item 19).
pub(crate) fn stop(
    tx: &WriteTx<'_>,
    batch: BatchId,
    why: Stopped,
    at: Timestamp,
) -> Result<SubscriptionOutput, Failed> {
    let mut plan = waiting(tx.connection(), batch)?;
    let left = std::mem::take(&mut plan.waiting).len();
    plan.stopped = Some(why);
    close(tx.connection(), batch, &plan, (0, at))?;
    Ok(done(batch, Vec::new(), left))
}

/// The batches whose day is `today` or before it.
pub(crate) fn due(connection: &Connection, today: Date) -> rusqlite::Result<Vec<DueBatch>> {
    let mut found: Vec<(Date, DueBatch)> = connection
        .prepare_cached(
            "SELECT id, change, author_id FROM operation_batches
             WHERE domain = 'subscriptions' AND finished_at IS NULL AND undone_at IS NULL",
        )?
        .query_map([], |row| {
            let plan: Plan = stored(row, 1)?;
            Ok((
                plan.on,
                DueBatch {
                    batch: BatchId(row.get(0)?),
                    renewal: plan.change.renews(),
                    author: row.get::<_, Option<i64>>(2)?.map(StaffId),
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    found.retain(|(on, _)| *on <= today);
    found.sort_by_key(|(on, due)| (*on, due.batch.0));
    Ok(found.into_iter().map(|(_, due)| due).collect())
}
