// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's serial subscriptions written by the switch (docs/specs/serials/subscriptions.md,
//! items 25 to 27). Koha's `subscriptionid` stays in `koha_keys`, kind 12, never in the
//! rows; Koha's expected issue comes with task 10.3, so a switched subscription has none.
//! Its `alert` requests come with it (docs/specs/serials/history-and-alerts.md, item 30),
//! and so does its routing list (docs/specs/serials/routing-lists.md, item 20).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{KohaAlert, KohaRouting, KohaSubscription};
use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::subscriptions::{
    SubscriptionDraft, SubscriptionId, SubscriptionOutput, SubscriptionRefusal, SwitchMissing,
    UnmappedTypes,
};
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, PolicyId, SublocationId};
use elzevir_domain::patron::PatronId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_vendors::VENDOR_KEY;
use crate::next_id::next_id;
use crate::places::{COLLECTIONS, Coded, SUBLOCATIONS, by_code, place};
use crate::subscriptions::{Kept, check, mark_serial, reindex, write_columns};
use crate::{CommandFailed, StoreError, WriteTx};

/// `koha_keys.kind` of a subscription.
const SUBSCRIPTION_KEY: i64 = 12;
/// `koha_keys.kind` of a frequency (migration 127).
const FREQUENCY_KEY: i64 = 9;
/// `koha_keys.kind` of a numbering pattern (migration 127).
const PATTERN_KEY: i64 = 10;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

fn missing(what: SwitchMissing) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Subscriptions(
        SubscriptionRefusal::NotSwitched(what),
    ))
}

