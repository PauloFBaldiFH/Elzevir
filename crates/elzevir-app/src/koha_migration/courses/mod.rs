// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's course reserves, read for the migration (docs/specs/circulation/course-reserves.md,
//! section 3b): each course as a period that begins on the day of the switch, its Items
//! aside, and its records as a reading list.
//!
//! While a course that is on has an Item, the row of `items` holds the values of the course
//! and `course_items` the Item's own ones. The catalog reads the own ones
//! (`import::koha_sql`), and here what the Item has today becomes the rule of the course.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::circulation::{barcodes, row_item};
use super::dump::{Row, Table};
use super::shelf_rules::IN_PASSING;
use super::transfer_limits::preference;
use super::{KohaItem, KohaPlan, number, text};
use crate::courses::{
    CourseDetails, MAX_INSTRUCTORS, MAX_LABEL_CHARS, MAX_NAME_CHARS, MAX_NOTE_CHARS, MAX_PLACES,
    OfferingDetails,
};
use crate::reading_lists::EntryDetails;

/// A course of Koha, ready for the writer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCourse {
    /// The course. Two rows of Koha with the same department, number and name are two
    /// periods of one.
    pub course: CourseDetails,
    /// The period.
    pub offering: OfferingDetails,
    /// Its reading list: each record once.
    pub entries: Vec<KohaCourseEntry>,
    /// The Items it changes something of.
    pub items: Vec<KohaCourseItem>,
}

/// A record of a course (`course_reserves`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCourseEntry {
    /// `biblionumber`.
    pub biblionumber: u64,
    /// The notes of its reserves.
    pub details: EntryDetails,
}

/// What a course changes about an Item, by Koha's codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaCourseItem {
    /// The Item.
    pub item: KohaItem,
    /// The Item type.
    pub item_type: Option<String>,
    /// The location.
    pub location: Option<String>,
    /// The collection.
    pub collection: Option<String>,
}

/// What a write of one course did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KohaCourseMigrated {
    /// Titles of reading lists added.
    pub entries: usize,
    /// Records that did not come.
    pub records_left: usize,
    /// Items set aside.
    pub items: usize,
    /// Items that did not come.
    pub items_left: usize,
}

impl KohaCourseMigrated {
    /// Adds what another write did.
    pub const fn add(&mut self, other: Self) {
        self.entries += other.entries;
        self.records_left += other.records_left;
        self.items += other.items;
        self.items_left += other.items_left;
    }
}

/// The courses of a Koha, and what reading them found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaCourses {
    /// Whether the module is on after the switch: `UseCourseReserves` is, or a course has
    /// Items under its rule, which Koha goes on applying with the preference off.
    pub used: bool,
    /// The courses, in Koha's order.
    pub courses: Vec<KohaCourse>,
    /// Courses without a number to tell them by.
    pub courses_left: usize,
    /// Courses with nobody to teach them.
    pub without_instructor: usize,
    /// Texts longer than here, cut.
    pub cut: usize,
    /// Numbers of students that are not a number.
    pub places_left: usize,
    /// Items that got back a value of their own, which a course had changed.
    pub given_back: usize,
    /// Items whose course gives another branch, which no course does here.
    pub other_branch: usize,
    /// Items whose course leaves a field empty, which no course does here.
    pub emptied: usize,
    /// Reserves of a course or of a record that is not there.
    pub reserves_left: usize,
}

/// A row of `course_items`.
struct CourseItem {
    biblionumber: Option<u64>,
    /// What it changes, when it changes something.
    aside: Option<KohaCourseItem>,
}

fn is_yes(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value == "yes")
}

