// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved reports of the acceptance corpus about loans and patrons, run whole over a small
//! library of fictional patrons (docs/specs/operations/report-acceptance-corpus.md).

use std::collections::BTreeSet;

use elzevir_app::reports::compiler::{Access, Bound, Filled, Given, compile};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::run::{Asked, DEADLINE, RunError};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use jiff::civil::date;
use serde_json::Value;

use super::corpus::ready;
use super::run;

/// Sees patrons and operates the desk of the first branch.
const EAST: i64 = 7;
/// Operates the same desk and does not see patrons.
const DESK: i64 = 8;

/// The day the reports run, a Friday. Of the seven loans of the first branch three are open,
/// two of them made today; the second branch made one that no report of the first may show.
fn library() -> (tempfile::TempDir, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("corpus.db")).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES
            (7, 'east', 'x'), (8, 'desk', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'staff_interface'), (7, 'report_studio'), (7, 'operate_desk'), (7, 'see_patrons'),
            (8, 'staff_interface'), (8, 'report_studio'), (8, 'operate_desk');
         INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1), (8, 1);
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, email, phone, branch_id,
                              category_id, enrolled, expires, anonymized_at) VALUES
            (1, 'P1', 'Fictional', 'Ada', 'ada@example.org', '555-0101', 1, 1,
             '2024-01-10', '2030-01-01', NULL),
            (2, 'P2', 'Imaginary', 'Eva', NULL, NULL, 2, 1, '2023-02-10', '2030-01-01', NULL),
            (3, 'P3', 'Invented', 'Rui', NULL, '555-0103', 1, 1, '2022-05-02', '2030-01-01', NULL),
            (4, 'anon-4', '', NULL, NULL, NULL, 1, 1, '2020-01-10', '2021-01-10',
             '2023-05-05T10:00:00Z');
         INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown,
                                    searchable) VALUES
            (1, 'Course', 3, 0, 0, 0, 0, 0), (2, 'Class', 1, 1, 0, 0, 0, 0);
         INSERT INTO patron_field_options (id, field_id, label, position) VALUES
            (5, 1, 'Letters', 0);
         INSERT INTO patron_field_values (id, patron_id, field_id, option_id, text) VALUES
            (1, 1, 1, 5, NULL), (2, 1, 2, NULL, '8B'), (3, 2, 2, NULL, '9A'), (4, 2, 2, NULL, '9C');
         INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Lima, Ada'), (2, 1, 'Souza, Rui');
         INSERT INTO works (id, title) VALUES (100, 'Rios'), (101, 'Cantos');
         INSERT INTO contributions (work_id, position, agent_id, is_primary) VALUES
            (100, 0, 1, 1), (101, 0, 2, 1);
         INSERT INTO instances (id, work_id, title) VALUES
            (200, 100, 'Rios'), (201, 101, 'Cantos');
         DELETE FROM item_status_names;
         INSERT INTO item_status_names (kind, number, label) VALUES ('withdrawn', 1, 'Worn out');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            withdrawn) VALUES
            (1, 200, 'A1', 1, 1, 1, 0), (2, 200, 'A2', 2, 1, 1, 1),
            (3, 201, 'B1', 1, 1, 1, 0), (4, 201, 'B2', 2, 2, 1, 0);
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (20, 1, 1, 1, '2026-03-13T09:00:00-04:00', '2026-03-27T23:59:00-04:00', 0),
            (21, 2, 2, 1, '2026-02-27T09:00:00-04:00', '2026-03-13T23:59:00-04:00', 0),
            (22, 3, 3, 1, '2026-03-13T10:30:00-04:00', '2026-03-13T23:59:00-04:00', 1),
            (23, 4, 2, 2, '2026-03-13T11:00:00-04:00', '2026-03-13T23:59:00-04:00', 0);
         INSERT INTO returned_loans (id, item_id, patron_id, branch_id, issued_at, due, on_site,
                returned_at, return_branch_id, category_id, loan_id) VALUES
            (1, 1, 1, 1, '2026-03-02T09:00:00-04:00', '2026-03-09T23:59:00-04:00', 0,
             '2026-03-11T15:00:00-04:00', 1, 1, 11),
            (2, 3, 3, 1, '2026-03-07T09:00:00-04:00', '2026-03-20T23:59:00-04:00', 0,
             '2026-03-11T16:00:00-04:00', 1, 1, 12),
            (3, 2, 1, 1, '2026-03-02T12:00:00-04:00', '2026-03-16T23:59:00-04:00', 0,
             '2026-03-03T08:00:00-04:00', 1, 1, 13),
            (4, 90, NULL, 1, '2025-01-09T10:00:00-05:00', '2025-01-23T23:59:00-05:00', 0,
             '2025-01-10T10:00:00-05:00', 1, 1, 14);
         INSERT INTO loan_renewals (loan_id, item_id, branch_id, renewed_at, channel) VALUES
            (21, 2, 1, '2026-03-06T09:00:00-04:00', 1), (12, 3, 1, '2026-03-10T03:00:00-04:00', 4),
            (23, 4, 2, '2026-03-13T12:00:00-04:00', 1), (14, 90, 1, '2025-01-09T11:00:00-05:00', NULL);
         UPDATE loan_renewals SET counted_id = branch_id;",
    )
    .unwrap();
    for (instance, class) in [(200, "Text"), (201, "Audio")] {
        let described = Description {
            classes: vec![class.to_owned()],
            statements: Vec::new(),
        };
        let work = EntityRef {
            entity: EntityKind::Work,
            id: instance - 100,
        };
        crate::statements::store_description(&db, work, &described).unwrap();
    }
    (dir, db)
}