/// The local row a switched Koha number stands for.
fn switched(connection: &Connection, kind: i64, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT local_id FROM koha_keys WHERE kind = ?1 AND koha_key = ?2",
            params![kind, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// The subscription an earlier switch brought, if it is still there.
fn earlier(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT s.id FROM koha_keys k JOIN subscriptions s ON s.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![SUBSCRIPTION_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// The draft of a Koha subscription, its Koha numbers and codes found (item 25.1). A
/// shelving place or collection code the branch does not have yet is added with the code
/// as its provisional name, as the Items' switch does.
fn draft(connection: &Connection, koha: &KohaSubscription) -> Written<SubscriptionDraft> {
    let instance = crate::koha_circulation::instance(connection, koha.biblionumber)?
        .map_err(|_| missing(SwitchMissing::Record))?;
    let branch = match &koha.branch {
        Some(code) => by_code(connection, Coded::Branch, code)?,
        None => None,
    }
    .ok_or_else(|| missing(SwitchMissing::Branch))?;
    let frequency = switched(connection, FREQUENCY_KEY, koha.frequency)?
        .ok_or_else(|| missing(SwitchMissing::Frequency))?;
    let pattern = switched(connection, PATTERN_KEY, koha.pattern)?
        .ok_or_else(|| missing(SwitchMissing::Pattern))?;
    let sublocation = koha
        .location
        .as_deref()
        .map(|code| place(connection, &SUBLOCATIONS, branch, code, None))
        .transpose()?;
    let collection = koha
        .collection
        .as_deref()
        .map(|code| place(connection, &COLLECTIONS, branch, code, None))
        .transpose()?;
    Ok(SubscriptionDraft {
        instance: InstanceId(instance),
        branch: BranchId(branch),
        sublocation: sublocation.map(SublocationId),
        collection: collection.map(CollectionId),
        adds_items: koha.adds_items,
        item_policy: policy(connection, koha.item_type.as_deref())?,
        previous_policy: policy(connection, koha.previous_type.as_deref())?,
        // The vendors come before the subscriptions; one that did not come is reported
        // (docs/specs/acquisitions/vendors.md, item 13).
        vendor: koha
            .vendor
            .map(|vendor| switched(connection, VENDOR_KEY, vendor))
            .transpose()?
            .flatten()
            .map(VendorId),
        frequency: FrequencyId(frequency),
        pattern: PatternId(pattern),
        language: koha.language,
        terms: koha.terms.clone(),
        history: koha.history,
    })
}

/// The circulation policy a Koha item type became, if the switch brought it.
fn policy(connection: &Connection, code: Option<&str>) -> Written<Option<PolicyId>> {
    let Some(code) = code else { return Ok(None) };
    Ok(by_code(connection, Coded::Policy, code)?.map(PolicyId))
}

/// Writes one Koha subscription where the counters stand in Koha, with the `bf:Serial`
/// class on its Work (items 17 and 25). One an earlier switch brought, still there, is
/// left as it is.
pub(crate) fn migrate(
    tx: &WriteTx<'_>,
    koha: &KohaSubscription,
    at: jiff::Timestamp,
) -> Written<SubscriptionOutput> {
    let connection = tx.connection();
    if let Some(id) = earlier(connection, koha.koha_id)? {
        return Ok(SubscriptionOutput::Switched {
            id: SubscriptionId(id),
            again: true,
            unmapped: UnmappedTypes::default(),
            vendor_missing: false,
            alerts: 0,
            alerts_left: Vec::new(),
            routing: 0,
            routing_left: Vec::new(),
        });
    }
    let draft = draft(connection, koha)?;
    // Koha has no retired rows: a frequency or pattern the library retired here before
    // the switch still serves the subscriptions Koha had on it.
    let checked = check(connection, &draft, Some(Kept::all_of(&draft)))?;
    // The row starts with placeholders that `write_columns` replaces at once.
    let id: i64 = connection
        .query_row(
            concat!(
                "INSERT INTO subscriptions (id, instance_id, branch_id, frequency_id, pattern_id,
                 value_x, value_y, value_z, inner_x, inner_y, inner_z, first_issue, start_date,
                 in_unit, closed)
             VALUES (",
                next_id!(subscriptions),
                ", ?1, ?2, ?3, ?4, 0, 0, 0, 0, 0, 0, '', '', ?5, ?6)
             RETURNING id"
            ),
            params![
                draft.instance.0,
                draft.branch.0,
                draft.frequency.0,
                draft.pattern.0,
                koha.in_unit.get(),
                koha.closed,
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    write_columns(connection, id, &draft, checked.end_date)?;
    // Koha's `reneweddate` (renewal-and-expiry.md, item 20).
    if let Some(day) = koha.renewed_on {
        connection
            .execute(
                "INSERT INTO subscription_renewals (subscription_id, renewed_on) VALUES (?1, ?2)",
                params![id, day.to_string()],
            )
            .map_err(storage)?;
    }
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![SUBSCRIPTION_KEY, koha.koha_id.to_string(), id],
        )
        .map_err(storage)?;
    let (alerts, alerts_left) = add_alerts(connection, id, &koha.alerts, at)?;
    let (routing, routing_left) = add_routing(connection, id, &koha.routing)?;
    mark_serial(tx, checked.work)?;
    reindex(tx, SubscriptionId(id))?;
    Ok(SubscriptionOutput::Switched {
        id: SubscriptionId(id),
        again: false,
        unmapped: UnmappedTypes {
            new_items: koha.item_type.is_some() && draft.item_policy.is_none(),
            previous_issues: koha.previous_type.is_some() && draft.previous_policy.is_none(),
        },
        vendor_missing: koha.vendor.is_some() && draft.vendor.is_none(),
        alerts,
        alerts_left,
        routing,
        routing_left,
    })
}

/// Writes Koha's routing list of `subscription` in Koha's order, numbered 1 to N, with its
/// note: how many places were written, and the `routingid`s whose patron did not come or
/// was anonymized (docs/specs/serials/routing-lists.md, item 20).
fn add_routing(
    connection: &Connection,
    subscription: i64,
    routing: &KohaRouting,
) -> Written<(usize, Vec<u64>)> {
    let mut list = Vec::new();
    let mut left = Vec::new();
    for place in &routing.places {
        match crate::koha_circulation::patron(connection, place.borrowernumber)? {
            // Koha keeps a patron once per list; two Koha patrons merged into one
            // Elzevir patron keep the first place.
            Ok(patron) if !list.contains(&PatronId(patron)) => list.push(PatronId(patron)),
            _ => left.push(place.koha_id),
        }
    }
    if !list.is_empty() || routing.note.is_some() {
        crate::routing_lists::write(
            connection,
            SubscriptionId(subscription),
            &list,
            routing.note.as_deref(),
            1,
        )
        .map_err(storage)?;
    }
    Ok((list.len(), left))
}

/// Writes Koha's requests for new issues of `subscription`, made `at` the switch since
/// Koha keeps no date: how many were written, and the `alertid`s whose patron did not
/// come or was anonymized. A second row of the same patron adds nothing (item 30).
fn add_alerts(
    connection: &Connection,
    subscription: i64,
    alerts: &[KohaAlert],
    at: jiff::Timestamp,
) -> Written<(usize, Vec<u64>)> {
    let mut written = 0;
    let mut left = Vec::new();
    for alert in alerts {
        let Ok(patron) = crate::koha_circulation::patron(connection, alert.borrowernumber)? else {
            left.push(alert.koha_id);
            continue;
        };
        written += connection
            .execute(
                "INSERT OR IGNORE INTO serial_alerts (patron_id, subscription_id, asked_at)
                 VALUES (?1, ?2, ?3)",
                params![patron, subscription, at.as_second()],
            )
            .map_err(storage)?;
    }
    Ok((written, left))
}