fn is_on(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

/// The own location of each Item whose location a course changes today.
pub(super) fn own_locations(tables: &BTreeMap<Table, Vec<Row>>) -> BTreeMap<u64, Option<String>> {
    (tables.get(&Table::CourseItems).into_iter().flatten())
        .filter(|row| is_yes(row, "enabled") && is_on(row, "location_enabled"))
        .filter_map(|row| {
            let item = number(text(row, "itemnumber").as_deref())?;
            Some((item, text(row, "location_storage")))
        })
        .collect()
}

/// Reads the courses into the plan. Each begins on `today`, since Koha gives them no days
/// (item 28).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, today: Date, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let mut read = KohaCourses::default();
    let items = course_items(tables, &mut read);
    let teachers = instructors(tables, &mut read);
    let mut places: BTreeMap<u64, usize> = BTreeMap::new();
    for row in rows(Table::Courses) {
        let Some(id) = number(text(row, "course_id").as_deref()) else {
            read.courses_left += 1;
            continue;
        };
        let instructors = teachers.get(&id).cloned().unwrap_or_default();
        read.without_instructor += usize::from(instructors.is_empty());
        let course = course(row, (id, instructors), (tables, today), &mut read);
        places.insert(id, read.courses.len());
        read.courses.push(course);
    }
    for row in rows(Table::CourseReserves) {
        let at = number(text(row, "course_id").as_deref()).and_then(|id| places.get(&id));
        let what = number(text(row, "ci_id").as_deref()).and_then(|id| items.get(&id));
        let (Some(&at), Some(what)) = (at, what) else {
            read.reserves_left += 1;
            continue;
        };
        let staff_note = fitted(text(row, "staff_note"), MAX_NOTE_CHARS, &mut read.cut);
        let public_note = fitted(text(row, "public_note"), MAX_NOTE_CHARS, &mut read.cut);
        let Some(course) = read.courses.get_mut(at) else {
            continue;
        };
        course.items.extend(what.aside.clone());
        let Some(biblionumber) = what.biblionumber else {
            read.reserves_left += usize::from(what.aside.is_none());
            continue;
        };
        let kept = (course.entries.iter_mut()).find(|kept| kept.biblionumber == biblionumber);
        if let Some(kept) = kept {
            // Another copy of the same title.
            read.cut += usize::from(!join(&mut kept.details.staff_note, &staff_note))
                + usize::from(!join(&mut kept.details.public_note, &public_note));
        } else {
            course.entries.push(KohaCourseEntry {
                biblionumber,
                details: EntryDetails {
                    staff_note,
                    public_note,
                    ..EntryDetails::default()
                },
            });
        }
    }
    let in_force = |course: &KohaCourse| course.offering.is_on && !course.items.is_empty();
    read.used = preference(tables, "UseCourseReserves")
        .is_some_and(|value| !matches!(value.as_str(), "" | "0"))
        || read.courses.iter().any(in_force);
    plan.courses = read;
}

/// Adds a note to another one of the same title, once; `false` when both are too long.
fn join(kept: &mut String, note: &str) -> bool {
    if note.is_empty() || kept.split('\n').any(|line| line == note) {
        return true;
    }
    if kept.chars().count() + 1 + note.chars().count() > MAX_NOTE_CHARS {
        return false;
    }
    if !kept.is_empty() {
        kept.push('\n');
    }
    kept.push_str(note);
    true
}

/// The text, cut to `most` characters; `cut` counts it.
fn fitted(value: Option<String>, most: usize, cut: &mut usize) -> String {
    let value = value.unwrap_or_default();
    if value.chars().count() <= most {
        return value;
    }
    *cut += 1;
    let short: String = value.chars().take(most).collect();
    short.trim_end().to_owned()
}

/// The name of an authorized value, or its code when it has none.
fn named(
    tables: &BTreeMap<Table, Vec<Row>>,
    category: &str,
    code: Option<String>,
) -> Option<String> {
    let code = code?;
    let name = (tables.get(&Table::AuthorisedValues).into_iter().flatten())
        .find(|row| {
            text(row, "category").as_deref() == Some(category)
                && text(row, "authorised_value").as_ref() == Some(&code)
        })
        .and_then(|row| text(row, "lib"));
    Some(name.unwrap_or(code))
}

fn course(
    row: &Row,
    (id, instructors): (u64, Vec<String>),
    (tables, today): (&BTreeMap<Table, Vec<Row>>, Date),
    read: &mut KohaCourses,
) -> KohaCourse {
    let number_said = text(row, "course_number");
    let name = text(row, "course_name")
        .or_else(|| number_said.clone())
        .unwrap_or_else(|| id.to_string());
    let department = named(tables, "DEPARTMENT", text(row, "department"));
    let term = named(tables, "TERM", text(row, "term"));
    let students = text(row, "students_count");
    let places = (students.as_deref())
        .and_then(|students| students.parse().ok())
        .filter(|places| (1..=MAX_PLACES).contains(places));
    read.places_left +=
        usize::from(places.is_none() && students.is_some_and(|students| students != "0"));
    let cut = &mut read.cut;
    KohaCourse {
        course: CourseDetails {
            department: fitted(department, MAX_LABEL_CHARS, cut),
            number: fitted(number_said, MAX_LABEL_CHARS, cut),
            name: fitted(Some(name), MAX_NAME_CHARS, cut),
        },
        offering: OfferingDetails {
            term: fitted(term, MAX_LABEL_CHARS, cut),
            class: fitted(text(row, "section"), MAX_LABEL_CHARS, cut),
            first: today,
            last: None,
            places,
            instructors,
            staff_note: fitted(text(row, "staff_note"), MAX_NOTE_CHARS, cut),
            public_note: fitted(text(row, "public_note"), MAX_NOTE_CHARS, cut),
            is_on: is_yes(row, "enabled"),
        },
        entries: Vec::new(),
        items: Vec::new(),
    }
}

