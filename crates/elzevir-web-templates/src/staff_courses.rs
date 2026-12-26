// SPDX-License-Identifier: GPL-3.0-or-later
//! The courses, their periods, and the Items set aside for each
//! (docs/specs/circulation/course-reserves.md, items 11 to 21).

use askama::Template;

use crate::{CashFact, I18n, Notice};

/// A course in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseRow {
    /// Its page.
    pub href: String,
    /// Its number and name.
    pub title: String,
    /// Its department.
    pub department: String,
    /// The period in force, or the latest one, in words.
    pub period: String,
    /// Who teaches in it.
    pub instructors: String,
}

/// The list of courses.
#[derive(Template)]
#[template(path = "staff_courses.html")]
pub struct CoursesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// What was just done.
    pub notice: Option<Notice>,
    /// The words asked for.
    pub asked: String,
    /// How many courses there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<CourseRow>,
    /// Whether the account may add one.
    pub keeps: bool,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// What is typed of a course.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CourseTyped {
    /// The department.
    pub department: String,
    /// The number.
    pub number: String,
    /// The name.
    pub name: String,
}

/// A period in the page of its course.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferingRow {
    /// Its page.
    pub href: String,
    /// Its term and class, or its days.
    pub name: String,
    /// Its days.
    pub days: String,
    /// Whether it is in force, in words.
    pub state: String,
    /// Who teaches.
    pub instructors: String,
    /// How many Items are aside for it.
    pub items: u64,
}

/// A course, or the form of a new one.
#[derive(Template)]
#[template(path = "staff_course.html")]
pub struct CoursePage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// Its number and name; `None` for a new one.
    pub title: Option<String>,
    /// Its department.
    pub department: String,
    /// The version read.
    pub row_version: i64,
    /// Its periods, the latest first.
    pub offerings: Vec<OfferingRow>,
    /// How many periods there are.
    pub total: String,
    /// Whether the account keeps the courses.
    pub keeps: bool,
    /// What the fields start with.
    pub typed: CourseTyped,
    /// The departments in use.
    pub departments: Vec<String>,
    /// Whether the form came back refused, so leaving it asks first.
    pub warns: bool,
}

/// What is typed of a period.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OfferingTyped {
    /// The term.
    pub term: String,
    /// The class.
    pub class: String,
    /// The first day, as the date field writes it.
    pub first: String,
    /// The last day.
    pub last: String,
    /// The places.
    pub places: String,
    /// Who teaches, one to a line.
    pub instructors: String,
    /// The note for the staff.
    pub staff_note: String,
    /// The note for the public.
    pub public_note: String,
    /// Whether it was switched off by hand.
    pub is_off: bool,
}

/// The form of a period.
#[derive(Template)]
#[template(path = "staff_course_period.html")]
pub struct OfferingFormPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// Why it was not saved.
    pub notice: Option<Notice>,
    /// The course.
    pub course: String,
    /// The page to go back to.
    pub back: String,
    /// Whether it is a new one.
    pub is_new: bool,
    /// The version read.
    pub row_version: i64,
    /// How many Items leave it when it is deleted, in words.
    pub leaving: String,
    /// What the fields start with.
    pub typed: OfferingTyped,
    /// The terms in use.
    pub terms: Vec<String>,
    /// Whether the form came back refused, so leaving it asks first.
    pub warns: bool,
}

/// Something to choose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseChoice {
    /// Its id.
    pub id: i64,
    /// Its name.
    pub name: String,
    /// Whether it is chosen.
    pub selected: bool,
}

/// What may change about an Item while it is aside.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CourseChoices {
    /// The circulation policies.
    pub policies: Vec<CourseChoice>,
    /// The locations of each branch.
    pub locations: Vec<(String, Vec<CourseChoice>)>,
    /// The collections of each branch.
    pub collections: Vec<(String, Vec<CourseChoice>)>,
}

/// An Item aside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsideRow {
    /// Its id.
    pub id: i64,
    /// Its barcode, or its number.
    pub barcode: String,
    /// Where the catalog has it.
    pub href: String,
    /// The title of its record.
    pub title: String,
    /// Its call number.
    pub call_number: String,
    /// Its home branch.
    pub branch: String,
    /// Each value that changes: its name, its own, and the one of the course.
    pub changes: Vec<(String, String, String)>,
    /// Where its rule is changed.
    pub edit: String,
}

/// The Item whose rule is being changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangingItem {
    /// Its id.
    pub id: i64,
    /// Its barcode and title.
    pub label: String,
    /// What the fields start with.
    pub choices: CourseChoices,
}

/// The Items aside for a period, and the field of the barcode.
#[derive(Template)]
#[template(path = "staff_course_items.html")]
pub struct OfferingPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The course and its period.
    pub title: String,
    /// The page of the course.
    pub course_url: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// What is said of the period.
    pub facts: Vec<CashFact>,
    /// Whether the account keeps the courses.
    pub keeps: bool,
    /// Whether it sets Items aside.
    pub sets_aside: bool,
    /// Whether it takes them out.
    pub takes_out: bool,
    /// What changes about the next Item.
    pub choices: CourseChoices,
    /// The Item whose rule is being changed.
    pub changing: Option<ChangingItem>,
    /// How many Items there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<AsideRow>,
    /// The number of the page.
    pub page: usize,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}
