// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the reading lists as readers see them, with fictional courses.

use elzevir_domain::catalog::InstanceId;
use elzevir_domain::course_rule::OfferingId;
use jiff::civil::{Date, date};

use super::*;
use crate::courses::{Course, CourseDetails, CourseId, Offering, OfferingDetails};

const TODAY: Date = date(2026, 4, 1);

/// Courses with one offering each, by name, whose list every record is in.
struct Lists(Vec<Course>);

impl ReadingLists for Lists {
    fn entries(&self, _: OfferingId) -> Result<Vec<Entry>, CourseError> {
        Ok(Vec::new())
    }

    fn copies(&self, _: OfferingId) -> Result<BTreeMap<EntryId, Copies>, CourseError> {
        Ok(BTreeMap::new())
    }

    fn open_courses(&self, _: Date) -> Result<Vec<Course>, CourseError> {
        Ok(self.0.clone())
    }

    fn asked_in(&self, _: InstanceId, _: Date) -> Result<Vec<OfferingId>, CourseError> {
        Ok(vec![OfferingId(2)])
    }
}

fn lists(names: &[&str]) -> Lists {
    let course = |(id, name): (i64, &&str)| Course {
        id: CourseId(id),
        row_version: 1,
        details: CourseDetails {
            department: "Letras".to_owned(),
            number: format!("LET{id}"),
            name: (*name).to_owned(),
        },
        offerings: vec![Offering {
            id: OfferingId(id),
            course: CourseId(id),
            row_version: 1,
            details: OfferingDetails {
                term: "2026/1".to_owned(),
                class: "A".to_owned(),
                first: date(2026, 3, 1),
                last: None,
                places: None,
                instructors: vec!["Júlia Fictícia".to_owned()],
                staff_note: String::new(),
                public_note: String::new(),
                is_on: true,
            },
            items: 0,
            titles: 1,
        }],
    };
    Lists((1..).zip(names).map(course).collect())
}

fn found(lists: &Lists, shows_instructors: bool, asked: &str) -> Vec<String> {
    open_lists(lists, (TODAY, shows_instructors), asked, 1)
        .unwrap()
        .lists
        .into_iter()
        .map(|list| list.course.name)
        .collect()
}

#[test]
fn a_list_is_found_by_every_word_whatever_the_accents() {
    let lists = lists(&["Romance", "Ética", "Álgebra"]);
    assert_eq!(found(&lists, true, ""), ["Álgebra", "Ética", "Romance"]);
    assert_eq!(found(&lists, true, "etica letras 2026/1"), ["Ética"]);
    assert_eq!(found(&lists, true, "let3"), ["Álgebra"]);
    assert_eq!(found(&lists, true, "ética romance"), [""; 0]);
}

#[test]
fn a_teacher_the_library_does_not_show_finds_nothing_and_is_not_said() {
    let lists = lists(&["Romance", "Ética"]);
    assert_eq!(found(&lists, true, "julia").len(), 2);
    assert_eq!(found(&lists, false, "julia"), [""; 0]);
    let asking = lists_asking(&lists, InstanceId(9), TODAY).unwrap();
    assert_eq!(asking.len(), 1);
    assert_eq!(asking[0].course.name, "Ética");
}

#[test]
fn the_lists_come_twenty_to_a_page() {
    let names: Vec<String> = (10..31).map(|number| format!("Curso {number}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let lists = lists(&names);
    let page = |page| open_lists(&lists, (TODAY, true), "", page).unwrap();
    assert_eq!((page(1).total, page(1).lists.len()), (21, 20));
    assert_eq!(page(2).lists[0].course.name, "Curso 30");
    assert_eq!(page(3).lists, []);
}
