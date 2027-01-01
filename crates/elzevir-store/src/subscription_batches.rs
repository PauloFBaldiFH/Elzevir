// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing or renewing many subscriptions at once and undoing it, on SQLite
//! (docs/specs/serials/subscription-batches.md; evolution roadmap item W3-21).

use std::collections::BTreeMap;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::patron_batches::{BATCH_PAGE, BatchId};
use elzevir_app::purchase_suggestions::{SuggestionFields, SuggestionId};
use elzevir_app::subscription_batches::{
    BatchDecision, BatchRowState, ChangedSubscription, DueBatch, HeldBySubscription, KeptChange,
    MAX_SUBSCRIPTIONS, NewSubscriptionBatch, PickedSubscription, Plan, SubscriptionBatchDone,
    SubscriptionBatchPage, SubscriptionBatchRow, SubscriptionBatches, SubscriptionChange,
    SubscriptionTerm, decided,
};
use elzevir_app::subscriptions::{
    Subscription, SubscriptionId, SubscriptionOutput, SubscriptionRefusal, SubscriptionsError,
};
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::renewal::RenewalForm;
use jiff::Timestamp;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;

use crate::subscription_reads::{frequency_rule, read_lines, read_subscription};
use crate::subscription_renewal::{as_read, changed, renew};
use crate::subscriptions::{check_place, check_vendor, length_columns, unavailable, write_vendor};
use crate::{CommandFailed, ElzevirStore, StoreError, WriteTx};

pub(crate) type Failed = CommandFailed<WriteRefusal>;

/// The states of a row of `subscription_batch_rows`.
const CHANGED: i64 = 0;
const GIVEN_BACK: i64 = 1;
const LEFT: i64 = 2;

pub(crate) fn refused(refusal: SubscriptionRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Subscriptions(refusal))
}

pub(crate) fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

pub(crate) fn json(value: &impl serde::Serialize) -> Result<String, Failed> {
    serde_json::to_string(value).map_err(|error| StoreError::Serialize(error.to_string()).into())
}

