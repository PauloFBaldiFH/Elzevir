// SPDX-License-Identifier: GPL-3.0-or-later
//! The fixed reports of circulation and of patrons, and the version 1 sources by branch, as
//! reports of the model (docs/specs/operations/reports.md, "Ready reports" and "Report
//! definition", item 12): each has the counts of the statement it stands for.

use std::collections::BTreeMap;

use elzevir_app::reports::compiler::{CompileError, Given};
use elzevir_app::reports::ready::Ready;
use elzevir_app::reports::run::RunError;
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::Permission;
use jiff::civil::date;
use rusqlite::Params;

use super::loan_tests::{BOTH, Desk, desk};
use super::{CIRCULATION, PATRONS};

/// The desk of the tests of loans, with patrons of the two branches of one operator and of a
/// third: active, long gone, never seen, and anonymized.
fn library() -> Desk {
    let desk = desk();
    desk.db
        .execute_batch(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'see_patrons');
             INSERT INTO patron_categories (id, name, enrolment_months) VALUES (3, 'Staff', 12);
             UPDATE patrons SET last_issued_on = '2024-03-10' WHERE id = 1;
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled,
                                  expires, last_issued_on, anonymized_at) VALUES
                (2, 'P2', 'Imaginary', 1, 1, '2024-01-01', '2030-01-01', '2024-03-01', NULL),
                (3, 'P3', 'Invented', 1, 1, '2024-01-01', '2030-01-01', '2023-03-01', NULL),
                (4, 'P4', 'Made up', 2, 1, '2024-01-01', '2030-01-01', NULL, NULL),
                (5, 'P5', 'Supposed', 3, 1, '2024-01-01', '2030-01-01', '2024-03-05', NULL),
                (6, 'anon-6', '', 1, 2, '2020-01-01', '2021-01-01', '2024-03-05',
                 '2024-03-06T10:00:00Z');",
        )
        .unwrap();
    desk
}

/// The lines of a statement: its texts, then its counts.
fn fixed(
    desk: &Desk,
    sql: &str,
    given: impl Params,
    counts: usize,
) -> Vec<(Vec<String>, Vec<i64>)> {
    let mut statement = desk.db.prepare(sql).unwrap();
    let mut lines = statement.query(given).unwrap();
    let mut read = Vec::new();
    while let Some(line) = lines.next().unwrap() {
        // The number of the branch, its name, and the name of the category.
        let name = |at| {
            line.get::<_, Option<String>>(at)
                .unwrap()
                .unwrap_or_default()
        };
        let counts = (3..3 + counts).map(|at| line.get(at).unwrap()).collect();
        read.push((vec![name(1), name(2)], counts));
    }
    read
}

fn text(cell: Option<&Cell>) -> String {
    cell.map(ToString::to_string).unwrap_or_default()
}

fn number(cell: Option<&Cell>) -> i64 {
    match cell {
        Some(Cell::Integer(number)) => *number,
        other => panic!("{other:?} is no count"),
    }
}

fn day(day: i8) -> Vec<Given> {
    vec![Given::Day(date(2024, 3, day))]
}

/// Each branch granted to the operator, with the counts of a version 1 definition.
fn by_branch(desk: &Desk, old: &str, answers: &[Vec<Given>]) -> Vec<(String, Vec<i64>)> {
    let page = desk.answered(BOTH, old, answers).unwrap();
    (page.lines.iter())
        .map(|line| {
            let counts = line[1..].iter().map(|cell| number(cell.as_ref()));
            (text(line[0].as_ref()), counts.collect())
        })
        .collect()
}

/// The same from the statement of the page.
fn compared(lines: Vec<(Vec<String>, Vec<i64>)>) -> Vec<(String, Vec<i64>)> {
    (lines.into_iter())
        .map(|(names, counts)| (names[0].clone(), counts))
        .collect()
}

#[test]
fn a_version_1_report_by_branch_keeps_its_counts() {
    let desk = library();
    let period = [day(1), day(10)];
    let given = ("2024-03-01", "2024-03-10", None::<i64>, BOTH);
    let movements = compared(fixed(&desk, CIRCULATION, given, 3));
    let circulation = r#"{"version":101,"filter":null,
        "columns":["branch_name","checkouts","returns","local_uses"]}"#;
    assert_eq!(by_branch(&desk, circulation, &period), movements);
    let sample = [
        ("East".to_owned(), vec![2, 1, 0]),
        ("West".to_owned(), vec![0, 1, 1]),
    ];
    assert_eq!(movements, sample);

    let patrons = compared(fixed(&desk, PATRONS, ("2024-03-01", None::<i64>, BOTH), 2));
    let registered = r#"{"version":102,"filter":null,
        "columns":["branch_name","registered","active"]}"#;
    assert_eq!(by_branch(&desk, registered, &[day(1)]), patrons);
    let sample = [
        ("East".to_owned(), vec![3, 2]),
        ("West".to_owned(), vec![1, 0]),
    ];
    assert_eq!(patrons, sample);

    // A branch with nothing stays, and a condition is of what its lists come to.
    let quiet = r#"{"version":101,"columns":["branch_name","checkouts"],
                    "filter":{"equal":"checkouts"}}"#;
    let answers = |value| [day(1), day(10), vec![Given::Number(value)]];
    assert_eq!(
        by_branch(&desk, quiet, &answers(0)),
        [("West".to_owned(), vec![0])]
    );
    assert_eq!(
        by_branch(&desk, quiet, &answers(2)),
        [("East".to_owned(), vec![2])]
    );
}

