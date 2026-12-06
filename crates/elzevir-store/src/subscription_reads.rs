// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading serial subscriptions back from SQLite (docs/specs/serials/subscriptions.md,
//! items 13 to 19).

use std::collections::BTreeSet;
use std::num::NonZeroU16;

use elzevir_app::serials::{FrequencyId, PatternId};
use elzevir_app::subscriptions::{
    ExpectedIssueRow, Subscription, SubscriptionDraft, SubscriptionId, SubscriptionLanguage,
};
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, SublocationId};
use elzevir_domain::serial::frequency::{Count, FrequencyRule};
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::subscription::Terms;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row};

const COLUMNS: &str = "SELECT id, instance_id, branch_id, sublocation_id, collection_id,
         call_number, adds_items, frequency_id, pattern_id, language, value_x, value_y,
         value_z, inner_x, inner_y, inner_z, in_unit, first_issue, skip_numbers, start_date,
         length_unit, length, typed_end, end_date, grace_days, note, staff_note, closed,
         row_version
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

fn date(row: &Row<'_>, column: usize) -> rusqlite::Result<Date> {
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
            frequency: FrequencyId(row.get(7)?),
            pattern: PatternId(row.get(8)?),
            language,
            terms,
        },
        in_unit: count(row, 16)?,
        end_date: optional_date(row, 23)?,
        closed: row.get(27)?,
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