pub(crate) fn stored<T: DeserializeOwned>(row: &Row<'_>, column: usize) -> rusqlite::Result<T> {
    serde_json::from_str(&row.get::<_, String>(column)?).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

/// Writes a batch: each subscription shown takes the change, keeps its value or is left
/// alone, by the function the preview asked (items 6 to 9). One that changed since it was
/// shown refuses them all.
pub(crate) fn change(
    tx: &WriteTx<'_>,
    new: &NewSubscriptionBatch,
) -> Result<SubscriptionOutput, Failed> {
    let connection = tx.connection();
    if new.picked.is_empty() || new.picked.len() > MAX_SUBSCRIPTIONS {
        return Err(refused(SubscriptionRefusal::BatchSize));
    }
    check_change(connection, new.change)?;
    connection
        .execute(
            "INSERT INTO operation_batches (domain, change, author_id, started_at, asked)
             VALUES ('subscriptions', ?1, ?2, ?3, ?4)",
            params![
                json(&new.change)?,
                tx.actor(),
                new.at.as_second(),
                i64::try_from(new.picked.len()).unwrap_or(i64::MAX)
            ],
        )
        .map_err(storage)?;
    let batch = BatchId(connection.last_insert_rowid());
    let mut written = Vec::with_capacity(new.picked.len());
    for picked in &new.picked {
        if change_one(tx, batch, new, picked)? {
            written.push(picked.id);
        }
    }
    if written.is_empty() {
        return Err(refused(SubscriptionRefusal::BatchChangesNothing));
    }
    connection
        .execute(
            "UPDATE operation_batches SET changed = ?2, finished_at = started_at WHERE id = ?1",
            params![batch.0, i64::try_from(written.len()).unwrap_or(i64::MAX)],
        )
        .map_err(storage)?;
    Ok(SubscriptionOutput::Batch(SubscriptionBatchDone {
        batch,
        left: new.picked.len() - written.len(),
        changed: written,
    }))
}

/// Refuses a change to a vendor or a place that does not exist (edge cases 4 and 5).
pub(crate) fn check_change(
    connection: &Connection,
    change: SubscriptionChange,
) -> Result<(), Failed> {
    match change {
        SubscriptionChange::Renew => Ok(()),
        SubscriptionChange::Vendor(vendor) => check_vendor(connection, Some(vendor), None),
        SubscriptionChange::Place(place) => check_place(connection, place),
    }
}

/// The rule of the frequency of `subscription`, whose foreign key keeps it.
pub(crate) fn rule_of(
    connection: &Connection,
    subscription: &Subscription,
) -> Result<FrequencyRule, Failed> {
    frequency_rule(connection, subscription.draft.frequency)
        .map_err(storage)?
        .map(|(rule, _)| rule)
        .ok_or_else(|| storage(rusqlite::Error::QueryReturnedNoRows))
}

/// Whether the change was written into one subscription, with its values before and after.
fn change_one(
    tx: &WriteTx<'_>,
    batch: BatchId,
    new: &NewSubscriptionBatch,
    picked: &PickedSubscription,
) -> Result<bool, Failed> {
    let connection = tx.connection();
    let subscription = as_read(connection, picked.id, picked.row_version)?;
    let rule = rule_of(connection, &subscription)?;
    let BatchDecision::Changes(after, form) = decided(new.change, &subscription, rule, new.today)
    else {
        return Ok(false);
    };
    write_one(
        tx,
        batch,
        (new.change, new.today),
        &subscription,
        (after, form),
        picked.suggestion.as_ref(),
    )?;
    Ok(true)
}

/// Writes the change into one subscription and keeps its values before and after.
pub(crate) fn write_one(
    tx: &WriteTx<'_>,
    batch: BatchId,
    (change, today): (SubscriptionChange, Date),
    subscription: &Subscription,
    (after, form): (HeldBySubscription, Option<RenewalForm>),
    suggestion: Option<&SuggestionFields>,
) -> Result<(), Failed> {
    let connection = tx.connection();
    let id = subscription.id;
    let suggestion = if let Some(form) = form {
        renew(tx, id, subscription.row_version, &form, today, suggestion)?.1
    } else {
        write(connection, id, after)?;
        changed(tx, subscription)?;
        None
    };
    let before = json(&change.held_by(subscription))?;
    let after = json(&after)?;
    connection
        .prepare_cached(
            "INSERT INTO subscription_batch_rows
                 (batch_id, subscription_id, before, after, suggestion_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .and_then(|mut insert| {
            insert.execute(params![
                batch.0,
                id.0,
                before,
                after,
                suggestion.map(|id| id.0),
            ])
        })
        .map_err(storage)?;
    Ok(())
}

/// Writes what a subscription holds of a change.
fn write(
    connection: &Connection,
    id: SubscriptionId,
    held: HeldBySubscription,
) -> Result<(), Failed> {
    match held {
        HeldBySubscription::Vendor(vendor) => write_vendor(connection, id.0, vendor),
        HeldBySubscription::Place(place) => connection
            .execute(
                "UPDATE subscriptions SET branch_id = ?2, sublocation_id = ?3,
                     collection_id = ?4 WHERE id = ?1",
                params![
                    id.0,
                    place.branch.0,
                    place.sublocation.map(|place| place.0),
                    place.collection.map(|collection| collection.0)
                ],
            )
            .map(drop)
            .map_err(storage),
        HeldBySubscription::Term(term) => write_term(connection, id, term).map_err(storage),
    }
}

/// Writes the dates a renewal changes, with the day of the last one.
fn write_term(
    connection: &Connection,
    id: SubscriptionId,
    term: SubscriptionTerm,
) -> rusqlite::Result<()> {
    let (length_unit, length) = length_columns(term.length);
    connection.execute(
        "UPDATE subscriptions SET start_date = ?2, length_unit = ?3, length = ?4,
             typed_end = ?5, end_date = ?6 WHERE id = ?1",
        params![
            id.0,
            term.start.to_string(),
            length_unit,
            length,
            term.typed_end.map(|end| end.to_string()),
            term.end_date.map(|end| end.to_string())
        ],
    )?;
    if let Some(day) = term.renewed_on {
        connection.execute(
            "INSERT INTO subscription_renewals (subscription_id, renewed_on) VALUES (?1, ?2)
             ON CONFLICT (subscription_id) DO UPDATE SET renewed_on = excluded.renewed_on",
            params![id.0, day.to_string()],
        )?;
    } else {
        connection.execute(
            "DELETE FROM subscription_renewals WHERE subscription_id = ?1",
            [id.0],
        )?;
    }
    Ok(())
}

/// A row of a batch still to undo.
struct ToUndo {
    id: SubscriptionId,
    before: HeldBySubscription,
    after: HeldBySubscription,
    suggestion: Option<SuggestionId>,
}

/// Gives each subscription of a batch back what it had, unless its value is another one
/// since or no longer exists (items 13 to 15).
pub(crate) fn undo(
    tx: &WriteTx<'_>,
    batch: BatchId,
    renewal: bool,
    at: Timestamp,
) -> Result<SubscriptionOutput, Failed> {
    let connection = tx.connection();
    // One that still waits is called off, and not undone.
    let found: Option<(bool, SubscriptionChange)> = connection
        .query_row(
            "SELECT undone_at IS NOT NULL, change FROM operation_batches
             WHERE id = ?1 AND domain = 'subscriptions' AND finished_at IS NOT NULL",
            [batch.0],
            |row| Ok((row.get(0)?, stored::<KeptChange>(row, 1)?.change())),
        )
        .optional()
        .map_err(storage)?;
    let change = match found {
        Some((false, change)) if change.renews() == renewal => change,
        Some((true, change)) if change.renews() == renewal => {
            return Err(refused(SubscriptionRefusal::BatchUndone));
        }
        // The permission asked is of the kind the command says, so it must be the batch's.
        Some(_) | None => return Err(refused(SubscriptionRefusal::UnknownBatch)),
    };
    let mut given_back = Vec::new();
    let rows = rows_to_undo(connection, batch).map_err(storage)?;
    let touched = rows.len();
    for row in rows {
        let given = give_back(tx, change, &row)?;
        connection
            .execute(
                "UPDATE subscription_batch_rows SET state = ?3
                 WHERE batch_id = ?1 AND subscription_id = ?2",
                params![batch.0, row.id.0, if given { GIVEN_BACK } else { LEFT }],
            )
            .map_err(storage)?;
        if given {
            given_back.push(row.id);
        }
    }
    connection
        .execute(
            "UPDATE operation_batches SET undone_at = ?2, undone_by = ?3 WHERE id = ?1",
            params![batch.0, at.as_second(), tx.actor()],
        )
        .map_err(storage)?;
    Ok(SubscriptionOutput::Batch(SubscriptionBatchDone {
        batch,
        left: touched - given_back.len(),
        changed: given_back,
    }))
}

fn rows_to_undo(connection: &Connection, batch: BatchId) -> rusqlite::Result<Vec<ToUndo>> {
    connection
        .prepare(
            "SELECT subscription_id, before, after, suggestion_id FROM subscription_batch_rows
             WHERE batch_id = ?1 AND state = 0 ORDER BY subscription_id",
        )?
        .query_map([batch.0], |row| {
            Ok(ToUndo {
                id: SubscriptionId(row.get(0)?),
                before: stored(row, 1)?,
                after: stored(row, 2)?,
                suggestion: row.get::<_, Option<i64>>(3)?.map(SuggestionId),
            })
        })?
        .collect()
}

/// Whether one subscription took back the value it had before the batch.
fn give_back(tx: &WriteTx<'_>, change: SubscriptionChange, row: &ToUndo) -> Result<bool, Failed> {
    let connection = tx.connection();
    let Some(subscription) = read_subscription(connection, row.id).map_err(storage)? else {
        return Ok(false);
    };
    if change.held_by(&subscription) != row.after || !still_there(connection, row.before)? {
        return Ok(false);
    }
    write(connection, row.id, row.before)?;
    if let Some(suggestion) = row.suggestion {
        crate::purchase_suggestions::drop_pending(connection, suggestion).map_err(storage)?;
    }
    changed(tx, &subscription)?;
    Ok(true)
}

/// Whether what a subscription had before still exists (item 14). An inactive vendor does.
fn still_there(connection: &Connection, before: HeldBySubscription) -> Result<bool, Failed> {
    let checked = match before {
        HeldBySubscription::Term(_) => return Ok(true),
        HeldBySubscription::Vendor(vendor) => check_vendor(connection, vendor, vendor),
        HeldBySubscription::Place(place) => check_place(connection, place),
    };
    match checked {
        Ok(()) => Ok(true),
        Err(CommandFailed::Rejected(_)) => Ok(false),
        Err(failed) => Err(failed),
    }
}

/// A batch with the logins it names; the callers add the rest of `WHERE` and the order.
const BATCHES: &str = "SELECT b.id, b.change, a.login, b.started_at, b.changed, b.undone_at,
            u.login, b.finished_at IS NULL AND b.undone_at IS NULL
     FROM operation_batches b
     LEFT JOIN staff_accounts a ON a.id = b.author_id
     LEFT JOIN staff_accounts u ON u.id = b.undone_by
     WHERE b.domain = 'subscriptions'";

fn moment(column: usize, seconds: i64) -> rusqlite::Result<Timestamp> {
    Timestamp::from_second(seconds).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Integer, Box::new(error))
    })
}

