// SPDX-License-Identifier: GPL-3.0-or-later

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::super::plan;
use super::*;

const TABLES: &str = "\
CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);
CREATE TABLE `borrowers` (`borrowernumber` int, `surname` text, `firstname` text);
INSERT INTO `borrowers` VALUES (1,'Fictícia','Ana'),(2,NULL,'Beto'),(3,NULL,NULL);
CREATE TABLE `items` (`itemnumber` int, `barcode` varchar(20), `itype` varchar(10),
  `ccode` varchar(80), `location` varchar(80), `permanent_location` varchar(80));
CREATE TABLE `courses` (`course_id` int, `course_number` varchar(255), `course_name` varchar(255),
  `students_count` varchar(20), `enabled` enum('yes','no'));
CREATE TABLE `course_instructors` (`course_id` int, `borrowernumber` int);
CREATE TABLE `course_items` (`ci_id` int, `itemnumber` int, `biblionumber` int,
  `itype` varchar(10), `itype_enabled` tinyint(1), `location` varchar(80),
  `location_enabled` tinyint(1), `location_storage` varchar(80), `enabled` enum('yes','no'));
CREATE TABLE `course_reserves` (`course_id` int, `ci_id` int, `staff_note` text,
  `public_note` text);
";

fn read(rows: &str) -> KohaPlan {
    let zone = TimeZone::get("America/Sao_Paulo").unwrap();
    plan(
        format!("{TABLES}{rows}").as_bytes(),
        date(2026, 12, 1),
        &zone,
    )
    .unwrap()
}

/// The Item of each course, by its type and its location.
fn asides(plan: &KohaPlan) -> Vec<(Option<&str>, Option<&str>)> {
    (plan.courses.courses.iter())
        .flat_map(|course| &course.items)
        .map(|aside| (aside.item_type.as_deref(), aside.location.as_deref()))
        .collect()
}

#[test]
fn an_item_only_passing_the_cart_has_the_location_of_the_course_and_its_own() {
    let plan = read(
        "INSERT INTO `items` VALUES (10,'A','CURTO',NULL,'CART','RESERVA');
INSERT INTO `courses` VALUES (1,NULL,'Cálculo','40','yes');
INSERT INTO `course_items` VALUES (1,10,5,'CURTO',1,'RESERVA',1,'ESTANTE','yes');
INSERT INTO `course_reserves` VALUES (1,1,NULL,NULL);
",
    );
    assert_eq!(asides(&plan), [(Some("CURTO"), Some("RESERVA"))]);
    let own: Vec<_> = (plan.items_in_passing.iter())
        .map(|passing| passing.own.as_deref())
        .collect();
    assert_eq!(own, [Some("ESTANTE")]);
    assert_eq!(plan.courses.given_back, 1);
    // Koha goes on with the rule of the course while the preference is off, so the module is
    // on here.
    assert!(plan.courses.used);
    assert_eq!(plan.course_item_types().collect::<Vec<_>>(), ["CURTO"]);
}

#[test]
fn a_value_the_course_leaves_empty_is_counted_and_changes_nothing() {
    let plan = read(
        "INSERT INTO `items` VALUES (10,'A','LONGO',NULL,NULL,NULL);
INSERT INTO `courses` VALUES (1,NULL,'Cálculo','0','yes');
INSERT INTO `course_items` VALUES (1,10,5,NULL,0,NULL,1,'ESTANTE','yes');
INSERT INTO `course_reserves` VALUES (1,1,NULL,NULL);
",
    );
    assert_eq!(asides(&plan), []);
    assert_eq!((plan.courses.emptied, plan.courses.given_back), (1, 1));
    // With nothing aside, the title is in the list all the same.
    assert_eq!(plan.courses.courses[0].entries.len(), 1);
    assert_eq!(plan.courses.places_left, 0, "0 students says nothing");
    assert!(!plan.courses.used);
}

#[test]
fn two_copies_of_a_title_are_one_entry_with_both_notes() {
    let long = "x".repeat(MAX_NOTE_CHARS);
    let plan = read(&format!(
        "INSERT INTO `courses` VALUES (1,'MAT 101',NULL,NULL,'no'),(2,NULL,NULL,NULL,'no');
INSERT INTO `course_items` VALUES (1,10,5,NULL,0,NULL,0,NULL,'no'),
  (2,11,5,NULL,0,NULL,0,NULL,'no'),(3,12,5,NULL,0,NULL,0,NULL,'no'),
  (4,NULL,6,NULL,0,NULL,0,NULL,'yes');
INSERT INTO `course_reserves` VALUES (1,1,'Um','Igual'),(1,2,'Dois','Igual'),(1,3,'{long}y',NULL),
  (1,4,NULL,NULL),(9,1,NULL,NULL),(1,9,NULL,NULL);
",
    ));
    let read = &plan.courses;
    let entries: Vec<_> = (read.courses[0].entries.iter())
        .map(|entry| {
            let details = &entry.details;
            (
                entry.biblionumber,
                details.staff_note.as_str(),
                details.public_note.as_str(),
            )
        })
        .collect();
    assert_eq!(entries, [(5, "Um\nDois", "Igual"), (6, "", "")]);
    // The long note was cut, and then there was no room for it.
    assert_eq!((read.cut, read.reserves_left), (2, 2));
    // A course with no name goes by its number, or by the one Koha gave it.
    let names: Vec<_> = (read.courses.iter())
        .map(|course| course.course.name.as_str())
        .collect();
    assert_eq!(names, ["MAT 101", "2"]);
    assert_eq!(read.given_back, 0);
    assert!(!read.used);
}

#[test]
fn who_teaches_comes_by_name() {
    let plan = read(
        "INSERT INTO `courses` VALUES (1,NULL,'Cálculo',NULL,'yes'),(2,NULL,'Física',NULL,'yes');
INSERT INTO `course_instructors` VALUES (1,1),(1,2),(2,3),(2,8);
",
    );
    let teach: Vec<_> = (plan.courses.courses.iter())
        .map(|course| course.offering.instructors.join(", "))
        .collect();
    assert_eq!(teach, ["Ana Fictícia, Beto", ""]);
    assert_eq!(plan.courses.without_instructor, 1);
    assert_eq!(plan.courses.courses[0].offering.first, date(2026, 12, 1));
}
