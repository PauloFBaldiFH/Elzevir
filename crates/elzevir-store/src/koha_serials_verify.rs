// SPDX-License-Identifier: GPL-3.0-or-later
//! The serials the Elzevir holds under Koha's numbers, read for `elzevir verify-koha`
//! (docs/specs/migration/koha-verification.md, items 20 to 22).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::koha_verify::{
    FoundFrequency, FoundHistory, FoundIssue, FoundPattern, FoundSubscription,
};
use elzevir_app::serials::PatternId;
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule};
use elzevir_domain::serial::numbering::FactoryPattern;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

use crate::koha_migration::Keyed;
use crate::koha_vendors::VENDOR_KEY;
use crate::places::Coded;

/// `koha_keys.kind` of a frequency, a pattern and a subscription (migrations 127 and 141).
const FREQUENCY_KEY: i64 = 9;
const PATTERN_KEY: i64 = 10;
const SUBSCRIPTION_KEY: i64 = 12;

/// Koha numbers of `kind` and the Elzevir rows they name.
fn keyed(connection: &Connection, kind: i64) -> rusqlite::Result<Vec<(String, i64)>> {
    connection
        .prepare_cached("SELECT koha_key, local_id FROM koha_keys WHERE kind = ?1")?
        .query_map([kind], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

/// The frequencies under Koha numbers whose row is still there (item 20).
pub(crate) fn koha_frequencies(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, FoundFrequency>> {
    let mut statement = connection.prepare_cached(
        "SELECT factory, unit, issues_per_unit, units_per_issue
         FROM serial_frequencies WHERE id = ?1",
    )?;
    let mut found = BTreeMap::new();
    for (key, id) in keyed(connection, FREQUENCY_KEY)? {
        let mut rows = statement.query([id])?;
        let Some(row) = rows.next()? else { continue };
        let factory: Option<String> = row.get(0)?;
        let unit: Option<String> = row.get(1)?;
        let rule = FrequencyRule::from_koha(unit.as_deref(), row.get(2)?, row.get(3)?)
            .map_err(|_| rusqlite::Error::InvalidColumnType(1, "unit".to_owned(), Type::Text))?;
        found.insert(
            key,
            FoundFrequency {
                id,
                factory: factory.as_deref().and_then(FactoryFrequency::from_key),
                rule,
            },
        );
    }
    Ok(found)
}

/// The numbering patterns under Koha numbers whose row is still there (item 21).
pub(crate) fn koha_patterns(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, FoundPattern>> {
    let mut found = BTreeMap::new();
    for (key, id) in keyed(connection, PATTERN_KEY)? {
        let Some(pattern) = crate::serial_settings::numbering_pattern(connection, PatternId(id))?
        else {
            continue;
        };
        let factory: Option<String> = connection.query_row(
            "SELECT factory FROM serial_patterns WHERE id = ?1",
            [id],
            |row| row.get(0),
        )?;
        found.insert(
            key,
            FoundPattern {
                id,
                factory: factory.as_deref().and_then(FactoryPattern::from_key),
                pattern,
            },
        );
    }
    Ok(found)
}

/// The subscriptions under Koha numbers, with their record, branch and vendor as Koha's
/// numbers and codes (item 22).
pub(crate) fn koha_subscriptions(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, FoundSubscription>> {
    let mut found = BTreeMap::new();
    for (key, id) in keyed(connection, SUBSCRIPTION_KEY)? {
        let Some(subscription) =
            crate::subscription_reads::read_subscription(connection, SubscriptionId(id))?
        else {
            continue;
        };
        let draft = &subscription.draft;
        let biblionumbers = connection
            .prepare_cached(
                "SELECT DISTINCT external_id FROM import_identities
                 WHERE instance_id = ?1 AND entity = 'instance' AND system = 'koha.biblionumber'
                 ORDER BY external_id",
            )?
            .query_map([draft.instance.0], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let branch = connection
            .prepare_cached("SELECT code FROM koha_codes WHERE kind = ?1 AND local_id = ?2")?
            .query_map(params![Coded::Branch as i64, draft.branch.0], |row| {
                row.get(0)
            })?
            .next()
            .transpose()?;
        let vendor = match draft.vendor {
            Some(vendor) => connection
                .prepare_cached("SELECT koha_key FROM koha_keys WHERE kind = ?1 AND local_id = ?2")?
                .query_map(params![VENDOR_KEY, vendor.0], |row| row.get(0))?
                .next()
                .transpose()?,
            None => None,
        };
        found.insert(
            key,
            FoundSubscription {
                biblionumbers,
                branch,
                frequency: draft.frequency.0,
                pattern: draft.pattern.0,
                vendor,
                terms: draft.terms.clone(),
                in_unit: i64::from(subscription.in_unit.get()),
                closed: subscription.closed,
                renewed_on: subscription.renewed_on,
            },
        );
    }
    Ok(found)
}

/// `koha_keys.kind` of an issue (migration 165).
const ISSUE_KEY: i64 = 19;

fn day(text: Option<String>, column: usize) -> rusqlite::Result<Option<Date>> {
    text.map(|text| {
        text.parse()
            .map_err(|_| rusqlite::Error::InvalidColumnType(column, "date".to_owned(), Type::Text))
    })
    .transpose()
}

/// The issues under Koha numbers, with their subscription's Koha number and their Items'
/// `itemnumber`s (items 23 and 24).
pub(crate) fn koha_issues(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, FoundIssue>> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key,
                (SELECT koha_key FROM koha_keys WHERE kind = ?2 AND local_id = i.subscription_id
                 ORDER BY koha_key LIMIT 1),
                i.status, i.number, i.planned, i.published, i.claims, i.claimed_on, i.id
         FROM koha_keys k JOIN serial_issues i ON i.id = k.local_id WHERE k.kind = ?1",
    )?;
    let mut items = connection.prepare(
        "SELECT coalesce((SELECT external_id FROM item_origins
                          WHERE item_id = s.item_id AND system = 'koha.itemnumber'
                          ORDER BY external_id LIMIT 1), '#' || s.item_id)
         FROM serial_items s WHERE s.issue_id = ?1 ORDER BY 1",
    )?;
    let mut found = BTreeMap::new();
    let mut rows = statement.query(params![ISSUE_KEY, SUBSCRIPTION_KEY])?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(8)?;
        found.insert(
            row.get(0)?,
            FoundIssue {
                subscription: row.get(1)?,
                state: row.get(2)?,
                number: row.get(3)?,
                planned: day(row.get(4)?, 4)?,
                published: day(row.get(5)?, 5)?,
                claims: row.get(6)?,
                claimed_on: day(row.get(7)?, 7)?,
                items: items
                    .query_map([id], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?,
            },
        );
    }
    Ok(found)
}

/// The histories of the subscriptions under Koha numbers (item 25).
pub(crate) fn koha_histories(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, FoundHistory>> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, h.received, h.missing, h.start_date, h.end_date, h.staff_note,
                h.public_note
         FROM koha_keys k JOIN subscription_history h ON h.subscription_id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let mut found = BTreeMap::new();
    let mut rows = statement.query([SUBSCRIPTION_KEY])?;
    while let Some(row) = rows.next()? {
        found.insert(
            row.get(0)?,
            FoundHistory {
                received: row.get(1)?,
                missing: row.get(2)?,
                start: day(row.get(3)?, 3)?,
                end: day(row.get(4)?, 4)?,
                staff_note: row.get(5)?,
                public_note: row.get(6)?,
            },
        );
    }
    Ok(found)
}

/// The patrons asking for new issues of each subscription under a Koha number: their
/// `borrowernumber`, or `#` and the Elzevir id (item 26).
pub(crate) fn koha_alerts(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, BTreeSet<String>>> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key,
                coalesce((SELECT koha_key FROM koha_keys WHERE kind = ?2 AND local_id = a.patron_id
                          ORDER BY koha_key LIMIT 1), '#' || a.patron_id)
         FROM koha_keys k JOIN serial_alerts a ON a.subscription_id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut rows = statement.query(params![SUBSCRIPTION_KEY, Keyed::Patron as i64])?;
    while let Some(row) = rows.next()? {
        found.entry(row.get(0)?).or_default().insert(row.get(1)?);
    }
    Ok(found)
}

/// The patrons of each routing list in order, under the subscription's Koha number: their
/// `borrowernumber`, or `#` and the Elzevir id (item 29).
pub(crate) fn koha_routing_lists(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, Vec<String>>> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key,
                coalesce((SELECT koha_key FROM koha_keys WHERE kind = ?2 AND local_id = r.patron_id
                          ORDER BY koha_key LIMIT 1), '#' || r.patron_id)
         FROM koha_keys k JOIN routing_list_patrons r ON r.subscription_id = k.local_id
         WHERE k.kind = ?1
         ORDER BY k.koha_key, r.position",
    )?;
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut rows = statement.query(params![SUBSCRIPTION_KEY, Keyed::Patron as i64])?;
    while let Some(row) = rows.next()? {
        found.entry(row.get(0)?).or_default().push(row.get(1)?);
    }
    Ok(found)
}

/// The permissions of each staff account, by login (item 27).
pub(crate) fn staff_permissions(
    connection: &Connection,
) -> rusqlite::Result<BTreeMap<String, BTreeSet<Permission>>> {
    let mut statement = connection.prepare(
        "SELECT a.login, p.permission
         FROM staff_accounts a LEFT JOIN staff_permissions p ON p.staff_id = a.id",
    )?;
    let mut found: BTreeMap<String, BTreeSet<Permission>> = BTreeMap::new();
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let held = found.entry(row.get(0)?).or_default();
        // A name this version does not know grants nothing here, as at login.
        if let Some(permission) = row
            .get::<_, Option<String>>(1)?
            .as_deref()
            .and_then(Permission::from_name)
        {
            held.insert(permission);
        }
    }
    Ok(found)
}
