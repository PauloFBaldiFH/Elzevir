// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing, closing and reopening subscriptions on SQLite
//! (docs/specs/serials/renewal-and-expiry.md, items 6 to 13).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::purchase_suggestions::{NewSuggestion, SuggestionFields, SuggestionId};
use elzevir_app::subscriptions::{
    Subscription, SubscriptionId, SubscriptionOutput, SubscriptionRefusal,
};
use elzevir_app::suggestion_cost::SuggestionCost;
use elzevir_domain::serial::renewal::{RenewalForm, RenewalRefusal};
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::catalog::record_changed;
use crate::subscription_reads::{frequency_rule, read_subscription};
use crate::subscriptions::{length_columns, reindex};
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: SubscriptionRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Subscriptions(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Subscription `id` as the person read it: refused when unknown or changed since.
pub(crate) fn as_read(
    connection: &Connection,
    id: SubscriptionId,
    row_version: i64,
) -> Result<Subscription, Failed> {
    let subscription = read_subscription(connection, id)
        .map_err(storage)?
        .ok_or_else(|| refused(SubscriptionRefusal::Unknown))?;
    if subscription.row_version == row_version {
        Ok(subscription)
    } else {
        Err(refused(SubscriptionRefusal::Stale))
    }
}

/// Gives subscription `id` a new version, which the command returns.
fn next_version(connection: &Connection, id: SubscriptionId) -> Result<i64, Failed> {
    connection
        .query_row(
            "UPDATE subscriptions SET row_version = row_version + 1 WHERE id = ?1
             RETURNING row_version",
            [id.0],
            |row| row.get(0),
        )
        .map_err(storage)
}

/// The subscription changed: its index document and its record's OPAC page are made
/// again, and it gets a new version.
pub(crate) fn changed(
    tx: &WriteTx<'_>,
    subscription: &Subscription,
) -> Result<SubscriptionOutput, Failed> {
    reindex(tx, subscription.id)?;
    record_changed(tx, subscription.draft.instance)?;
    let row_version = next_version(tx.connection(), subscription.id)?;
    Ok(SubscriptionOutput::Saved {
        id: subscription.id,
        row_version,
    })
}

/// `ReNewSubscription` (items 7 and 8): a new start, length and end date, and the day of
/// the renewal; the first issue's date, the expected issue, the counters and the history
/// stay as they were. Returns the suggestion it added too.
///
/// Koha: `C4::Serials::ReNewSubscription`
pub(crate) fn renew(
    tx: &WriteTx<'_>,
    id: SubscriptionId,
    row_version: i64,
    form: &RenewalForm,
    today: Date,
    suggestion: Option<&SuggestionFields>,
) -> Result<(SubscriptionOutput, Option<SuggestionId>), Failed> {
    let connection = tx.connection();
    let subscription = as_read(connection, id, row_version)?;
    if subscription.closed {
        return Err(refused(SubscriptionRefusal::Closed));
    }
    // The subscription's foreign key keeps its frequency.
    let (rule, _) = frequency_rule(connection, subscription.draft.frequency)
        .map_err(storage)?
        .ok_or_else(|| storage(rusqlite::Error::QueryReturnedNoRows))?;
    let schedule = subscription.draft.terms.schedule(rule);
    let renewal = form
        .clone()
        .checked(&schedule, subscription.in_unit)
        .map_err(|refusals| {
            // `checked` refuses with at least one reason; the form lists them all itself.
            let first = refusals.first().copied().unwrap_or(RenewalRefusal::NoStart);
            refused(SubscriptionRefusal::Renewal(first))
        })?;
    let (length_unit, length) = length_columns(renewal.length);
    let end = renewal.end.map(|end| end.to_string());
    connection
        .execute(
            "UPDATE subscriptions SET start_date = ?2, length_unit = ?3, length = ?4,
                 typed_end = ?5, end_date = ?5
             WHERE id = ?1",
            params![id.0, renewal.start.to_string(), length_unit, length, end],
        )
        .map_err(storage)?;
    connection
        .execute(
            "INSERT INTO subscription_renewals (subscription_id, renewed_on) VALUES (?1, ?2)
             ON CONFLICT (subscription_id) DO UPDATE SET renewed_on = excluded.renewed_on",
            params![id.0, today.to_string()],
        )
        .map_err(storage)?;
    let suggested = suggestion
        .map(|fields| suggest(tx, &subscription, fields, today))
        .transpose()?;
    Ok((changed(tx, &subscription)?, suggested))
}

/// Adds the renewal's purchase suggestion for the library itself, from the subscribed
/// Instance (item 10).
fn suggest(
    tx: &WriteTx<'_>,
    subscription: &Subscription,
    fields: &SuggestionFields,
    today: Date,
) -> Result<SuggestionId, Failed> {
    let new = NewSuggestion {
        patron: None,
        fields: fields.clone(),
        instance: Some(subscription.draft.instance),
        today,
        limits: None,
        cost: SuggestionCost::default(),
    };
    crate::purchase_suggestions::add_for_renewal(tx.connection(), tx.actor(), &new).map_err(
        |failed| match failed {
            CommandFailed::Rejected(WriteRefusal::PurchaseSuggestions(refusal)) => {
                refused(SubscriptionRefusal::Suggestion(refusal))
            }
            other => other,
        },
    )
}

/// `CloseSubscription` (item 12): the subscription closes and its expected issue, if any,
/// stops.
///
/// Koha: `C4::Serials::CloseSubscription`
pub(crate) fn close(
    tx: &WriteTx<'_>,
    id: SubscriptionId,
    row_version: i64,
) -> Result<SubscriptionOutput, Failed> {
    let connection = tx.connection();
    let subscription = as_read(connection, id, row_version)?;
    connection
        .execute(
            "UPDATE serial_issues SET status = 'stopped', row_version = row_version + 1
             WHERE subscription_id = ?1 AND status = 'expected'",
            [id.0],
        )
        .map_err(storage)?;
    connection
        .execute("UPDATE subscriptions SET closed = 1 WHERE id = ?1", [id.0])
        .map_err(storage)?;
    changed(tx, &subscription)
}

/// `ReopenSubscription` (item 13): the subscription opens again and, when it has no
/// expected issue, its latest stopped issue (by planned date, then by number) is expected
/// again. Koha turns every stopped issue back; Elzevir keeps one expected issue.
///
/// Koha: `C4::Serials::ReopenSubscription`
pub(crate) fn reopen(
    tx: &WriteTx<'_>,
    id: SubscriptionId,
    row_version: i64,
) -> Result<SubscriptionOutput, Failed> {
    let connection = tx.connection();
    let subscription = as_read(connection, id, row_version)?;
    connection
        .execute(
            "UPDATE serial_issues SET status = 'expected', row_version = row_version + 1
             WHERE id = (SELECT id FROM serial_issues
                         WHERE subscription_id = ?1 AND status = 'stopped'
                         ORDER BY planned DESC NULLS LAST, id DESC LIMIT 1)
               AND NOT EXISTS (SELECT 1 FROM serial_issues
                               WHERE subscription_id = ?1 AND status = 'expected')",
            [id.0],
        )
        .map_err(storage)?;
    connection
        .execute("UPDATE subscriptions SET closed = 0 WHERE id = ?1", [id.0])
        .map_err(storage)?;
    changed(tx, &subscription)
}
