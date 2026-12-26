// SPDX-License-Identifier: GPL-3.0-or-later
//! The periods of the courses, the Items aside for them, and their reading lists as rows of a
//! report (docs/specs/operations/reports.md, "Courses in a report"), run as the Studio runs
//! them. Every course and teacher is fictional.

use elzevir_app::reports::compiler::{CompileError, Given};
use elzevir_app::reports::model::{EntityId, Exposure};
use elzevir_app::reports::ready::Ready;
use elzevir_app::reports::run::RunError;
use jiff::civil::date;
use serde_json::{Value, json};

use super::loan_tests::{BOTH, CATALOGER, Desk, WEST, desk, rows};

/// The desk of the tests of loans, with a course in two periods and another with no last day.
/// The first period ended before the loan that is open began, and Item 1 is in both.
fn library() -> Desk {
    let desk = desk();
    desk.db
        .execute_batch(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES
                (7, 'course_reserves'), (8, 'course_items_add');
             INSERT INTO circulation_policies (id, name) VALUES (2, 'Two hours');
             INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Course shelf');
             INSERT INTO works (id, title) VALUES (2, 'Winds');
             INSERT INTO instances (id, work_id, title) VALUES (2, 1, 'Tides, abridged'),
                (3, 2, 'Winds');
             INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                                lost) VALUES (5, 2, 'B1', 1, 1, 1, 0), (6, 2, 'B2', 1, 1, 1, 1);
             INSERT INTO courses (id, department, number, name) VALUES
                (1, 'Sciences', 'SEA 101', 'The sea'), (2, NULL, NULL, 'The sky');
             INSERT INTO course_offerings (id, course_id, first_day, last_day, term, class,
                                           places, is_on) VALUES
                (1, 1, '2024-01-01', '2024-03-09', '2023/2', 'A', 30, 1),
                (2, 1, '2024-03-10', '2024-06-30', '2024/1', '', 40, 1),
                (3, 2, '2024-03-01', NULL, '', '', NULL, 0);
             INSERT INTO course_instructors (offering_id, position, name) VALUES
                (2, 1, 'Second Fictional'), (2, 0, 'First Fictional');
             INSERT INTO course_item_rules (item_id, offering_id, policy_id, sublocation_id,
                                            put_back_on) VALUES
                (1, 1, 2, NULL, '2024-03-10'), (2, 1, 2, NULL, NULL),
                (1, 2, 2, 1, NULL), (5, 2, NULL, 1, NULL), (4, 3, 2, NULL, NULL);
             INSERT INTO course_entries (id, offering_id, complementary, position, instance_id,
                                         work_id, title, had_record) VALUES
                (1, 2, 0, 1, 1, NULL, 'Tides', 1), (2, 2, 0, 2, NULL, 1, 'Tides', 1),
                (3, 2, 1, 1, NULL, NULL, 'Not bought yet', 0), (4, 3, 0, 1, 3, NULL, 'Winds', 1);",
        )
        .unwrap();
    desk
}

/// A ready report as its cells, `-` for one with no value.
fn ready(desk: &Desk, report: &str, answers: &[Vec<Given>]) -> Vec<String> {
    let definition = Ready::by_name(report).unwrap().definition;
    let page = desk.answered(BOTH, definition, answers).unwrap();
    (page.lines.iter())
        .map(|line| {
            let cells = line.iter().map(|cell| {
                cell.as_ref()
                    .map_or_else(|| "-".to_owned(), ToString::to_string)
            });
            cells.collect::<Vec<_>>().join(" | ")
        })
        .collect()
}

#[test]
fn a_period_says_its_course_and_what_it_has() {
    let desk = library();
    let columns = [
        "course",
        "number",
        "department",
        "term",
        "class",
        "instructors",
        "first_day",
        "last_day",
        "switched_on",
        "places",
        "item_count",
        "entry_count",
    ];
    assert_eq!(
        desk.lines(BOTH, &rows("course_period", &columns, Value::Null)),
        [
            "The sea SEA 101 Sciences 2023/2 A - 2024-01-01 2024-03-09 1 30 2 0",
            "The sea SEA 101 Sciences 2024/1 - First Fictional; Second Fictional \
             2024-03-10 2024-06-30 1 40 2 3",
            "The sky - - - - - 2024-03-01 - 0 - 1 1",
        ]
    );
}