fn run_as(
    dir: &tempfile::TempDir,
    operator: i64,
    body: &Value,
    answers: &[Given],
) -> Result<Vec<String>, RunError> {
    let report = open(&body.to_string()).unwrap();
    let answers: Vec<_> = answers.iter().map(|given| vec![given.clone()]).collect();
    let asked = Asked {
        filled: Filled {
            report: &report,
            answers: &answers,
            today: date(2026, 3, 13),
            funds: elzevir_domain::acquisitions::totals::FundValues::default(),
        },
        skip: 0,
        most: 200,
    };
    let mut reader = crate::schema::open_reader(&dir.path().join("corpus.db")).unwrap();
    let page = run::page(&mut reader, StaffId(operator), asked, DEADLINE)?;
    assert_eq!(page.total, page.lines.len() as u64);
    let cell = |cell: &Option<Cell>| match cell {
        None => "-".to_owned(),
        Some(Cell::Integer(number)) => number.to_string(),
        Some(Cell::Text(text)) => text.clone(),
        Some(other) => format!("{other:?}"),
    };
    Ok((page.lines.iter())
        .map(|line| line.iter().map(cell).collect::<Vec<_>>().join(" | "))
        .collect())
}

fn sheet(body: &Value, answers: &[Given]) -> Vec<String> {
    let (dir, _db) = library();
    run_as(&dir, EAST, body, answers).unwrap()
}

#[test]
fn c_03_lists_the_open_loans_with_an_additional_field_of_the_patron() {
    // Eva is registered at the other branch, and this desk lent to her: her fields come with
    // her. One that repeats shows each of its values.
    assert_eq!(
        sheet(&ready("open-loans-with-field"), &[Given::Number(2)]),
        [
            "Invented, Rui | P3 | 555-0103 | - | 2026-03-13 | 2026-03-13 | Cantos | B1 | 3 | -",
            "Fictional, Ada | P1 | 555-0101 | 8B | 2026-03-13 | 2026-03-27 | Rios | A1 | 1 | -",
            "Imaginary, Eva | P2 | - | 9A; 9C | 2026-02-27 | 2026-03-13 | Rios | A2 | 1 | Worn out",
        ]
    );
    // The value of a field with a list is the name of the option.
    let course = sheet(&ready("open-loans-with-field"), &[Given::Number(1)]);
    assert!(course[1].contains("| Letters |"), "{course:?}");
}

#[test]
fn the_additional_fields_on_their_own_are_of_the_patrons_of_the_branch() {
    let body = serde_json::json!({
        "version": 2, "entity": "patron_field_value",
        "show": {"rows": {"columns": [
            {"field": "patron.name"}, {"field": "field"}, {"field": "value"}
        ]}}
    });
    let (dir, _db) = library();
    assert_eq!(
        run_as(&dir, EAST, &body, &[]).unwrap(),
        [
            "Fictional, Ada | Course | Letters",
            "Fictional, Ada | Class | 8B"
        ]
    );
    assert!(run_as(&dir, DESK, &body, &[]).is_err());
}

/// docs/specs/circulation/patron-attributes.md, item 30.
#[test]
fn sensitive_data_is_a_list_of_its_own_for_who_may_see_it() {
    let (dir, db) = library();
    db.execute_batch("UPDATE patron_fields SET purpose = 'To plan the rooms' WHERE id = 2")
        .unwrap();
    let of = |entity: &str| {
        let body = serde_json::json!({
            "version": 2, "entity": entity,
            "show": {"rows": {"columns": [
                {"field": "patron.name"}, {"field": "field"}, {"field": "value"}
            ]}}
        });
        run_as(&dir, EAST, &body, &[])
    };
    let open = ["Fictional, Ada | Course | Letters"];
    assert_eq!(of("patron_field_value").unwrap(), open);
    assert!(of("patron_sensitive_value").is_err());

    // A list of a patron's fields inside another report does not have it either.
    let listed = run_as(
        &dir,
        EAST,
        &ready("open-loans-with-field"),
        &[Given::Number(2)],
    );
    assert!(listed.unwrap().iter().all(|line| !line.contains("8B")));

    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (?1, 'sensitive_patron_data')",
        [EAST],
    )
    .unwrap();
    let covered = ["Fictional, Ada | Class | 8B"];
    assert_eq!(of("patron_sensitive_value").unwrap(), covered);
    assert_eq!(of("patron_field_value").unwrap(), open);
}

