// SPDX-License-Identifier: GPL-3.0-or-later
//! Patrons in a report (docs/specs/operations/reports.md, "Patrons in a report"), run as the
//! Studio runs them.

use elzevir_app::reports::compiler::{CompileError, Filled};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::run::{Asked, DEADLINE, Piece, ReportPage, RunError};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::{Permission, StaffId};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::run::{page, visit};

/// Sees patrons and operates the desk, with the first branch granted.
const EAST: i64 = 7;
/// Operates the desk and does not see patrons.
const DESK: i64 = 8;

/// Ada and Rui are registered at the first branch, Eva at the second. The first branch lent to
/// Ada and to Eva. The record of number 4 was anonymized, and its columns still hold a text, as
/// if the anonymization had missed them.
fn library() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
         INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'east', 'x'), (8, 'desk', 'x');
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, permission FROM staff_accounts,
                (SELECT 'staff_interface' AS permission UNION SELECT 'report_studio'
                 UNION SELECT 'operate_desk' UNION SELECT 'report_export');
         INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'see_patrons');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1), (8, 1);
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12),
            (2, 'Child', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, preferred_name, phone, branch_id, category_id,
                              enrolled, expires, anonymized_at) VALUES
            (1, 'P1', 'Fictional', 'Ada', NULL, '555-0101', 1, 1, '2024-01-10', '2030-01-01', NULL),
            (2, 'P2', 'Imaginary', 'Evangeline', 'Eva', NULL, 2, 2, '2024-02-10', '2030-01-01', NULL),
            (3, 'P3', 'Fictional', '', NULL, '', 1, 2, '2023-01-10', '2024-01-10', NULL),
            (4, 'anon-4', 'Leftover', 'Name', 'Called', '555-0104', 1, 1, '2020-01-10', '2021-01-10',
             '2023-05-05T10:00:00Z');
         INSERT INTO works (id, title) VALUES (1, 'Tides');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Tides');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
            VALUES (1, 1, 'A1', 1, 1, 1), (2, 1, 'A2', 1, 1, 1), (3, 1, 'A3', 1, 1, 1);
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (20, 1, 1, 1, '2024-03-10T09:00:00-04:00', '2024-03-24T23:59:00-04:00', 0),
            (21, 2, 2, 1, '2024-03-10T09:00:00-04:00', '2024-03-24T23:59:00-04:00', 0),
            (22, 3, 1, 2, '2024-03-11T09:00:00-04:00', '2024-03-25T23:59:00-04:00', 0);
         INSERT INTO returned_loans (id, item_id, patron_id, branch_id, issued_at, due, on_site,
                returned_at, return_branch_id, category_id, loan_id) VALUES
            (1, 1, NULL, 1, '2024-01-09T10:00:00-05:00', '2024-01-23T23:59:00-05:00', 0,
             '2024-01-10T10:00:00-05:00', 1, 1, 12);",
    )
    .unwrap();
    (dir, db)
}

fn ask(dir: &tempfile::TempDir, operator: i64, body: &Value) -> Result<ReportPage, RunError> {
    let report = open(&body.to_string()).unwrap();
    let mut reader = crate::schema::open_reader(&dir.path().join("elzevir.db")).unwrap();
    let filled = Filled {
        report: &report,
        answers: &[],
        today: jiff::civil::date(2024, 3, 15),
    };
    let asked = Asked {
        filled,
        skip: 0,
        most: 200,
    };
    let read = page(&mut reader, StaffId(operator), asked, DEADLINE);
    // A file reads the same lines, and is refused for the same reason.
    let mut pieces = Vec::new();
    let file = visit(
        &mut reader,
        StaffId(operator),
        filled,
        DEADLINE,
        &mut |piece| {
            pieces.push(piece);
            std::ops::ControlFlow::Continue(())
        },
    );
    match (&read, file) {
        (Ok(page), Ok(whole)) => {
            let mut same = vec![Piece::Heads(page.heads.clone())];
            same.extend(page.lines.iter().cloned().map(Piece::Line));
            assert_eq!((same, &page.personal), (pieces, &whole.personal));
        }
        (Err(read), Err(file)) => assert_eq!(*read, file),
        (read, file) => panic!("{read:?}, {file:?}"),
    }
    read
}

/// Each line as its cells, `-` for one with no value.
fn lines(page: ReportPage) -> Vec<String> {
    page.lines
        .into_iter()
        .map(|line| {
            let cells = line
                .into_iter()
                .map(|cell| cell.map_or_else(|| "-".to_owned(), |cell| cell.to_string()));
            cells.collect::<Vec<_>>().join(" | ")
        })
        .collect()
}

