// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading serial subscriptions back from SQLite (docs/specs/serials/subscriptions.md,
//! items 13 to 19).

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;

use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::subscription_search::{SubscriptionDocument, SubscriptionSource};
use elzevir_app::subscriptions::{
    ExpectedIssueRow, HistorySettings, InstanceHeading, Subscription, SubscriptionDraft,
    SubscriptionId, SubscriptionLanguage, SubscriptionLine, SubscriptionsError,
};
use elzevir_app::vendors::VendorId;
use elzevir_domain::catalog::{
    BranchId, CollectionId, IdentifierKind, InstanceId, PolicyId, SublocationId,
};
use elzevir_domain::serial::frequency::{Count, FrequencyRule};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::ElzevirStore;

const COLUMNS: &str = "SELECT id, instance_id, branch_id, sublocation_id, collection_id,
         call_number, adds_items, frequency_id, pattern_id, language, value_x, value_y,
         value_z, inner_x, inner_y, inner_z, in_unit, first_issue, skip_numbers, start_date,
         length_unit, length, typed_end, end_date, grace_days, note, staff_note, closed,
         row_version,
         (SELECT renewed_on FROM subscription_renewals
          WHERE subscription_renewals.subscription_id = subscriptions.id)
     FROM subscriptions";

fn invalid(column: usize) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(column, "subscriptions".to_owned(), Type::Text)
}

/// The frequency's rule and state (`active` or `retired`), if it exists.
pub(crate) fn frequency_rule(
    connection: &Connection,
    frequency: FrequencyId,
) -> rusqlite::Result<Option<(FrequencyRule, String)>> {
    connection
        .query_row(
            "SELECT unit, issues_per_unit, units_per_issue, state
             FROM serial_frequencies WHERE id = ?1",
            [frequency.0],
            |row| {
                let unit: Option<String> = row.get(0)?;
                let rule = FrequencyRule::from_koha(unit.as_deref(), row.get(1)?, row.get(2)?)
                    .map_err(|_| {
                        rusqlite::Error::InvalidColumnType(
                            0,
                            "serial_frequencies".to_owned(),
                            Type::Text,
                        )
                    })?;
                Ok((rule, row.get(3)?))
            },
        )
        .optional()
}

pub(crate) fn date(row: &Row<'_>, column: usize) -> rusqlite::Result<Date> {
    row.get::<_, String>(column)?
        .parse()
        .map_err(|_| invalid(column))
}

