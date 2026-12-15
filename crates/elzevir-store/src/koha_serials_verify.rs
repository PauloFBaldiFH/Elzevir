// SPDX-License-Identifier: GPL-3.0-or-later
//! The serials the Elzevir holds under Koha's numbers, read for `elzevir verify-koha`
//! (docs/specs/migration/koha-verification.md, items 20 to 22).

use std::collections::BTreeMap;

use elzevir_app::koha_verify::{FoundFrequency, FoundPattern, FoundSubscription};
use elzevir_app::serials::PatternId;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::serial::frequency::{FactoryFrequency, FrequencyRule};
use elzevir_domain::serial::numbering::FactoryPattern;
use rusqlite::types::Type;
use rusqlite::{Connection, params};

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