#[test]
fn c_04_lists_the_patrons_by_enrolment() {
    assert_eq!(
        sheet(&ready("patrons-by-enrolment"), &[]),
        [
            "2022-05-02 | Invented, Rui | Adult | - | 555-0103 | P3",
            "2024-01-10 | Fictional, Ada | Adult | ada@example.org | 555-0101 | P1",
        ]
    );
}

#[test]
fn c_08_ranks_every_title_by_its_returned_loans() {
    assert_eq!(
        sheet(&ready("titles-by-loans"), &[]),
        ["100 | Rios | 2", "101 | Cantos | 1"]
    );
}

#[test]
fn c_09_lists_the_returned_loans_the_latest_return_first() {
    assert_eq!(
        sheet(&ready("returned-loans"), &[]),
        [
            "2026-03-11T16:00:00 | Cantos | Souza, Rui | B1 | P3 | Invented, Rui",
            "2026-03-11T15:00:00 | Rios | Lima, Ada | A1 | P1 | Fictional, Ada",
            "2026-03-03T08:00:00 | Rios | Lima, Ada | A2 | P1 | Fictional, Ada",
            "2025-01-10T10:00:00 | - | - | - | - | -",
        ]
    );
}

#[test]
fn c_10_lists_the_latest_renewals() {
    // One of an open loan, one of a loan that ended, and one of a loan that lost its patron.
    assert_eq!(
        sheet(&ready("latest-renewals"), &[]),
        [
            "2026-03-10T03:00:00 | Cantos | B1 | P3 | Invented, Rui",
            "2026-03-06T09:00:00 | Rios | A2 | P2 | Imaginary, Eva",
            "2025-01-09T11:00:00 | - | - | - | -",
        ]
    );
}

#[test]
fn c_11_lists_open_and_returned_loans_together() {
    assert_eq!(
        sheet(&ready("loan-history"), &[]),
        [
            "Invented, Rui | Cantos | Souza, Rui | B1 | 2026-03-13 | 2026-03-13 | - | East | East | 0 | 1",
            "Fictional, Ada | Rios | Lima, Ada | A1 | 2026-03-13 | 2026-03-27 | - | East | East | 0 | 1",
            "Invented, Rui | Cantos | Souza, Rui | B1 | 2026-03-07 | 2026-03-20 | 2026-03-11 | East | East | 0 | 0",
            "Fictional, Ada | Rios | Lima, Ada | A2 | 2026-03-02 | 2026-03-16 | 2026-03-03 | East | West | 0 | 0",
            "Fictional, Ada | Rios | Lima, Ada | A1 | 2026-03-02 | 2026-03-09 | 2026-03-11 | East | East | 2 | 0",
            "Imaginary, Eva | Rios | Lima, Ada | A2 | 2026-02-27 | 2026-03-13 | - | East | West | 0 | 1",
            "- | - | - | - | 2025-01-09 | 2025-01-23 | 2025-01-10 | East | - | 0 | 0",
        ]
    );
}

#[test]
fn c_12_ranks_the_patrons_by_their_returned_loans() {
    assert_eq!(
        sheet(&ready("patrons-by-loans"), &[]),
        ["1 | Fictional, Ada | 2", "3 | Invented, Rui | 1"]
    );
}

#[test]
fn c_19_counts_the_checkouts_of_each_day_from_monday_to_friday() {
    // Friday the 6th had none and the 7th was a Saturday.
    let period = [date(2026, 3, 1), date(2026, 3, 13)].map(Given::Day);
    assert_eq!(
        sheet(&ready("checkouts-by-day"), &period),
        ["2026-03-02 | 1 | 2", "2026-03-13 | 5 | 2"]
    );
}

#[test]
fn c_20_and_c_26_rank_the_titles_with_the_most_open_loans() {
    assert_eq!(
        sheet(&ready("titles-on-loan"), &[]),
        ["100 | Rios | 2", "101 | Cantos | 1"]
    );
    assert_eq!(
        sheet(&ready("titles-on-loan-with-author"), &[]),
        [
            "100 | Rios | Lima, Ada | 2",
            "101 | Cantos | Souza, Rui | 1"
        ]
    );
}