fn batch_row(row: &Row<'_>) -> rusqlite::Result<SubscriptionBatchRow> {
    let undone: Option<i64> = row.get(5)?;
    let kept: KeptChange = stored(row, 1)?;
    Ok(SubscriptionBatchRow {
        id: BatchId(row.get(0)?),
        change: kept.change(),
        plan: match kept {
            KeptChange::Planned(plan) => Some(plan),
            KeptChange::AtOnce(_) => None,
        },
        waits: row.get(7)?,
        author: row.get(2)?,
        at: moment(3, row.get(3)?)?,
        changed: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
        undone: undone
            .map(|seconds| Ok::<_, rusqlite::Error>((moment(5, seconds)?, row.get(6)?)))
            .transpose()?,
    })
}

fn one_batch(
    connection: &Connection,
    id: BatchId,
) -> rusqlite::Result<Option<SubscriptionBatchPage>> {
    let Some(batch) = connection
        .query_row(&format!("{BATCHES} AND b.id = ?1"), [id.0], batch_row)
        .optional()?
    else {
        return Ok(None);
    };
    let kept: Vec<(SubscriptionId, HeldBySubscription, HeldBySubscription, i64)> = connection
        .prepare_cached(
            "SELECT subscription_id, before, after, state FROM subscription_batch_rows
             WHERE batch_id = ?1 ORDER BY subscription_id",
        )?
        .query_map([id.0], |row| {
            Ok((
                SubscriptionId(row.get(0)?),
                stored(row, 1)?,
                stored(row, 2)?,
                row.get(3)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let ids: Vec<SubscriptionId> = kept.iter().map(|(id, ..)| *id).collect();
    // The foreign key keeps every subscription of a row, so the two lists go together.
    let lines = read_lines(connection, &ids)?;
    let mut rows: Vec<ChangedSubscription> = kept
        .into_iter()
        .zip(lines)
        .map(|((id, before, after, state), line)| ChangedSubscription {
            id,
            before,
            after,
            state: state_of(state, batch.change, &line.subscription, after),
            title: line.title,
        })
        .collect();
    rows.sort_by_cached_key(|row| (elzevir_domain::names::plain(&row.title), row.id));
    let titles = match &batch.plan {
        Some(plan) => titles(connection, plan)?,
        None => BTreeMap::new(),
    };
    Ok(Some(SubscriptionBatchPage {
        batch,
        rows,
        titles,
    }))
}

/// The titles of the subscriptions a plan names. One deleted since has none.
fn titles(
    connection: &Connection,
    plan: &Plan,
) -> rusqlite::Result<BTreeMap<SubscriptionId, String>> {
    let mut exists = connection.prepare_cached("SELECT 1 FROM subscriptions WHERE id = ?1")?;
    let mut ids = Vec::new();
    let named = plan.waiting.iter().map(|one| one.id);
    for id in named.chain(plan.left.iter().map(|(id, _)| *id)) {
        if exists.exists([id.0])? {
            ids.push(id);
        }
    }
    let lines = read_lines(connection, &ids)?;
    Ok(lines
        .into_iter()
        .map(|line| (line.subscription.id, line.title))
        .collect())
}

fn state_of(
    state: i64,
    change: SubscriptionChange,
    subscription: &Subscription,
    after: HeldBySubscription,
) -> BatchRowState {
    let now = change.held_by(subscription);
    match state {
        GIVEN_BACK => BatchRowState::GivenBack,
        CHANGED if now == after => BatchRowState::Changed,
        _ => BatchRowState::ChangedSince(now),
    }
}

impl SubscriptionBatches for ElzevirStore {
    fn subscription_batches(
        &self,
        page: usize,
    ) -> Result<(Vec<SubscriptionBatchRow>, usize), SubscriptionsError> {
        let skipped = page.saturating_sub(1).saturating_mul(BATCH_PAGE);
        let limits = [BATCH_PAGE, skipped].map(|n| i64::try_from(n).unwrap_or(i64::MAX));
        self.readers()
            .read(|c| {
                let rows = c
                    .prepare_cached(&format!("{BATCHES} ORDER BY b.id DESC LIMIT ?1 OFFSET ?2"))?
                    .query_map(limits, batch_row)?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let total: i64 = c.query_row(
                    "SELECT count(*) FROM operation_batches WHERE domain = 'subscriptions'",
                    [],
                    |row| row.get(0),
                )?;
                Ok::<_, rusqlite::Error>((rows, usize::try_from(total).unwrap_or(0)))
            })
            .map_err(|error| unavailable(&error))
    }

    fn subscription_batch(
        &self,
        id: BatchId,
    ) -> Result<Option<SubscriptionBatchPage>, SubscriptionsError> {
        self.readers()
            .read(|c| one_batch(c, id))
            .map_err(|error| unavailable(&error))
    }

    fn due_batches(&self, today: Date) -> Result<Vec<DueBatch>, SubscriptionsError> {
        self.readers()
            .read(|c| crate::subscription_plans::due(c, today))
            .map_err(|error| unavailable(&error))
    }
}
