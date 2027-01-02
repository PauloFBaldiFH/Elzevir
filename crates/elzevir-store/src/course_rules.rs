// SPDX-License-Identifier: GPL-3.0-or-later
//! What the courses change about the Items set aside for them, on `SQLite`
//! (docs/specs/circulation/course-reserves.md, section 1; ADR 0039). An Item's row holds its
//! own values, and whoever lends it, renews it or keeps it for a hold asks here for the ones
//! of the day.

use std::collections::HashMap;

use elzevir_app::catalog::ItemView;
use elzevir_app::items::{ItemCourse, RowProblem};
use elzevir_app::undo::LeftWhy;
use elzevir_domain::catalog::{BranchId, CollectionId, ItemId, PolicyId, SublocationId};
use elzevir_domain::course_rule::{
    CourseChange, CourseDays, CourseRule, ItemValues, OfferingId, admit, in_force,
};
use elzevir_domain::temporary_place::place_on;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

pub(crate) fn day(text: &str, column: usize) -> rusqlite::Result<Date> {
    text.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    })
}

/// The days of an offering, from its columns at `column` and the next one.
pub(crate) fn days(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<CourseDays> {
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

/// What a row of `course_item_rules` changes, from its columns at `column` on.
fn change_at(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<CourseChange> {
    Ok(CourseChange {
        policy: row.get::<_, Option<i64>>(column)?.map(PolicyId),
        location: row.get::<_, Option<i64>>(column + 1)?.map(SublocationId),
        collection: row.get::<_, Option<i64>>(column + 2)?.map(CollectionId),
    })
}

/// A row of offering, days and change.
fn rule_at(row: &rusqlite::Row<'_>) -> rusqlite::Result<CourseRule> {
    Ok(CourseRule {
        offering: OfferingId(row.get(0)?),
        days: days(row, 1)?,
        change: change_at(row, 3)?,
    })
}

/// The course rules the Item has, of every period but the ones switched off by hand, whether
/// or not the module is on.
pub(crate) fn kept(
    connection: &Connection,
    ItemId(item): ItemId,
) -> rusqlite::Result<Vec<CourseRule>> {
    connection
        .prepare_cached(
            "SELECT r.offering_id, o.first_day, o.last_day, r.policy_id, r.sublocation_id,
                    r.collection_id
             FROM course_item_rules r JOIN course_offerings o ON o.id = r.offering_id
             WHERE r.item_id = ?1 AND o.is_on = 1",
        )?
        .query_map([item], rule_at)?
        .collect()
}

/// The same, for whoever lends: none while the module is off (item 10). The first condition
/// is asked last, so an Item without a rule costs one search of the index.
pub(crate) fn of_item(
    connection: &Connection,
    ItemId(item): ItemId,
) -> rusqlite::Result<Vec<CourseRule>> {
    connection
        .prepare_cached(
            "SELECT r.offering_id, o.first_day, o.last_day, r.policy_id, r.sublocation_id,
                    r.collection_id
             FROM course_item_rules r JOIN course_offerings o ON o.id = r.offering_id
             WHERE r.item_id = ?1 AND o.is_on = 1 AND EXISTS (
                 SELECT 1 FROM module_settings WHERE module = 'course_reserves' AND is_on = 1)",
        )?
        .query_map([item], rule_at)?
        .collect()
}

/// What the offering changes about the Item; `None` when it is not aside for it.
pub(crate) fn change_of(
    connection: &Connection,
    ItemId(item): ItemId,
    OfferingId(offering): OfferingId,
) -> rusqlite::Result<Option<CourseChange>> {
    connection
        .prepare_cached(
            "SELECT policy_id, sublocation_id, collection_id FROM course_item_rules
             WHERE item_id = ?1 AND offering_id = ?2",
        )?
        .query_row([item, offering], |row| change_at(row, 0))
        .optional()
}

/// What keeps an Item at its home branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeptHome {
    /// A course.
    Course,
    /// A temporary place.
    Taken,
}

impl KeptHome {
    /// How a form says it.
    pub(crate) const fn problem(self) -> RowProblem {
        match self {
            Self::Course => RowProblem::InCourse,
            Self::Taken => RowProblem::TakenSomewhere,
        }
    }

    /// How an undone change says it.
    pub(crate) const fn why(self) -> LeftWhy {
        match self {
            Self::Course => LeftWhy::InCourse,
            Self::Taken => LeftWhy::TakenSomewhere,
        }
    }
}

/// What keeps the Item at its home branch and not at `home`: a course has it in a location or
/// a collection of the branch it would leave (item 24), or the staff took it to one and nobody
/// said it is back (docs/specs/catalog/temporary-places.md, item 6). The days are not asked,
/// because a period that ended may be made longer.
pub(crate) fn keep_home(
    connection: &Connection,
    item: ItemId,
    home: BranchId,
) -> rusqlite::Result<Option<KeptHome>> {
    if course_keeps_home(connection, item, home)? {
        return Ok(Some(KeptHome::Course));
    }
    let taken = crate::temporary_places::keep_home(connection, item, home)?;
    Ok(taken.then_some(KeptHome::Taken))
}

fn course_keeps_home(
    connection: &Connection,
    ItemId(item): ItemId,
    BranchId(home): BranchId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT 1 FROM course_item_rules r JOIN items i ON i.id = r.item_id
             WHERE r.item_id = ?1 AND i.home_branch <> ?2
               AND (r.sublocation_id IS NOT NULL OR r.collection_id IS NOT NULL)",
        )?
        .exists([item, home])
}

/// Whether some course gave the Item a place, while the module is on; the answer for an Item
/// of no course is one search of the index.
pub(crate) fn moved_by_any(connection: &Connection, item: ItemId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT 1 FROM course_item_rules
             WHERE item_id = ?1 AND (sublocation_id IS NOT NULL OR collection_id IS NOT NULL)
               AND EXISTS (
                   SELECT 1 FROM module_settings WHERE module = 'course_reserves' AND is_on = 1)",
        )?
        .exists([item.0])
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

/// The location and the collection where an Item stands.
pub(crate) type Stand = (Option<SublocationId>, Option<CollectionId>);

/// The location and the collection the Item has of its own.
pub(crate) fn own_place(connection: &Connection, ItemId(item): ItemId) -> rusqlite::Result<Stand> {
    connection
        .prepare_cached("SELECT sublocation_id, collection_id FROM items WHERE id = ?1")?
        .query_row([item], |row| {
            Ok((
                row.get::<_, Option<i64>>(0)?.map(SublocationId),
                row.get::<_, Option<i64>>(1)?.map(CollectionId),
            ))
        })
}

/// The location and the collection where the Item stands on `today`, given its `own` ones:
/// where the staff took it, or a course has it (docs/specs/catalog/temporary-places.md, item
/// 3).
pub(crate) fn current_place(
    connection: &Connection,
    item: ItemId,
    own: Stand,
    today: Date,
) -> rusqlite::Result<Stand> {
    let taken = crate::temporary_places::of_item(connection, item)?;
    Ok(place_on(own, &of_item(connection, item)?, &taken, today))
}

/// The Items that follow a course on `today`, or that the staff took somewhere, each with
/// where it stands: few among those of a library.
pub(crate) fn places_today(
    connection: &Connection,
    today: Date,
) -> rusqlite::Result<HashMap<ItemId, Stand>> {
    let mut statement = connection.prepare_cached(
        "SELECT DISTINCT i.id, i.sublocation_id, i.collection_id
         FROM course_item_rules r JOIN items i ON i.id = r.item_id
         JOIN course_offerings o ON o.id = r.offering_id
         WHERE o.is_on = 1 AND o.first_day <= ?1 AND (o.last_day IS NULL OR o.last_day >= ?1)
           AND (r.sublocation_id IS NOT NULL OR r.collection_id IS NOT NULL)
         UNION
         SELECT i.id, i.sublocation_id, i.collection_id
         FROM item_temporary_places p JOIN items i ON i.id = p.item_id
         WHERE p.first_day <= ?1 AND (p.last_day IS NULL OR p.last_day >= ?1)",
    )?;
    let own = statement.query_map([today.to_string()], |row| {
        Ok((
            ItemId(row.get(0)?),
            (
                row.get::<_, Option<i64>>(1)?.map(SublocationId),
                row.get::<_, Option<i64>>(2)?.map(CollectionId),
            ),
        ))
    })?;
    own.map(|found| {
        let (item, own) = found?;
        Ok((item, current_place(connection, item, own, today)?))
    })
    .collect()
}

/// Puts in each Item what the courses change about it, and where the staff took it.
pub(crate) fn fill<'a>(
    connection: &Connection,
    views: impl IntoIterator<Item = &'a mut ItemView>,
) -> rusqlite::Result<()> {
    let courses: bool = connection
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM course_item_rules)")?
        .query_row([], |row| row.get(0))?;
    let taken = crate::temporary_places::any(connection)?;
    if courses || taken {
        for view in views {
            if courses {
                view.courses = of_item(connection, view.id)?;
            }
            if taken {
                view.taken = crate::temporary_places::of_item(connection, view.id)?;
            }
        }
    }
    Ok(())
}

