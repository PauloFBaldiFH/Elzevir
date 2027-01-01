// SPDX-License-Identifier: GPL-3.0-or-later
//! What the pages show of the courses (docs/specs/circulation/course-reserves.md, items 16
//! and 21).

use std::collections::BTreeMap;

use elzevir_app::courses::{
    AsidePage, Course, CourseDetails, CourseId, CourseWords, ITEMS_PAGE_SIZE, ItemAside, Offering,
    OfferingDetails,
};
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, PolicyId, SublocationId,
};
use elzevir_domain::course_rule::{CourseChange, ItemValues, OfferingId};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

const OFFERING: &str = "SELECT o.id, o.course_id, o.first_day, o.last_day, o.term, o.class,
        o.places, o.staff_note, o.public_note, o.is_on, o.row_version,
        (SELECT count(*) FROM course_item_rules r WHERE r.offering_id = o.id),
        (SELECT count(*) FROM course_entries e WHERE e.offering_id = o.id)
    FROM course_offerings o";

const COURSE: &str = "SELECT id, coalesce(department, ''), coalesce(number, ''), name, row_version
    FROM courses";

fn offering_row(row: &Row<'_>) -> rusqlite::Result<Offering> {
    let days = crate::course_rules::days(row, 2)?;
    Ok(Offering {
        id: OfferingId(row.get(0)?),
        course: CourseId(row.get(1)?),
        details: OfferingDetails {
            term: row.get(4)?,
            class: row.get(5)?,
            first: days.first(),
            last: days.last(),
            places: row.get(6)?,
            instructors: Vec::new(),
            staff_note: row.get(7)?,
            public_note: row.get(8)?,
            is_on: row.get(9)?,
        },
        row_version: row.get(10)?,
        items: u64::try_from(row.get::<_, i64>(11)?).unwrap_or(0),
        titles: u64::try_from(row.get::<_, i64>(12)?).unwrap_or(0),
    })
}

fn course_row(row: &Row<'_>) -> rusqlite::Result<Course> {
    Ok(Course {
        id: CourseId(row.get(0)?),
        details: CourseDetails {
            department: row.get(1)?,
            number: row.get(2)?,
            name: row.get(3)?,
        },
        row_version: row.get(4)?,
        offerings: Vec::new(),
    })
}

fn instructors(connection: &Connection, offering: OfferingId) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare_cached(
            "SELECT name FROM course_instructors WHERE offering_id = ?1 ORDER BY position",
        )?
        .query_map([offering.0], |row| row.get(0))?
        .collect()
}

/// Every course, with its offerings, the latest first.
pub(super) fn courses(connection: &Connection) -> rusqlite::Result<Vec<Course>> {
    let mut courses: BTreeMap<CourseId, Course> = connection
        .prepare_cached(COURSE)?
        .query_map([], |row| course_row(row).map(|course| (course.id, course)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut teaching: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    let mut names = connection.prepare_cached(
        "SELECT offering_id, name FROM course_instructors ORDER BY offering_id, position",
    )?;
    let mut names = names.query([])?;
    while let Some(row) = names.next()? {
        teaching.entry(row.get(0)?).or_default().push(row.get(1)?);
    }
    let mut offerings =
        connection.prepare_cached(&format!("{OFFERING} ORDER BY o.first_day DESC, o.id DESC"))?;
    for offering in offerings.query_map([], offering_row)? {
        let mut offering = offering?;
        offering.details.instructors = teaching.remove(&offering.id.0).unwrap_or_default();
        if let Some(course) = courses.get_mut(&offering.course) {
            course.offerings.push(offering);
        }
    }
    Ok(courses.into_values().collect())
}

/// One course, with its offerings, the latest first.
pub(super) fn course(
    connection: &Connection,
    course: CourseId,
) -> rusqlite::Result<Option<Course>> {
    let found = connection
        .prepare_cached(&format!("{COURSE} WHERE id = ?1"))?
        .query_row([course.0], course_row)
        .optional()?;
    let Some(mut found) = found else {
        return Ok(None);
    };
    found.offerings = connection
        .prepare_cached(&format!(
            "{OFFERING} WHERE o.course_id = ?1 ORDER BY o.first_day DESC, o.id DESC"
        ))?
        .query_map([course.0], offering_row)?
        .collect::<rusqlite::Result<_>>()?;
    for offering in &mut found.offerings {
        offering.details.instructors = instructors(connection, offering.id)?;
    }
    Ok(Some(found))
}

/// One offering.
pub(super) fn offering(
    connection: &Connection,
    offering: OfferingId,
) -> rusqlite::Result<Option<Offering>> {
    let found = connection
        .prepare_cached(&format!("{OFFERING} WHERE o.id = ?1"))?
        .query_row([offering.0], offering_row)
        .optional()?;
    let Some(mut found) = found else {
        return Ok(None);
    };
    found.details.instructors = instructors(connection, offering)?;
    Ok(Some(found))
}

fn sql_number(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// The Items aside for an offering, by title and barcode, from `offset`.
pub(super) fn aside(
    connection: &Connection,
    offering: OfferingId,
    offset: usize,
) -> rusqlite::Result<AsidePage> {
    let total: i64 = connection
        .prepare_cached("SELECT count(*) FROM course_item_rules WHERE offering_id = ?1")?
        .query_row([offering.0], |row| row.get(0))?;
    let items = connection
        .prepare_cached(
            "SELECT i.id, i.barcode, i.instance_id, n.title, i.call_number, i.home_branch,
                    i.policy_id, i.sublocation_id, i.collection_id,
                    r.policy_id, r.sublocation_id, r.collection_id
             FROM course_item_rules r JOIN items i ON i.id = r.item_id
             JOIN instances n ON n.id = i.instance_id
             WHERE r.offering_id = ?1
             ORDER BY n.title COLLATE NAMES, i.barcode, i.id LIMIT ?2 OFFSET ?3",
        )?
        .query_map(
            params![offering.0, sql_number(ITEMS_PAGE_SIZE), sql_number(offset)],
            |row| {
                Ok(ItemAside {
                    item: ItemId(row.get(0)?),
                    barcode: row.get(1)?,
                    instance: InstanceId(row.get(2)?),
                    title: row.get(3)?,
                    call_number: row.get(4)?,
                    home: BranchId(row.get(5)?),
                    own: ItemValues {
                        policy: PolicyId(row.get(6)?),
                        location: row.get::<_, Option<i64>>(7)?.map(SublocationId),
                        collection: row.get::<_, Option<i64>>(8)?.map(CollectionId),
                    },
                    change: CourseChange {
                        policy: row.get::<_, Option<i64>>(9)?.map(PolicyId),
                        location: row.get::<_, Option<i64>>(10)?.map(SublocationId),
                        collection: row.get::<_, Option<i64>>(11)?.map(CollectionId),
                    },
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(AsidePage {
        total: usize::try_from(total).unwrap_or(0),
        items,
    })
}

/// The departments and the terms in use.
pub(super) fn words(connection: &Connection) -> rusqlite::Result<CourseWords> {
    let list = |sql: &str| -> rusqlite::Result<Vec<String>> {
        connection
            .prepare_cached(sql)?
            .query_map([], |row| row.get(0))?
            .collect()
    };
    Ok(CourseWords {
        departments: list(
            "SELECT DISTINCT department FROM courses WHERE department IS NOT NULL
             ORDER BY department COLLATE NAMES, department LIMIT 200",
        )?,
        terms: list(
            "SELECT term FROM course_offerings WHERE term <> ''
             GROUP BY term ORDER BY max(first_day) DESC LIMIT 200",
        )?,
    })
}
