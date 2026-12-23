// SPDX-License-Identifier: GPL-3.0-or-later
//! Accounts in a report (docs/specs/operations/reports.md, "Accounts in a report"), run as the
//! Studio runs them, against the table that holds them.

use elzevir_app::accounts::LineKind;
use elzevir_app::reports::run::RunError;
use elzevir_app::reports::studio::Cell;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::patron_tests::{DESK, EAST, ask, library, lines, rows};

/// Ada owes at both branches and has paid a part, Eva, of the second branch, owes at each, and
/// the last line has no branch, as one brought from another system.
fn accounts() -> (tempfile::TempDir, Connection) {
    let (dir, db) = library();
    db.execute_batch(
        "INSERT INTO account_lines (id, patron_id, debit_type, credit_type, status, amount,
                                    outstanding, item_id, branch_id, created_at, updated_at) VALUES
            (1, 1, 'OVERDUE', NULL, 'RETURNED', 1001, 501, 1, 1, '2024-03-01T23:30:00-05:00',
             '2024-03-02T09:00:00-05:00'),
            (2, 1, 'LOST', NULL, NULL, 2999, 2999, 99, 2, '2024-03-02T10:00:00-05:00',
             '2024-03-02T10:00:00-05:00'),
            (3, 1, NULL, 'PAYMENT', NULL, -500, 0, NULL, 1, '2024-03-02T09:00:00-05:00',
             '2024-03-02T09:00:00-05:00'),
            (4, 2, 'MANUAL', NULL, NULL, 10, 10, NULL, 1, '2024-03-03T09:00:00-05:00',
             '2024-03-03T09:00:00-05:00'),
            (5, 2, 'MANUAL', NULL, NULL, 7000, 7000, NULL, 2, '2024-03-03T09:00:00-05:00',
             '2024-03-03T09:00:00-05:00'),
            (6, 2, NULL, 'CREDIT', 'VOID', -30, 0, NULL, 1, '2024-03-04T09:00:00-05:00',
             '2024-03-04T09:30:00-05:00'),
            (7, 3, NULL, 'CREDIT', NULL, -200, -200, NULL, 1, '2024-03-04T09:00:00-05:00',
             '2024-03-04T09:00:00-05:00'),
            (8, 3, 'NEW_CARD', NULL, NULL, 105, 105, NULL, NULL, '2024-03-05T09:00:00-05:00',
             '2024-03-05T09:00:00-05:00');",
    )
    .unwrap();
    (dir, db)
}

#[test]
fn a_line_is_of_its_branch_and_of_the_one_of_the_patron() {
    let (dir, _db) = accounts();
    let columns = [
        "id",
        "debit",
        "kind",
        "void",
        "amount",
        "outstanding",
        "owed",
        "created_on",
        "item.barcode",
        "branch.name",
    ];
    assert_eq!(
        lines(ask(&dir, DESK, &rows("account_line", &columns)).unwrap()),
        [
            "1 | 1 | 7 | 0 | 1001 | 501 | 501 | 2024-03-01 | A1 | East",
            // Made at the other branch, for a patron of this one. Its Item is gone.
            "2 | 1 | 4 | 0 | 2999 | 2999 | 2999 | 2024-03-02 | - | West",
            "3 | 0 | 108 | 0 | -500 | 0 | 0 | 2024-03-02 | - | East",
            "4 | 1 | 5 | 0 | 10 | 10 | 10 | 2024-03-03 | - | East",
            "6 | 0 | 103 | 1 | -30 | 0 | 0 | 2024-03-04 | - | East",
            // A credit with money left does not make another debt smaller.
            "7 | 0 | 103 | 0 | -200 | -200 | 0 | 2024-03-04 | - | East",
            "8 | 1 | 6 | 0 | 105 | 105 | 105 | 2024-03-05 | - | -",
        ]
    );
}

/// Entry C-22 of the acceptance corpus: the 50 patrons who owe the most.
fn c_22() -> Value {
    json!({
        "version": 2, "entity": "account_line",
        "show": {"summary": {
            "groups": [{"field": "patron.name"}, {"field": "patron.card_number"}],
            "measures": [{"of": {"sum": "owed"}}],
            "order": [{"by": {"measure": {"sum": "owed"}}, "descending": true}]
        }},
        "filter": {"where": {"field": "owed", "is": {"more": {"amount": 0}}}},
        "limit": 50
    })
}