/// Who teaches each course, by name: the tie to a patron stays in Koha (item 13).
fn instructors(
    tables: &BTreeMap<Table, Vec<Row>>,
    read: &mut KohaCourses,
) -> BTreeMap<u64, Vec<String>> {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    let pairs: Vec<(u64, u64)> = (rows(Table::CourseInstructors).iter())
        .filter_map(|row| {
            let of = |column| number(text(row, column).as_deref());
            Some((of("course_id")?, of("borrowernumber")?))
        })
        .collect();
    let teach: BTreeSet<u64> = pairs.iter().map(|(_, person)| *person).collect();
    let mut names: BTreeMap<u64, String> = BTreeMap::new();
    if !teach.is_empty() {
        for row in rows(Table::Borrowers) {
            let person = number(text(row, "borrowernumber").as_deref());
            if let Some(person) = person.filter(|person| teach.contains(person)) {
                let parts = [text(row, "firstname"), text(row, "surname")];
                let name = parts.into_iter().flatten().collect::<Vec<_>>().join(" ");
                names.insert(person, fitted(Some(name), MAX_NAME_CHARS, &mut read.cut));
            }
        }
    }
    let mut of: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    for (course, person) in pairs {
        let Some(name) = names.get(&person).filter(|name| !name.is_empty()) else {
            continue;
        };
        let kept = of.entry(course).or_default();
        if kept.contains(name) {
            continue;
        }
        if kept.len() == MAX_INSTRUCTORS {
            read.cut += 1;
        } else {
            kept.push(name.clone());
        }
    }
    of
}

/// What each course item changes. A value the course leaves empty, or a branch, changes
/// nothing here.
///
/// Koha: `C4::CourseReserves::_SwapAllFields`
fn course_items(
    tables: &BTreeMap<Table, Vec<Row>>,
    read: &mut KohaCourses,
) -> BTreeMap<u64, CourseItem> {
    let rows = tables
        .get(&Table::CourseItems)
        .map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        return BTreeMap::new();
    }
    let barcodes = barcodes(tables);
    let named: BTreeSet<u64> = (rows.iter())
        .filter_map(|row| number(text(row, "itemnumber").as_deref()))
        .collect();
    let today: BTreeMap<u64, &Row> = (tables.get(&Table::Items).into_iter().flatten())
        .filter_map(|row| Some((number(text(row, "itemnumber").as_deref())?, row)))
        .filter(|(item, _)| named.contains(item))
        .collect();
    let mut found = BTreeMap::new();
    for row in rows {
        let Some(id) = number(text(row, "ci_id").as_deref()) else {
            continue;
        };
        let item = row_item(row, &barcodes);
        let in_force = is_yes(row, "enabled");
        let has = (item.as_ref()).and_then(|item| today.get(&item.itemnumber));
        let mut empty = false;
        let mut change = |column: &str, changed: &str| {
            if !is_on(row, changed) {
                return None;
            }
            let asked = text(row, column);
            let value = match has.filter(|_| in_force) {
                Some(has) => text(has, column)
                    .filter(|at| column != "location" || !IN_PASSING.contains(&at.as_str()))
                    .or(asked),
                None => asked,
            };
            empty |= value.is_none();
            value
        };
        let (item_type, location, collection) = (
            change("itype", "itype_enabled"),
            change("location", "location_enabled"),
            change("ccode", "ccode_enabled"),
        );
        let changes = item_type.is_some() || location.is_some() || collection.is_some();
        if item.is_some() {
            let branch = is_on(row, "homebranch_enabled") || is_on(row, "holdingbranch_enabled");
            read.emptied += usize::from(empty);
            read.other_branch += usize::from(branch);
            read.given_back +=
                usize::from(in_force && (changes || empty || is_on(row, "homebranch_enabled")));
        }
        found.insert(
            id,
            CourseItem {
                biblionumber: number(text(row, "biblionumber").as_deref()),
                aside: item.filter(|_| changes).map(|item| KohaCourseItem {
                    item,
                    item_type,
                    location,
                    collection,
                }),
            },
        );
    }
    found
}

impl KohaPlan {
    /// The Item types the courses give, each once.
    pub fn course_item_types(&self) -> impl Iterator<Item = String> + '_ {
        (self.courses.courses.iter())
            .flat_map(|course| &course.items)
            .filter_map(|aside| aside.item_type.clone())
    }
}

#[cfg(test)]
mod tests;
