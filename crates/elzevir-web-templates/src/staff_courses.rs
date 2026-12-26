// SPDX-License-Identifier: GPL-3.0-or-later
//! The courses, their periods, and the Items set aside for each
//! (docs/specs/circulation/course-reserves.md, items 11 to 21).

use askama::Template;

use crate::{BarBranch, CashFact, I18n, Notice};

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

/// A period that ends soon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndingPeriod {
    /// Its page.
    pub href: String,
    /// The course and its period.
    pub name: String,
    /// Its last day.
    pub last: String,
    /// How many Items are aside.
    pub items: String,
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
    /// The periods that end soon, the first to end first.
    pub ending: Vec<EndingPeriod>,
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

/// What a new period takes along from another one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyTyped {
    /// How many titles its list has; `None` for none.
    pub titles: Option<String>,
    /// Whether the list goes along.
    pub list: bool,
    /// How many Items are aside; `None` for none.
    pub items_aside: Option<String>,
    /// Whether they go along.
    pub items: bool,
    /// Whether the account may set Items aside.
    pub may_items: bool,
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
    /// What it takes along, when it is a copy of another period.
    pub copying: Option<CopyTyped>,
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
    /// Its record, when the reading list of the period does not ask for it yet and the
    /// account keeps the list.
    pub unlisted: Option<i64>,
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

/// A title of a reading list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryRow {
    /// Its number.
    pub id: i64,
    /// The title.
    pub title: String,
    /// The page of its record, when it has one.
    pub href: Option<String>,
    /// Which edition it asks for, or that there is no record.
    pub asks: String,
    /// How many Items serve, when it has a record.
    pub items: Option<String>,
    /// Whether another title of the list asks for the same.
    pub repeated: bool,
    /// The note for the staff.
    pub staff_note: String,
    /// The note for the public.
    pub public_note: String,
    /// Whether it may go up.
    pub up: bool,
    /// Whether it may go down.
    pub down: bool,
    /// Where it is changed.
    pub edit: String,
    /// Where its purchase is suggested, when it has no copy and the account may.
    pub suggest: Option<String>,
}

/// What is typed of a title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListTyped {
    /// A barcode, an ISBN or the number of a record.
    pub code: String,
    /// A title that is not in the catalog.
    pub text: String,
    /// Whether any edition serves.
    pub any_edition: bool,
    /// Whether it is complementary.
    pub complementary: bool,
    /// The note for the staff.
    pub staff_note: String,
    /// The note for the public.
    pub public_note: String,
}

/// The title being changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangingEntry {
    /// Its number.
    pub id: i64,
    /// The title.
    pub title: String,
    /// What the fields start with.
    pub typed: ListTyped,
}

/// The reading list of a period, as the staff keep it.
#[derive(Template)]
#[template(path = "staff_reading_list.html")]
pub struct ReadingListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// The course and its period.
    pub title: String,
    /// Whether the period is in force.
    pub state: String,
    /// The Items set aside for it.
    pub items_url: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// Whether the account keeps the list.
    pub keeps: bool,
    /// What the form of a new title starts with.
    pub typed: ListTyped,
    /// How many titles there are.
    pub total: String,
    /// The titles, under the name of their kind.
    pub kinds: [(String, Vec<EntryRow>); 2],
    /// The title being changed.
    pub changing: Option<ChangingEntry>,
}

/// The lists a record of the catalog may be added to.
#[derive(Template)]
#[template(path = "staff_reading_list_join.html")]
pub struct JoinListPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The record's title.
    pub title: String,
    /// Its number.
    pub instance: i64,
    /// The periods that did not end: number, and course with period.
    pub periods: Vec<(i64, String)>,
}

/// An Item to put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackRow {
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
    /// Where it stands.
    pub stands: String,
    /// Where it goes.
    pub goes: String,
    /// The course that put it there.
    pub course: String,
    /// The page of that period.
    pub course_url: String,
    /// When it ended.
    pub ended: String,
    /// The next course that has it, and from when.
    pub next: Option<String>,
    /// Whether it is on loan.
    pub on_loan: bool,
}

/// The Items that courses left out of their place.
#[derive(Template)]
#[template(path = "staff_course_back.html")]
pub struct ItemsBackPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// Anti-forgery token of the session.
    pub csrf: &'a str,
    /// The address of the page.
    pub url: String,
    /// What was just done, or why not.
    pub notice: Option<Notice>,
    /// Whether the account puts Items back.
    pub puts_back: bool,
    /// Whether the list is of every branch.
    pub all: bool,
    /// The branches where the account works.
    pub branches: Vec<BarBranch>,
    /// The branch of the list, as its address says it.
    pub branch: String,
    /// How many Items there are.
    pub total: String,
    /// Those of the page.
    pub rows: Vec<BackRow>,
    /// The number of the page.
    pub page: usize,
    /// The page before.
    pub previous: Option<String>,
    /// The page after.
    pub next: Option<String>,
}

/// The copies of a title of a reading list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiesRow {
    /// The title.
    pub title: String,
    /// How many may be lent.
    pub copies: u64,
    /// How many of those are aside for the period.
    pub aside: u64,
    /// How many may not be lent, in words.
    pub apart: Option<String>,
    /// Whether it opens online.
    pub online: bool,
    /// How many places there are for each copy.
    pub each: Option<u64>,
    /// Whether it has neither a copy nor online access.
    pub missing: bool,
}

/// The copies of a reading list against the places of its course, to print.
#[derive(Template)]
#[template(path = "staff_course_copies.html")]
pub struct CopiesPage<'a> {
    /// Interface texts.
    pub t: &'a I18n,
    /// The course and its period.
    pub title: String,
    /// The reading list.
    pub back: String,
    /// The days of the period.
    pub days: String,
    /// How many places there are, when the period says it.
    pub places: Option<String>,
    /// The day the copies were counted.
    pub on: String,
    /// How many titles each kind has, and how many lack a copy.
    pub summary: Vec<CashFact>,
    /// The titles, under the name of their kind.
    pub kinds: [(String, Vec<CopiesRow>); 2],
}