#[test]
fn the_ready_report_of_circulation_has_the_counts_of_the_fixed_one() {
    let desk = library();
    let period = [day(1), day(10)];
    let page = (desk.answered(
        BOTH,
        Ready::by_name("circulation").unwrap().definition,
        &period,
    ))
    .unwrap();
    let mut ready = BTreeMap::new();
    for line in &page.lines {
        for (kind, cell) in page.heads.iter().zip(&line[3..]) {
            let count = number(cell.as_ref());
            if count > 0 {
                let place = [&line[0], &line[1]].map(|name| text(name.as_ref()));
                ready.insert((place.to_vec(), number(kind.as_ref())), count);
            }
        }
    }
    let mut expected = BTreeMap::new();
    let given = ("2024-03-01", "2024-03-10", None::<i64>, None::<i64>);
    for (place, counts) in fixed(&desk, CIRCULATION, given, 3) {
        // The fixed one is of every branch.
        if place[0] != "North" {
            let kinds = [1, 2, 4].into_iter().zip(counts);
            let some = kinds.filter(|(_, count)| *count > 0);
            expected.extend(some.map(|(kind, count)| ((place.clone(), kind), count)));
        }
    }
    assert_eq!(expected.len(), 5, "{expected:?}");
    assert_eq!(ready, expected);
    let totals = page.totals.unwrap();
    assert_eq!(number(totals[2].as_ref()), expected.values().sum::<i64>());
}

#[test]
fn the_ready_report_of_patrons_has_the_counts_of_the_fixed_one() {
    let desk = library();
    let of = |branches: &[i64]| -> Vec<(String, Vec<i64>)> {
        let picked = branches.iter().copied().map(Given::Number).collect();
        let answers = [picked, day(1)];
        let page = desk
            .answered(
                BOTH,
                Ready::by_name("patrons").unwrap().definition,
                &answers,
            )
            .unwrap();
        (page.lines.iter())
            .map(|line| {
                let counts = [&line[1], &line[2]].map(|cell| number(cell.as_ref()));
                (text(line[0].as_ref()), counts.to_vec())
            })
            .collect()
    };
    for branches in [&[1][..], &[2], &[1, 2]] {
        let mut expected = BTreeMap::new();
        for branch in branches {
            let given = ("2024-03-01", *branch, None::<i64>);
            for (names, counts) in fixed(&desk, PATRONS, given, 2) {
                let sum = expected.entry(names[1].clone()).or_insert([0, 0]);
                *sum = [sum[0] + counts[0], sum[1] + counts[1]];
            }
        }
        let some = of(branches).into_iter().filter(|(_, counts)| counts[0] > 0);
        let ready: BTreeMap<_, _> = some
            .map(|(name, counts)| (name, [counts[0], counts[1]]))
            .collect();
        assert_eq!(ready, expected, "{branches:?}");
    }
    // A category with nobody has its line, and a branch that is not theirs counts for nothing.
    let whole = [("Adult", [3, 1]), ("Child", [1, 1]), ("Staff", [0, 0])];
    assert_eq!(
        of(&[1, 2, 3]),
        whole.map(|(name, counts)| (name.to_owned(), counts.to_vec()))
    );
}

#[test]
fn a_report_by_branch_asks_for_the_permission_of_what_it_counts() {
    let desk = library();
    desk.db
        .execute(
            "DELETE FROM staff_permissions WHERE permission = 'see_patrons'",
            [],
        )
        .unwrap();
    let names = r#"{"version":102,"columns":["branch_name"],"filter":null}"#;
    assert_eq!(desk.answered(BOTH, names, &[]).unwrap().total, 2);
    let registered = r#"{"version":102,"columns":["registered"],"filter":null}"#;
    assert!(matches!(
        desk.answered(BOTH, registered, &[]),
        Err(RunError::Refused(CompileError::Closed {
            permission: Permission::SeePatrons,
            ..
        }))
    ));
}
