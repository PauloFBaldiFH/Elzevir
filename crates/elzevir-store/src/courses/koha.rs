// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_course`: a course of Koha, with its reading list and its Items aside
//! (docs/specs/circulation/course-reserves.md, items 28 to 30).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::courses::{CourseDetails, CourseId, CourseOutput};
use elzevir_app::koha_migration::{KohaCourse, KohaCourseItem, KohaCourseMigrated};
use elzevir_app::reading_lists::{ListChange, Wanted};
use elzevir_domain::catalog::{CollectionId, InstanceId, ItemId, PolicyId, SublocationId};
use elzevir_domain::course_rule::{CourseChange, CourseRule, OfferingId};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::{add, add_offering, days, lists, said, storage};
use crate::koha_circulation::{instance, item};
use crate::places::{COLLECTIONS, Coded, List, SUBLOCATIONS, by_code, place};
use crate::{CommandFailed, StoreError, WriteTx, course_rules};

type Failed = CommandFailed<WriteRefusal>;

/// Writes the period of the course, beside those of the same course already here.
pub(crate) fn bring(tx: &WriteTx<'_>, koha: &KohaCourse) -> Result<WriteOutput, Failed> {
    let connection = tx.connection();
    let course = match same(connection, &koha.course).map_err(storage)? {
        Some(course) => course,
        None => match add(connection, &koha.course)? {
            CourseOutput::Course(course) => course,
            _ => return Err(storage(rusqlite::Error::QueryReturnedNoRows)),
        },
    };
    let offering = add_offering(connection, course, &koha.offering)?;
    let mut done = KohaCourseMigrated::default();
    for entry in &koha.entries {
        let Ok(instance) = instance(connection, entry.biblionumber)? else {
            done.records_left += 1;
            continue;
        };
        // Two records of Koha may have become one here.
        if listed(connection, offering, instance).map_err(storage)? {
            continue;
        }
        let change = ListChange::Add {
            wanted: Wanted::Record {
                instance: InstanceId(instance),
                any_edition: false,
            },
            details: entry.details.clone(),
        };
        lists::apply(connection, offering, &change)?;
        done.entries += 1;
    }
    let days = days(&koha.offering)?;
    for aside in &koha.items {
        let brought = change(connection, aside)?;
        let Some((item, change)) = brought.filter(|(_, change)| !change.is_empty()) else {
            done.items_left += 1;
            continue;
        };
        let rule = CourseRule {
            offering,
            days,
            change,
        };
        course_rules::write(connection, item, &rule).map_err(storage)?;
        done.items += 1;
    }
    Ok(WriteOutput::KohaCourseBrought(done))
}

/// The course with the same department, number and name.
fn same(connection: &Connection, course: &CourseDetails) -> rusqlite::Result<Option<CourseId>> {
    connection
        .prepare_cached(
            "SELECT id FROM courses WHERE department IS ?1 AND number IS ?2 AND name = ?3
             ORDER BY id LIMIT 1",
        )?
        .query_row(
            params![said(&course.department), said(&course.number), course.name],
            |row| row.get(0).map(CourseId),
        )
        .optional()
}

fn listed(connection: &Connection, of: OfferingId, instance: i64) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM course_entries WHERE offering_id = ?1 AND instance_id = ?2")?
        .exists([of.0, instance])
}

/// The Item and what changes about it. A place is one of its own home branch, made when no
/// Item stands there: with the values of the course put away, none may.
fn change(
    connection: &Connection,
    koha: &KohaCourseItem,
) -> Result<Option<(ItemId, CourseChange)>, StoreError> {
    let Ok(id) = item(connection, &koha.item)? else {
        return Ok(None);
    };
    let home: i64 = connection
        .prepare_cached("SELECT home_branch FROM items WHERE id = ?1")?
        .query_row([id], |row| row.get(0))?;
    let at = |list: &List, code: &Option<String>| {
        (code.as_deref())
            .map(|code| place(connection, list, home, code, None))
            .transpose()
    };
    let policy = (koha.item_type.as_deref())
        .map(|code| by_code(connection, Coded::Policy, code))
        .transpose()?
        .flatten();
    let change = CourseChange {
        policy: policy.map(PolicyId),
        location: at(&SUBLOCATIONS, &koha.location)?.map(SublocationId),
        collection: at(&COLLECTIONS, &koha.collection)?.map(CollectionId),
    };
    Ok(Some((ItemId(id), change)))
}
