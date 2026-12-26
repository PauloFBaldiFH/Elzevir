// SPDX-License-Identifier: GPL-3.0-or-later
//! What the courses change about the Items set aside for them, on `SQLite`
//! (docs/specs/circulation/course-reserves.md, section 1; ADR 0039). An Item's row holds its
//! own values, and whoever lends it, renews it or keeps it for a hold asks here for the ones
//! of the day.

use elzevir_domain::catalog::{CollectionId, ItemId, PolicyId, SublocationId};
use elzevir_domain::course_rule::{
    CourseChange, CourseDays, CourseRule, ItemValues, OfferingId, admit, in_force,
};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

fn day(text: &str, column: usize) -> rusqlite::Result<Date> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

/// The days of an offering, from its columns at `column` and the next one.
fn days(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<CourseDays> {
    let first = day(&row.get::<_, String>(column)?, column)?;
    let last = row
        .get::<_, Option<String>>(column + 1)?
        .map(|last| day(&last, column + 1))
        .transpose()?;
    CourseDays::new(first, last).ok_or_else(|| {
        rusqlite::Error::FromSqlConversionFailure(
            column + 1,
            Type::Text,
            "the offering ends before it begins".into(),
        )
    })
}

/// The course rules of the Item, of every period.
pub(crate) fn of_item(
    connection: &Connection,
    ItemId(item): ItemId,
) -> rusqlite::Result<Vec<CourseRule>> {
    connection
        .prepare_cached(
            "SELECT r.offering_id, o.first_day, o.last_day, r.policy_id, r.sublocation_id,
                    r.collection_id
             FROM course_item_rules r JOIN course_offerings o ON o.id = r.offering_id
             WHERE r.item_id = ?1",
        )?
        .query_map([item], |row| {
            Ok(CourseRule {
                offering: OfferingId(row.get(0)?),
                days: days(row, 1)?,
                change: CourseChange {
                    policy: row.get::<_, Option<i64>>(3)?.map(PolicyId),
                    location: row.get::<_, Option<i64>>(4)?.map(SublocationId),
                    collection: row.get::<_, Option<i64>>(5)?.map(CollectionId),
                },
            })
        })?
        .collect()
}

/// The current values of the Item on `today`, given its `own` ones.
pub(crate) fn current_values(
    connection: &Connection,
    item: ItemId,
    own: ItemValues,
    today: Date,
) -> rusqlite::Result<ItemValues> {
    Ok(in_force(own, &of_item(connection, item)?, today))
}

/// The policy the Item is lent by on `today`, given its `own` one.
pub(crate) fn current_policy(
    connection: &Connection,
    item: ItemId,
    own: PolicyId,
    today: Date,
) -> rusqlite::Result<PolicyId> {
    let own = ItemValues {
        policy: own,
        location: None,
        collection: None,
    };
    Ok(current_values(connection, item, own, today)?.policy)
}

/// Sets an Item that left the bin aside for the offering again, unless the offering is gone
/// or another course says otherwise on its days now. Says whether it did.
pub(crate) fn restore(
    connection: &Connection,
    item: ItemId,
    offering: i64,
    change: CourseChange,
) -> rusqlite::Result<bool> {
    let found = connection
        .prepare_cached("SELECT first_day, last_day FROM course_offerings WHERE id = ?1")?
        .query_row([offering], |row| days(row, 0))
        .optional()?;
    let Some(days) = found else {
        return Ok(false);
    };
    let rule = CourseRule {
        offering: OfferingId(offering),
        days,
        change,
    };
    if admit(&rule, &of_item(connection, item)?).is_err() {
        return Ok(false);
    }
    write(connection, item, &rule)?;
    Ok(true)
}

/// Writes a rule that [`admit`] let in.
fn write(connection: &Connection, item: ItemId, rule: &CourseRule) -> rusqlite::Result<usize> {
    connection
        .prepare_cached(
            "INSERT INTO course_item_rules
                 (item_id, offering_id, policy_id, sublocation_id, collection_id)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(params![
            item.0,
            rule.offering.0,
            rule.change.policy.map(|policy| policy.0),
            rule.change.location.map(|location| location.0),
            rule.change.collection.map(|collection| collection.0)
        ])
}