fn rows(entity: &str, columns: &[&str]) -> Value {
    let columns: Vec<_> = (columns.iter())
        .map(|field| json!({ "field": field }))
        .collect();
    json!({"version": 2, "entity": entity, "show": {"rows": {"columns": columns}}})
}

#[test]
fn the_name_of_a_patron_over_a_column_is_said_to_be_read_even_when_no_row_has_one() {
    let (dir, _db) = library();
    let of_item = |item: i64| {
        json!({
            "version": 2, "entity": "loan",
            "show": {"summary": {"groups": [{"field": "open"}], "across": "patron.name",
                                 "measures": [{"of": {"count": "id"}}]}},
            "filter": {"where": {"field": "item.id", "is": {"one_of": [{"number": item}]}}}
        })
    };
    let lent = ask(&dir, EAST, &of_item(1)).unwrap();
    // The loan of the anonymized patron has a column of its own, with no name.
    let name = Cell::Text("Fictional, Ada".to_owned());
    assert_eq!(lent.heads, [None, Some(name)]);
    assert_eq!(lent.personal, ["name"]);
    let none = ask(&dir, EAST, &of_item(99)).unwrap();
    assert_eq!((none.heads.len(), none.total), (0, 0));
    assert_eq!(none.personal, ["name"]);
    // Whoever may not see patrons gets no column either.
    assert!(ask(&dir, DESK, &of_item(1)).is_err());
}

#[test]
fn patrons_are_those_of_the_branches_and_an_anonymized_one_shows_nothing_personal() {
    let (dir, _db) = library();
    let columns = [
        "id",
        "name",
        "first_name",
        "card_number",
        "phone",
        "category",
        "enrolled_on",
        "open_loan_count",
        "anonymized",
        "branch.name",
    ];
    let page = ask(&dir, EAST, &rows("patron", &columns)).unwrap();
    assert_eq!(page.branches, Some(vec!["East".to_owned()]));
    assert_eq!(
        page.personal,
        ["name", "first_name", "card_number", "phone"]
    );
    assert_eq!(
        lines(page),
        [
            // Every branch counts: the second lent one of the two.
            "1 | Fictional, Ada | Ada | P1 | 555-0101 | Adult | 2024-01-10 | 2 | 0 | East",
            "3 | Fictional | - | P3 | - | Child | 2023-01-10 | 0 | 0 | East",
            "4 | - | - | - | - | Adult | 2020-01-10 | 0 | 1 | East",
        ]
    );
    // What is left in the columns of an anonymized record is found by no filter either.
    for (field, text) in [("card_number", "anon-4"), ("surname", "Leftover")] {
        let mut body = rows("patron", &["id"]);
        body["filter"] = json!({"where": {"field": field, "is": {"equal": {"text": text}}}});
        assert_eq!(ask(&dir, EAST, &body).unwrap().total, 0, "{field}");
    }
}

#[test]
fn a_loan_shows_its_patron_wherever_they_are_registered() {
    let (dir, _db) = library();
    let of_loans = rows("loan", &["id", "patron.name", "patron.branch.name"]);
    assert_eq!(
        lines(ask(&dir, EAST, &of_loans).unwrap()),
        [
            // Nobody asked to keep this one, so it lost its patron when it came back.
            "12 | - | -",
            "20 | Fictional, Ada | East",
            "21 | Imaginary, Eva | West",
        ]
    );
    // From the patron, only the loans of the branches: the third was made at the other one.
    let mut lent = rows("patron", &["id"]);
    lent["filter"] = json!({"some": {"of": "loans", "where":
        {"where": {"field": "branch.name", "is": {"equal": {"text": "West"}}}}}});
    assert_eq!(ask(&dir, EAST, &lent).unwrap().total, 0);
}

#[test]
fn without_the_permission_there_is_no_patron_in_a_report() {
    let (dir, db) = library();
    let number = rows("loan", &["id", "category"]);
    let page = ask(&dir, DESK, &number).unwrap();
    assert!(page.total == 3 && page.personal.is_empty());
    for body in [
        rows("patron", &["id"]),
        rows("loan", &["patron.category"]),
        rows("loan", &["patron.name"]),
    ] {
        let refused = ask(&dir, DESK, &body).unwrap_err();
        assert!(
            matches!(
                refused,
                RunError::Refused(
                    CompileError::Closed {
                        permission: Permission::SeePatrons,
                        ..
                    } | CompileError::Forbidden {
                        permission: Permission::SeePatrons,
                        ..
                    }
                )
            ),
            "{refused:?}"
        );
    }
    // Given now, it counts from the next run.
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'see_patrons')",
        [],
    )
    .unwrap();
    let named = ask(&dir, DESK, &rows("loan", &["patron.name"])).unwrap();
    assert_eq!(named.personal, ["name"]);
}