/// In cents from the table to the report.
#[test]
fn the_patrons_who_owe_the_most_add_up_to_the_lines() {
    let (dir, db) = accounts();
    let owing = |operator| lines(ask(&dir, operator, &c_22()).unwrap());
    let of_east = [
        "Fictional, Ada | P1 | 3500",
        "Fictional | P3 | 105",
        "Imaginary, Eva | P2 | 10",
    ];
    assert_eq!(owing(EAST), of_east);
    db.execute("INSERT INTO report_branch_grants VALUES (7, 2)", [])
        .unwrap();
    let everyone = [
        "Imaginary, Eva | P2 | 7010",
        "Fictional, Ada | P1 | 3500",
        "Fictional | P3 | 105",
    ];
    assert_eq!(owing(EAST), everyone);
    let total = json!({
        "version": 2, "entity": "account_line",
        "show": {"summary": {"measures": [{"of": {"sum": "owed"}}, {"of": {"sum": "amount"}}]}}
    });
    let counted = |sql: &str| -> i64 { db.query_row(sql, [], |row| row.get(0)).unwrap() };
    let owed = "SELECT sum(outstanding) FROM account_lines WHERE debit_type IS NOT NULL";
    let sums = ask(&dir, EAST, &total).unwrap().lines;
    let expected = [owed, "SELECT sum(amount) FROM account_lines"];
    assert_eq!(
        sums,
        [expected.map(|sql| Some(Cell::Integer(counted(sql))))]
    );
    // The names need the permission that sees patrons, the sums do not.
    let refused = ask(&dir, DESK, &c_22()).unwrap_err();
    assert!(matches!(refused, RunError::Refused(_)), "{refused:?}");
    assert_eq!(lines(ask(&dir, DESK, &total).unwrap()), ["3615 | 3385"]);
}

/// What a period received by each method, whatever the register offers today.
#[test]
fn what_was_received_adds_up_by_the_name_of_its_method() {
    let (dir, db) = accounts();
    db.execute_batch(
        "INSERT INTO account_lines (id, patron_id, credit_type, amount, outstanding, branch_id,
                                    created_at, updated_at, payment_method) VALUES
            (90, 1, 'PAYMENT', -250, 0, 1, '2024-03-05T09:00:00-05:00',
             '2024-03-05T09:00:00-05:00', 'Pix'),
            (91, 2, 'PAYMENT', -100, 0, 1, '2024-03-06T09:00:00-05:00',
             '2024-03-06T09:00:00-05:00', 'Pix'),
            (92, 2, 'PAYMENT', -40, 0, 1, '2024-03-06T10:00:00-05:00',
             '2024-03-06T10:00:00-05:00', 'Cash');",
    )
    .unwrap();
    let received = json!({
        "version": 2, "entity": "account_line",
        "show": {"summary": {"groups": [{"field": "payment_method"}],
                             "measures": [{"of": {"sum": "amount"}}]}},
        "filter": {"where": {"field": "kind", "is": {"equal": {"number": 108}}}}
    });
    assert_eq!(
        lines(ask(&dir, DESK, &received).unwrap()),
        ["- | -500", "Cash | -40", "Pix | -350"]
    );
}

#[test]
fn each_type_of_line_has_the_number_its_name_has() {
    let (dir, db) = library();
    let kinds: Vec<_> = LineKind::all().collect();
    for (id, kind) in (1_i64..).zip(&kinds) {
        let (debit, credit) = match kind {
            LineKind::Debit(debit) => (Some(debit.code()), None),
            LineKind::Credit(credit) => (None, Some(credit.code())),
        };
        db.execute(
            "INSERT INTO account_lines (id, patron_id, debit_type, credit_type, amount,
                                        outstanding, branch_id, created_at, updated_at)
             VALUES (?1, 1, ?2, ?3, 1, 1, 1, '2024-03-01', '2024-03-01')",
            rusqlite::params![id, debit, credit],
        )
        .unwrap();
    }
    let read = lines(ask(&dir, EAST, &rows("account_line", &["kind"])).unwrap());
    let numbers: Vec<_> = kinds.iter().map(|kind| kind.number().to_string()).collect();
    assert_eq!(read, numbers);
    // One this version does not know is not given another's name.
    db.execute(
        "UPDATE account_lines SET debit_type = 'OTHER' WHERE id = 1",
        [],
    )
    .unwrap();
    let unknown: Value = json!({"where": {"field": "kind", "is": "missing"}});
    let mut body = rows("account_line", &["id"]);
    body["filter"] = unknown;
    assert_eq!(lines(ask(&dir, EAST, &body).unwrap()), ["1"]);
}