#[test]
fn c_25_c_27_and_c_28_list_what_is_due_or_was_lent_today() {
    let ada = "Fictional, Ada | P1 | Rios | A1 | 2026-03-13T09:00:00";
    let rui = "Invented, Rui | P3 | Cantos | B1 | 2026-03-13T10:30:00";
    assert_eq!(
        sheet(&ready("due-today"), &[]),
        [rui, "Imaginary, Eva | P2 | Rios | A2 | 2026-02-27T09:00:00"]
    );
    assert_eq!(sheet(&ready("lent-today"), &[]), [rui, ada]);
    // Audio.
    assert_eq!(
        sheet(&ready("lent-today-by-material"), &[Given::Number(3)]),
        [rui]
    );
}

/// Every report here with answers to its questions, and whether it names patrons.
fn every() -> Vec<(Value, Vec<Given>, bool)> {
    let days = [date(2026, 3, 1), date(2026, 3, 13)].map(Given::Day);
    vec![
        (ready("open-loans"), Vec::new(), true),
        (ready("open-loans-with-field"), vec![Given::Number(2)], true),
        (ready("patrons-by-enrolment"), Vec::new(), true),
        (ready("titles-by-loans"), Vec::new(), false),
        (ready("returned-loans"), Vec::new(), true),
        (ready("latest-renewals"), Vec::new(), true),
        (ready("loan-history"), Vec::new(), true),
        (ready("patrons-by-loans"), Vec::new(), true),
        (ready("checkouts-by-day"), days.to_vec(), false),
        (ready("titles-on-loan"), Vec::new(), false),
        (ready("due-today"), Vec::new(), true),
        (ready("titles-on-loan-with-author"), Vec::new(), false),
        (ready("lent-today"), Vec::new(), true),
        (
            ready("lent-today-by-material"),
            vec![Given::Number(3)],
            true,
        ),
    ]
}

#[test]
fn the_reports_with_patrons_are_refused_without_the_permission_and_the_others_run() {
    let (dir, _db) = library();
    for (body, answers, with_patrons) in every() {
        let seen = run_as(&dir, DESK, &body, &answers);
        if with_patrons {
            assert!(seen.is_err(), "{body}");
        } else {
            let lines = run_as(&dir, EAST, &body, &answers).unwrap();
            assert_eq!(seen.unwrap(), lines, "{body}");
        }
    }
}

#[test]
fn each_report_reads_the_loans_first_and_finds_the_rest_by_an_index() {
    let (_dir, db) = library();
    run::lend(&db).unwrap();
    let permissions = BTreeSet::from(Permission::ALL);
    for (body, answers, _) in every() {
        let report = open(&body.to_string()).unwrap();
        let answers: Vec<_> = answers.into_iter().map(|given| vec![given]).collect();
        let access = Access {
            branches: &[BranchId(1)],
            permissions: &permissions,
            funds: &[],
        };
        let filled = Filled {
            report: &report,
            answers: &answers,
            today: date(2026, 3, 13),
            funds: elzevir_domain::acquisitions::totals::FundValues::default(),
        };
        let page = compile(filled, access).unwrap().lines(0, 50);
        let values = page.values.into_iter().map(|value| match value {
            Bound::Integer(number) => rusqlite::types::Value::Integer(number),
            Bound::Text(text) => rusqlite::types::Value::Text(text),
        });
        let steps: Vec<String> = db
            .prepare(&format!("EXPLAIN QUERY PLAN {}", page.sql))
            .unwrap()
            .query_map(rusqlite::params_from_iter(values), |row| row.get(3))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        // An index built for one run would read every loan again.
        let built = steps.iter().any(|step| step.contains("AUTOMATIC"));
        assert!(!built, "{body}\n{steps:#?}");
        // Only the rows the report is of are read from end to end: whatever they lead to is
        // found. The branches and the texts of one patron are read from the list they are in.
        let of_the_report = |step: &String| {
            let loans = ["loans", "returned_loans", "loan_renewals", "local_uses"];
            let others = ["t1", "json_each", "(subquery-3)"];
            step.split(' ')
                .any(|word| loans.contains(&word) || others.contains(&word))
        };
        let whole: Vec<_> = (steps.iter())
            .filter(|step| step.starts_with("SCAN") && !of_the_report(step))
            .collect();
        assert!(whole.is_empty(), "{body}\n{steps:#?}");
        let of_days = body.to_string().contains("\"issued_on\",\"is\"");
        if of_days {
            let found = |table: &str| {
                let start = format!("SEARCH {table} USING INDEX");
                steps.iter().any(|step| step.starts_with(&start))
            };
            assert!(
                found("loans") && found("returned_loans"),
                "{body}\n{steps:#?}"
            );
        }
    }
}
