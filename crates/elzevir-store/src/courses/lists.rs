// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading list of an offering (docs/specs/circulation/course-reserves.md, items 25 to
//! 26b): its titles, their order, and what becomes of them when their record changes.

use std::collections::BTreeMap;

use elzevir_app::courses::{Course, CourseError, CourseOutput, CourseRefusal};
use elzevir_app::reading_lists::{
    Asks, Copies, Entry, EntryDetails, EntryId, EntryKind, ListChange, MAX_ENTRIES, ReadingLists,
    Wanted,
};
use elzevir_domain::catalog::{InstanceId, MatchRule, WorkId, isbn13};
use elzevir_domain::course_rule::OfferingId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use super::{Failed, offering, read, refused, storage, unavailable};
use crate::ElzevirStore;
use crate::cached::CachedStatements;

/// What an entry points at and its title, ready to be written.
struct Found {
    asks: Asks,
    title: String,
}

/// Applies one change of a list inside the writer's transaction.
pub(super) fn apply(
    connection: &Connection,
    of: OfferingId,
    change: &ListChange,
) -> Result<CourseOutput, Failed> {
    let course = offering(connection, of)?.course;
    let entry = match change {
        ListChange::Add { wanted, details } => add(connection, of, wanted, details)?,
        ListChange::Change {
            entry,
            wanted,
            details,
        } => {
            let kept = known(connection, of, *entry)?;
            if let Some(wanted) = wanted {
                let found = find(connection, wanted)?;
                point(connection, of, *entry, &found)?;
            }
            write_details(connection, of, &kept, details).map_err(storage)?;
            *entry
        }
        ListChange::AnyEdition { entry, any } => {
            let kept = known(connection, of, *entry)?;
            let found = other_edition(connection, &kept, *any)?;
            point(connection, of, *entry, &found)?;
            *entry
        }
        ListChange::Move { entry, up } => {
            let kept = known(connection, of, *entry)?;
            shift(connection, of, &kept, *up).map_err(storage)?;
            *entry
        }
        ListChange::Remove { entry } => {
            known(connection, of, *entry)?;
            connection
                .execute_cached("DELETE FROM course_entries WHERE id = ?1", [entry.0])
                .map_err(storage)?;
            *entry
        }
    };
    Ok(CourseOutput::Entry(course, of, entry))
}

fn add(
    connection: &Connection,
    of: OfferingId,
    wanted: &Wanted,
    details: &EntryDetails,
) -> Result<EntryId, Failed> {
    let held: i64 = connection
        .prepare_cached("SELECT count(*) FROM course_entries WHERE offering_id = ?1")
        .and_then(|mut query| query.query_row([of.0], |row| row.get(0)))
        .map_err(storage)?;
    if usize::try_from(held).unwrap_or(usize::MAX) >= MAX_ENTRIES {
        return Err(refused(CourseRefusal::FullList));
    }
    let found = find(connection, wanted)?;
    not_there(connection, of, None, &found)?;
    let (instance, work, had) = columns(found.asks);
    connection
        .execute_cached(
            "INSERT INTO course_entries
                 (offering_id, complementary, position, instance_id, work_id, title, had_record,
                  staff_note, public_note)
             VALUES (?1, ?2, (SELECT coalesce(max(position), 0) + 1 FROM course_entries
                              WHERE offering_id = ?1 AND complementary = ?2),
                     ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                of.0,
                is_complementary(details.kind),
                instance,
                work,
                found.title,
                had,
                details.staff_note,
                details.public_note
            ],
        )
        .map_err(storage)?;
    Ok(EntryId(connection.last_insert_rowid()))
}

const fn is_complementary(kind: EntryKind) -> bool {
    matches!(kind, EntryKind::Complementary)
}

/// The Instance, the Work, and whether there was a record.
const fn columns(asks: Asks) -> (Option<i64>, Option<i64>, bool) {
    match asks {
        Asks::Edition(instance) => (Some(instance.0), None, true),
        Asks::AnyEdition(work) => (None, Some(work.0), true),
        Asks::Text { was_there } => (None, None, was_there),
    }
}