/// The offerings the Item follows or will follow, the first to begin first, by name.
pub(crate) fn named_of(connection: &Connection, item: ItemId) -> rusqlite::Result<Vec<ItemCourse>> {
    let mut rules = of_item(connection, item)?;
    rules.sort_by_key(|rule| (rule.days.first(), rule.offering));
    rules
        .into_iter()
        .map(|rule| {
            let course = crate::courses::named(connection, rule.offering)?;
            Ok(ItemCourse { course, rule })
        })
        .collect()
}

/// Sets an Item that left the bin aside for the offering again, unless the offering is gone
/// or another course says otherwise on its days now. Says whether it did. One that was put
/// back on `put_back` stays so.
pub(crate) fn restore(
    connection: &Connection,
    item: ItemId,
    offering: i64,
    (change, put_back): (CourseChange, Option<Date>),
) -> rusqlite::Result<bool> {
    let found = connection
        .prepare_cached("SELECT first_day, last_day, is_on FROM course_offerings WHERE id = ?1")?
        .query_row([offering], |row| {
            Ok((days(row, 0)?, row.get::<_, bool>(2)?))
        })
        .optional()?;
    let Some((days, is_on)) = found else {
        return Ok(false);
    };
    let rule = CourseRule {
        offering: OfferingId(offering),
        days,
        change,
    };
    if is_on && admit(&rule, &kept(connection, item)?).is_err() {
        return Ok(false);
    }
    write(connection, item, &rule)?;
    if let Some(day) = put_back {
        connection
            .prepare_cached(
                "UPDATE course_item_rules SET put_back_on = ?3
                 WHERE item_id = ?1 AND offering_id = ?2",
            )?
            .execute(params![item.0, offering, day.to_string()])?;
    }
    Ok(true)
}

/// Writes a rule that [`admit`] let in.
pub(crate) fn write(
    connection: &Connection,
    item: ItemId,
    rule: &CourseRule,
) -> rusqlite::Result<usize> {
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