fn optional_date(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<Date>> {
    row.get::<_, Option<String>>(column)?
        .map(|text| text.parse().map_err(|_| invalid(column)))
        .transpose()
}

fn count(row: &Row<'_>, column: usize) -> rusqlite::Result<Count> {
    Count::new(row.get(column)?).ok_or_else(|| invalid(column))
}

fn length(row: &Row<'_>) -> rusqlite::Result<Option<Length>> {
    let unit: Option<String> = row.get(20)?;
    let Some(unit) = unit else { return Ok(None) };
    let count = row
        .get::<_, Option<u16>>(21)?
        .and_then(NonZeroU16::new)
        .ok_or_else(|| invalid(21))?;
    match unit.as_str() {
        "issues" => Ok(Some(Length::Issues(count))),
        "weeks" => Ok(Some(Length::Weeks(count))),
        "months" => Ok(Some(Length::Months(count))),
        _ => Err(invalid(20)),
    }
}

/// The subscription of a row read with [`COLUMNS`], without its irregular positions and
/// expected issue.
fn subscription(row: &Row<'_>) -> rusqlite::Result<Subscription> {
    let language = row
        .get::<_, Option<String>>(9)?
        .map(|tag| SubscriptionLanguage::from_tag(&tag).ok_or_else(|| invalid(9)))
        .transpose()?;
    let terms = Terms {
        first_issue: date(row, 17)?,
        start: date(row, 19)?,
        length: length(row)?,
        typed_end: optional_date(row, 22)?,
        grace_days: row.get(24)?,
        irregular: BTreeSet::new(),
        skip_numbers: row.get(18)?,
        values: [row.get(10)?, row.get(11)?, row.get(12)?],
        inner: [row.get(13)?, row.get(14)?, row.get(15)?],
        call_number: row.get(5)?,
        note: row.get(25)?,
        staff_note: row.get(26)?,
    };
    Ok(Subscription {
        id: SubscriptionId(row.get(0)?),
        draft: SubscriptionDraft {
            instance: InstanceId(row.get(1)?),
            branch: BranchId(row.get(2)?),
            sublocation: row.get::<_, Option<i64>>(3)?.map(SublocationId),
            collection: row.get::<_, Option<i64>>(4)?.map(CollectionId),
            adds_items: row.get(6)?,
            item_policy: None,
            previous_policy: None,
            vendor: None,
            frequency: FrequencyId(row.get(7)?),
            pattern: PatternId(row.get(8)?),
            language,
            terms,
            history: HistorySettings::default(),
        },
        in_unit: count(row, 16)?,
        end_date: optional_date(row, 23)?,
        closed: row.get(27)?,
        renewed_on: optional_date(row, 29)?,
        expected: None,
        row_version: row.get(28)?,
    })
}

/// Adds the irregular positions and the expected issue to `subscription`.
fn complete(connection: &Connection, subscription: &mut Subscription) -> rusqlite::Result<()> {
    let id = subscription.id.0;
    let mut positions = connection
        .prepare_cached("SELECT position FROM subscription_irregular WHERE subscription_id = ?1")?;
    subscription.draft.terms.irregular = positions
        .query_map([id], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    subscription.expected = connection
        .query_row(
            "SELECT planned, in_unit, value_x, value_y, value_z FROM serial_issues
             WHERE subscription_id = ?1 AND status = 'expected'",
            [id],
            |row| {
                Ok(ExpectedIssueRow {
                    planned: optional_date(row, 0)?,
                    in_unit: count(row, 1)?,
                    values: [row.get(2)?, row.get(3)?, row.get(4)?],
                })
            },
        )
        .optional()?;
    if let Some((new_items, previous)) = connection
        .query_row(
            "SELECT new_items, previous_issues FROM subscription_policies
             WHERE subscription_id = ?1",
            [id],
            |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .optional()?
    {
        subscription.draft.item_policy = new_items.map(PolicyId);
        subscription.draft.previous_policy = previous.map(PolicyId);
    }
    subscription.draft.history =
        crate::subscription_history::read_settings(connection, subscription.id)?;
    subscription.draft.vendor = connection
        .query_row(
            "SELECT vendor_id FROM subscription_vendors WHERE subscription_id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()?
        .map(VendorId);
    Ok(())
}

/// Subscription `id`, if it exists.
pub(crate) fn read_subscription(
    connection: &Connection,
    id: SubscriptionId,
) -> rusqlite::Result<Option<Subscription>> {
    let mut statement = connection.prepare_cached(&format!("{COLUMNS} WHERE id = ?1"))?;
    let Some(mut found) = statement.query_row([id.0], subscription).optional()? else {
        return Ok(None);
    };
    complete(connection, &mut found)?;
    Ok(Some(found))
}

/// The subscriptions of `instance`, oldest first.
pub(crate) fn read_subscriptions_of(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Vec<Subscription>> {
    let mut statement =
        connection.prepare_cached(&format!("{COLUMNS} WHERE instance_id = ?1 ORDER BY id"))?;
    let mut found = statement
        .query_map([instance.0], subscription)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for one in &mut found {
        complete(connection, one)?;
    }
    Ok(found)
}

/// How many subscriptions each of `instances` has; those with none are left out.
pub(crate) fn read_subscription_counts(
    connection: &Connection,
    instances: &[InstanceId],
) -> rusqlite::Result<BTreeMap<InstanceId, usize>> {
    let mut statement =
        connection.prepare_cached("SELECT count(*) FROM subscriptions WHERE instance_id = ?1")?;
    let mut counts = BTreeMap::new();
    for &instance in instances {
        let count: i64 = statement.query_row([instance.0], |row| row.get(0))?;
        if let Ok(count @ 1..) = usize::try_from(count) {
            counts.insert(instance, count);
        }
    }
    Ok(counts)
}

/// The index document of subscription `id`, if it exists (item 20.2).
fn document(
    connection: &Connection,
    id: SubscriptionId,
) -> rusqlite::Result<Option<SubscriptionDocument>> {
    let mut statement = connection.prepare_cached(
        "SELECT s.id, s.instance_id, i.title, s.call_number, s.branch_id, s.closed, s.end_date,
                v.vendor_id
         FROM subscriptions s JOIN instances i ON i.id = s.instance_id
         LEFT JOIN subscription_vendors v ON v.subscription_id = s.id
         WHERE s.id = ?1",
    )?;
    let Some(mut found) = statement
        .query_row([id.0], |row| {
            Ok(SubscriptionDocument {
                id: SubscriptionId(row.get(0)?),
                instance: InstanceId(row.get(1)?),
                title: row.get(2)?,
                title_key: String::new(),
                issns: Vec::new(),
                call_number: row.get(3)?,
                branch: BranchId(row.get(4)?),
                vendor: row.get::<_, Option<i64>>(7)?.map(VendorId),
                closed: row.get(5)?,
                end_date: optional_date(row, 6)?,
            })
        })
        .optional()?
    else {
        return Ok(None);
    };
    found.issns = issns_of(connection, found.instance)?;
    found.title_key = crate::title_order::instance_key(connection, found.instance)?;
    Ok(Some(found))
}

/// The ISSNs of `instance`, as written, in their order.
pub(crate) fn issns_of(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Vec<String>> {
    let mut issns = connection.prepare_cached(
        "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2
         ORDER BY position",
    )?;
    issns
        .query_map(
            params![instance.0, i64::from(IdentifierKind::Issn.code())],
            |row| row.get(0),
        )?
        .collect()
}

/// The title and ISSNs of `instance`, `None` when it does not exist (item 23).
pub(crate) fn read_heading(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<Option<InstanceHeading>> {
    let title: Option<String> = connection
        .prepare_cached("SELECT title FROM instances WHERE id = ?1")?
        .query_row([instance.0], |row| row.get(0))
        .optional()?;
    let Some(title) = title else {
        return Ok(None);
    };
    Ok(Some(InstanceHeading {
        title,
        issns: issns_of(connection, instance)?,
    }))
}

/// The documents of `subscriptions` and of the subscriptions of `instances`, by
/// subscription.
fn documents(
    connection: &Connection,
    subscriptions: &[SubscriptionId],
    instances: &[InstanceId],
) -> rusqlite::Result<Vec<SubscriptionDocument>> {
    let mut ids: BTreeSet<SubscriptionId> = subscriptions.iter().copied().collect();
    let mut of_instance =
        connection.prepare_cached("SELECT id FROM subscriptions WHERE instance_id = ?1")?;
    for instance in instances {
        for id in of_instance.query_map([instance.0], |row| row.get(0).map(SubscriptionId))? {
            ids.insert(id?);
        }
    }
    let mut found = Vec::with_capacity(ids.len());
    for id in ids {
        if let Some(one) = document(connection, id)? {
            found.push(one);
        }
    }
    Ok(found)
}

impl SubscriptionSource for ElzevirStore {
    fn documents(
        &self,
        subscriptions: &[SubscriptionId],
        instances: &[InstanceId],
    ) -> Result<Vec<SubscriptionDocument>, SubscriptionsError> {
        self.readers()
            .read(|connection| documents(connection, subscriptions, instances))
            .map_err(|error: rusqlite::Error| SubscriptionsError::Unavailable(error.to_string()))
    }
}

/// The list lines of `ids`, in that order, without those that no longer exist.
pub(crate) fn read_lines(
    connection: &Connection,
    ids: &[SubscriptionId],
) -> rusqlite::Result<Vec<SubscriptionLine>> {
    let mut found = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(subscription) = read_subscription(connection, *id)? else {
            continue;
        };
        let Some(document) = document(connection, *id)? else {
            continue;
        };
        found.push(SubscriptionLine {
            subscription,
            title: document.title,
            issns: document.issns,
        });
    }
    Ok(found)
}