/// The record `wanted` names, or the title it writes.
fn find(connection: &Connection, wanted: &Wanted) -> Result<Found, Failed> {
    match wanted {
        Wanted::Text(text) => Ok(Found {
            asks: Asks::Text { was_there: false },
            title: text.clone(),
        }),
        Wanted::Record {
            instance,
            any_edition,
        } => record(connection, *instance, *any_edition)
            .map_err(storage)?
            .ok_or_else(|| refused(CourseRefusal::NotInCatalog(instance.0.to_string()))),
        Wanted::Typed { typed, any_edition } => {
            let instances = typed_records(connection, typed).map_err(storage)?;
            let mut found: Vec<Found> = Vec::new();
            for instance in instances {
                if let Some(one) = record(connection, instance, *any_edition).map_err(storage)?
                    && !found.iter().any(|other| other.asks == one.asks)
                {
                    found.push(one);
                }
            }
            match (found.pop(), found.is_empty()) {
                (Some(one), true) => Ok(one),
                (Some(_), false) => Err(refused(CourseRefusal::SeveralRecords(typed.clone()))),
                (None, _) => Err(refused(CourseRefusal::NotInCatalog(typed.clone()))),
            }
        }
    }
}

/// The records of what was typed: that of a copy, else those of an ISBN, else the one with
/// that number (item 25a).
fn typed_records(connection: &Connection, typed: &str) -> rusqlite::Result<Vec<InstanceId>> {
    let of_copy: Option<i64> = connection
        .prepare_cached("SELECT instance_id FROM items WHERE barcode = ?1")?
        .query_row(
            [crate::policy::scanned_barcode(connection, typed)?],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(instance) = of_copy {
        return Ok(vec![InstanceId(instance)]);
    }
    if let Some(isbn) = isbn13(typed) {
        let found: Vec<InstanceId> = connection
            .prepare_cached(
                "SELECT DISTINCT instance_id FROM match_keys WHERE rule = ?1 AND key = ?2
                 ORDER BY instance_id LIMIT 50",
            )?
            .query_map(params![MatchRule::Isbn.code(), isbn], |row| {
                row.get(0).map(InstanceId)
            })?
            .collect::<rusqlite::Result<_>>()?;
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(typed.parse().map(InstanceId).into_iter().collect())
}

fn record(
    connection: &Connection,
    instance: InstanceId,
    any_edition: bool,
) -> rusqlite::Result<Option<Found>> {
    connection
        .prepare_cached(
            "SELECT i.title, w.id, w.title FROM instances i JOIN works w ON w.id = i.work_id
             WHERE i.id = ?1",
        )?
        .query_row([instance.0], |row| {
            Ok(if any_edition {
                Found {
                    asks: Asks::AnyEdition(WorkId(row.get(1)?)),
                    title: row.get(2)?,
                }
            } else {
                Found {
                    asks: Asks::Edition(instance),
                    title: row.get(0)?,
                }
            })
        })
        .optional()
}

/// What an entry asks for when it goes from one edition to any, or back (item 25e).
fn other_edition(connection: &Connection, kept: &Entry, any: bool) -> Result<Found, Failed> {
    let instance = match kept.asks {
        Asks::Edition(instance) => Some(instance),
        // Only a Work with one edition says which.
        Asks::AnyEdition(_) => match kept.editions.as_slice() {
            [one] => Some(*one),
            _ => None,
        },
        Asks::Text { .. } => None,
    };
    let Some(instance) = instance else {
        return Err(refused(CourseRefusal::WhichEdition));
    };
    record(connection, instance, any)
        .map_err(storage)?
        .ok_or_else(|| refused(CourseRefusal::UnknownEntry))
}

/// Refuses a record another entry of the list asks for already (item 25b).
fn not_there(
    connection: &Connection,
    of: OfferingId,
    but: Option<EntryId>,
    found: &Found,
) -> Result<(), Failed> {
    let (instance, work, _) = columns(found.asks);
    if instance.is_none() && work.is_none() {
        return Ok(());
    }
    let title: Option<String> = connection
        .prepare_cached(
            "SELECT title FROM course_entries
             WHERE offering_id = ?1 AND id IS NOT ?2 AND (instance_id = ?3 OR work_id = ?4)
             LIMIT 1",
        )
        .and_then(|mut query| {
            query
                .query_row(
                    params![of.0, but.map(|entry| entry.0), instance, work],
                    |row| row.get(0),
                )
                .optional()
        })
        .map_err(storage)?;
    title.map_or(Ok(()), |title| {
        Err(refused(CourseRefusal::AlreadyInList(title)))
    })
}

/// Points an entry at what was found.
fn point(
    connection: &Connection,
    of: OfferingId,
    entry: EntryId,
    found: &Found,
) -> Result<(), Failed> {
    not_there(connection, of, Some(entry), found)?;
    let (instance, work, had) = columns(found.asks);
    connection
        .execute_cached(
            "UPDATE course_entries SET instance_id = ?2, work_id = ?3, title = ?4, had_record = ?5
             WHERE id = ?1",
            params![entry.0, instance, work, found.title, had],
        )
        .map_err(storage)?;
    Ok(())
}

/// What an entry says; one that changes kind goes to the end of the other.
fn write_details(
    connection: &Connection,
    of: OfferingId,
    kept: &Entry,
    details: &EntryDetails,
) -> rusqlite::Result<()> {
    connection.execute_cached(
        "UPDATE course_entries SET staff_note = ?2, public_note = ?3 WHERE id = ?1",
        params![kept.id.0, details.staff_note, details.public_note],
    )?;
    if kept.details.kind != details.kind {
        connection.execute_cached(
            "UPDATE course_entries SET complementary = ?3,
                 position = (SELECT coalesce(max(position), 0) + 1 FROM course_entries
                             WHERE offering_id = ?2 AND complementary = ?3)
             WHERE id = ?1",
            params![kept.id.0, of.0, is_complementary(details.kind)],
        )?;
    }
    Ok(())
}

/// Changes places with the entry before or after it of the same kind; the first stays first.
fn shift(connection: &Connection, of: OfferingId, kept: &Entry, up: bool) -> rusqlite::Result<()> {
    let own: i64 = connection
        .prepare_cached("SELECT position FROM course_entries WHERE id = ?1")?
        .query_row([kept.id.0], |row| row.get(0))?;
    let next = if up {
        "SELECT id, position FROM course_entries
         WHERE offering_id = ?1 AND complementary = ?2 AND position < ?3
         ORDER BY position DESC LIMIT 1"
    } else {
        "SELECT id, position FROM course_entries
         WHERE offering_id = ?1 AND complementary = ?2 AND position > ?3
         ORDER BY position LIMIT 1"
    };
    let next: Option<(i64, i64)> = connection
        .prepare_cached(next)?
        .query_row(
            params![of.0, is_complementary(kept.details.kind), own],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((other, place)) = next else {
        return Ok(());
    };
    for (entry, position) in [(kept.id.0, place), (other, own)] {
        connection.execute_cached(
            "UPDATE course_entries SET position = ?2 WHERE id = ?1",
            [entry, position],
        )?;
    }
    Ok(())
}

/// The entry, when it is in the list of the offering.
fn known(connection: &Connection, of: OfferingId, entry: EntryId) -> Result<Entry, Failed> {
    entries(connection, of)
        .map_err(storage)?
        .into_iter()
        .find(|one| one.id == entry)
        .ok_or_else(|| refused(CourseRefusal::UnknownEntry))
}

fn entry_row(row: &Row<'_>) -> rusqlite::Result<Entry> {
    let instance: Option<i64> = row.get(2)?;
    let work: Option<i64> = row.get(3)?;
    let asks = match (instance, work) {
        (Some(instance), _) => Asks::Edition(InstanceId(instance)),
        (None, Some(work)) => Asks::AnyEdition(WorkId(work)),
        (None, None) => Asks::Text {
            was_there: row.get(5)?,
        },
    };
    Ok(Entry {
        id: EntryId(row.get(0)?),
        asks,
        title: row.get(4)?,
        details: EntryDetails {
            kind: if row.get(1)? {
                EntryKind::Complementary
            } else {
                EntryKind::Basic
            },
            staff_note: row.get(6)?,
            public_note: row.get(7)?,
        },
        repeated: row.get(8)?,
        editions: Vec::new(),
        items: 0,
    })
}

/// The titles of the list of an offering, with the records that serve and their copies.
fn entries(connection: &Connection, of: OfferingId) -> rusqlite::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = connection
        .prepare_cached(
            "SELECT e.id, e.complementary, e.instance_id, e.work_id, e.title, e.had_record,
                    e.staff_note, e.public_note,
                    EXISTS (SELECT 1 FROM course_entries o
                            WHERE o.offering_id = e.offering_id AND o.id <> e.id
                              AND (o.instance_id = e.instance_id OR o.work_id = e.work_id))
             FROM course_entries e WHERE e.offering_id = ?1
             ORDER BY e.complementary, e.position, e.id",
        )?
        .query_map([of.0], entry_row)?
        .collect::<rusqlite::Result<_>>()?;
    let mut serving: BTreeMap<i64, Vec<(InstanceId, u64)>> = BTreeMap::new();
    let mut read = connection.prepare_cached(
        "SELECT e.id, i.id, (SELECT count(*) FROM items c WHERE c.instance_id = i.id)
         FROM course_entries e
         JOIN instances i ON i.id = e.instance_id OR i.work_id = e.work_id
         WHERE e.offering_id = ?1
         ORDER BY e.id, ltrim(coalesce(i.date, ''), 'cp©[ ') DESC, i.id DESC",
    )?;
    let mut read = read.query([of.0])?;
    while let Some(row) = read.next()? {
        let copies = u64::try_from(row.get::<_, i64>(2)?).unwrap_or(0);
        serving
            .entry(row.get(0)?)
            .or_default()
            .push((InstanceId(row.get(1)?), copies));
    }
    for entry in &mut entries {
        for (instance, copies) in serving.remove(&entry.id.0).unwrap_or_default() {
            entry.editions.push(instance);
            entry.items = entry.items.saturating_add(copies);
        }
    }
    Ok(entries)
}

/// The copies of each title of a list, of every branch (item 26g). An Item that is lost,
/// withdrawn, damaged or not for loan serves nobody.
fn copies(connection: &Connection, of: OfferingId) -> rusqlite::Result<BTreeMap<EntryId, Copies>> {
    connection
        .prepare_cached(
            "SELECT entry, sum(serves), sum(1 - serves), sum(serves AND aside) FROM (
                 SELECT e.id AS entry,
                        c.lost = 0 AND c.withdrawn = 0 AND c.damaged = 0 AND c.not_for_loan = 0
                            AS serves,
                        EXISTS (SELECT 1 FROM course_item_rules r
                                WHERE r.item_id = c.id AND r.offering_id = e.offering_id) AS aside
                 FROM course_entries e
                 JOIN instances i ON i.id = e.instance_id OR i.work_id = e.work_id
                 JOIN items c ON c.instance_id = i.id
                 WHERE e.offering_id = ?1)
             GROUP BY entry",
        )?
        .query_map([of.0], |row| {
            let count = |column| {
                row.get::<_, i64>(column)
                    .map(|count| u64::try_from(count).unwrap_or(0))
            };
            Ok((
                EntryId(row.get(0)?),
                Copies {
                    lendable: count(1)?,
                    apart: count(2)?,
                    aside: count(3)?,
                },
            ))
        })?
        .collect()
}

/// The entries of a record, by number: those of an Instance, or those of any edition of a
/// Work.
pub(crate) enum Of {
    /// Of an Instance.
    Instance(i64),
    /// Of a Work.
    Work(i64),
}

/// The numbers of the entries that point at a record, for its image in the bin (item 25c).
pub(crate) fn pointing(connection: &Connection, of: &Of) -> rusqlite::Result<Vec<i64>> {
    let (sql, id) = match of {
        Of::Instance(id) => (
            "SELECT id FROM course_entries WHERE instance_id = ?1 ORDER BY id",
            id,
        ),
        Of::Work(id) => (
            "SELECT id FROM course_entries WHERE work_id = ?1 ORDER BY id",
            id,
        ),
    };
    connection
        .prepare_cached(sql)?
        .query_map([id], |row| row.get(0))?
        .collect()
}

/// Points at a record that came back the entries it had, those that are still there and were
/// tied to nothing else meanwhile (item 25c).
pub(crate) fn point_back(
    connection: &Connection,
    of: &Of,
    entries: &[i64],
) -> rusqlite::Result<()> {
    let (instance, work) = match of {
        Of::Instance(id) => (Some(id), None),
        Of::Work(id) => (None, Some(id)),
    };
    for entry in entries {
        connection.execute_cached(
            "UPDATE course_entries SET instance_id = ?2, work_id = ?3
             WHERE id = ?1 AND had_record = 1 AND instance_id IS NULL AND work_id IS NULL",
            params![entry, instance, work],
        )?;
    }
    Ok(())
}

/// Takes the entries of one record to another, and says which went (item 25d).
pub(crate) fn repoint(connection: &Connection, from: &Of, to: i64) -> rusqlite::Result<Vec<i64>> {
    let (sql, from) = match from {
        Of::Instance(from) => (
            "UPDATE course_entries SET instance_id = ?2 WHERE instance_id = ?1 RETURNING id",
            from,
        ),
        Of::Work(from) => (
            "UPDATE course_entries SET work_id = ?2 WHERE work_id = ?1 RETURNING id",
            from,
        ),
    };
    connection
        .prepare_cached(sql)?
        .query_map([*from, to], |row| row.get(0))?
        .collect()
}

/// The courses with a list that did not end by `today`, each with those offerings only.
fn open_courses(connection: &Connection, today: Date) -> rusqlite::Result<Vec<Course>> {
    let mut courses = read::courses(connection)?;
    for course in &mut courses {
        course.offerings.retain(|one| {
            one.titles > 0 && one.details.is_on && one.details.last.is_none_or(|last| last >= today)
        });
    }
    courses.retain(|course| !course.offerings.is_empty());
    Ok(courses)
}

impl ReadingLists for ElzevirStore {
    fn entries(&self, offering: OfferingId) -> Result<Vec<Entry>, CourseError> {
        self.readers()
            .read(|connection| entries(connection, offering))
            .map_err(unavailable)
    }

    fn copies(&self, offering: OfferingId) -> Result<BTreeMap<EntryId, Copies>, CourseError> {
        self.readers()
            .read(|connection| copies(connection, offering))
            .map_err(unavailable)
    }

    fn open_courses(&self, today: Date) -> Result<Vec<Course>, CourseError> {
        self.readers()
            .read(|connection| open_courses(connection, today))
            .map_err(unavailable)
    }

    fn asked_in(&self, instance: InstanceId, today: Date) -> Result<Vec<OfferingId>, CourseError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare_cached(
                        "SELECT DISTINCT o.id FROM course_offerings o
                         JOIN (SELECT offering_id FROM course_entries WHERE instance_id = ?1
                               UNION ALL
                               SELECT offering_id FROM course_entries
                               WHERE work_id = (SELECT work_id FROM instances WHERE id = ?1)) e
                             ON e.offering_id = o.id
                         WHERE o.is_on = 1 AND (o.last_day IS NULL OR o.last_day >= ?2)
                         ORDER BY o.id",
                    )?
                    .query_map(params![instance.0, today.to_string()], |row| {
                        row.get(0).map(OfferingId)
                    })?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }
}