#[test]
fn an_item_aside_has_the_loans_of_the_days_of_its_period_and_no_other() {
    let desk = library();
    let columns = [
        "period.term",
        "item.barcode",
        "item.policy",
        "policy",
        "location",
        "put_back_on",
        "loan_count",
    ];
    assert_eq!(
        desk.lines(BOTH, &rows("course_item", &columns, Value::Null)),
        [
            // The clock of the library says the day: 23:30 of 9 March is still the first period.
            "2023/2 A1 Regular Two hours - 2024-03-10 1",
            "2023/2 A2 Regular Two hours - - 1",
            "2024/1 A1 Regular Two hours Course shelf - 1",
            "2024/1 B1 Regular - Course shelf - 0",
            "- A4 Regular Two hours - - 0",
        ]
    );
    // From the Item, the courses that set it aside.
    let never = json!({"not": {"some": {"of": "courses"}}});
    let items = desk.lines(BOTH, &rows("item", &["barcode"], never));
    assert_eq!(items, ["A3", "B2"]);
}

#[test]
fn a_title_counts_the_items_that_serve_it() {
    let desk = library();
    let columns = [
        "title",
        "complementary",
        "any_edition",
        "copy_count",
        "aside_count",
        "instance.id",
        "work.title",
    ];
    assert_eq!(
        desk.lines(BOTH, &rows("course_entry", &columns, Value::Null)),
        [
            "Tides 0 0 4 1 1 Tides",
            // Both editions, without the lost Item.
            "Tides 0 1 5 2 - Tides",
            "Not bought yet 1 0 0 0 - -",
            "Winds 0 0 0 0 3 Winds",
        ]
    );
}

#[test]
fn the_ready_reports_of_the_courses_ask_for_the_day() {
    let desk = library();
    let on = |day| [vec![Given::Day(day)]];
    assert_eq!(
        ready(&desk, "course-items", &on(date(2024, 3, 9))),
        [
            "The sea | 2023/2 | A1 | Tides | Two hours | - | - | 1",
            "The sea | 2023/2 | A2 | Tides | Two hours | - | - | 1",
        ]
    );
    // The course with no last day is switched off.
    assert_eq!(
        ready(&desk, "course-titles", &on(date(2024, 3, 10))),
        [
            "The sea | 2024/1 | 40 | Tides | 0 | 4 | 1",
            "The sea | 2024/1 | 40 | Tides | 0 | 5 | 2",
            "The sea | 2024/1 | 40 | Not bought yet | 1 | 0 | 0",
        ]
    );
    let year = [date(2024, 1, 1), date(2024, 12, 31)].map(|day| vec![Given::Day(day)]);
    assert_eq!(
        ready(&desk, "course-loans", &year),
        [
            "The sea | 2023/2 | 2024-01-01 | 2 | 2",
            "The sea | 2024/1 | 2024-03-10 | 2 | 1",
            "The sky | - | 2024-03-01 | 1 | 0",
        ]
    );
}

/// Any of the three permissions of the courses opens them, as their pages, and nothing leads to
/// a patron.
#[test]
fn who_opens_the_courses_reads_them_and_nobody_else() {
    let desk = library();
    for entity in [
        EntityId::CoursePeriod,
        EntityId::CourseItem,
        EntityId::CourseEntry,
    ] {
        let declared = entity.entity();
        let field = declared.fields.last().unwrap().name;
        let body = rows(declared.name, &[field], Value::Null);
        assert!(!desk.lines(WEST, &body).is_empty(), "{}", declared.name);
        let refused = desk.answered(CATALOGER, &body.to_string(), &[]);
        assert!(
            matches!(
                &refused,
                Err(RunError::Refused(CompileError::Closed { .. }))
            ),
            "{refused:?}"
        );
        let personal = |exposure| matches!(exposure, Exposure::Personal(_));
        assert!(!(declared.fields.iter()).any(|field| personal(field.exposure)));
        assert!(!(declared.relations.iter()).any(|one| one.target == EntityId::Patron));
    }
}
