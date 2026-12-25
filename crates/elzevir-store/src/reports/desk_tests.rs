// SPDX-License-Identifier: GPL-3.0-or-later
//! Lost Items, desk exceptions, and sign-ins to the OPAC as rows of a report
//! (docs/specs/operations/reports.md, "Desk exceptions and OPAC sign-ins in a report"), run as
//! the Studio runs them, against the tables that hold them.

use elzevir_app::reports::compiler::{CompileError, Given};
use elzevir_app::reports::model::{EntityId, Exposure};
use elzevir_app::reports::ready::Ready;
use elzevir_app::reports::run::RunError;
use elzevir_app::staff::Permission;
use jiff::civil::date;
use serde_json::{Value, json};

use super::loan_tests::{BOTH, CATALOGER, Desk, WEST, desk, rows};

/// The desk of the tests of loans, with exceptions at each branch, one of an Item that is gone
/// and by an account that is gone, and with sign-ins of two days.
fn library() -> Desk {
    let desk = desk();
    desk.db
        .execute_batch(
            "INSERT INTO desk_exception_reasons (id, name, retired) VALUES
                (1, 'Course reading', 0), (2, 'Head of the desk', 1);
             INSERT INTO desk_exceptions (id, kind, item_id, branch_id, staff_id, reason_id,
                                          opened_at) VALUES
                (1, 1, 1, 1, 7, 1, '2024-03-10T09:05:07-04:00[America/New_York]'),
                (2, 3, 1, 2, 8, 2, '2024-03-12T23:30:00-04:00[America/New_York]'),
                (3, 1, 99, 1, NULL, NULL, '2024-03-01T10:00:00-05:00[America/New_York]'),
                (4, 1, 3, 3, 7, 1, '2024-03-10T10:00:00-04:00[America/New_York]');
             INSERT INTO opac_sign_ins (day, branch_id, category_id, sign_ins) VALUES
                ('2024-03-10', 1, 1, 4), ('2024-03-10', 1, 2, 2), ('2024-03-11', 1, 1, 3),
                ('2024-03-10', 2, 1, 1), ('2024-03-10', 3, 1, 9), ('2024-02-10', 2, 1, 5);
             UPDATE items SET lost = 1, lost_on = '2024-03-05', replacement_price_cents = 4550
                WHERE id = 1;
             UPDATE items SET lost = 1, lost_on = '2024-01-05', replacement_price_cents = 1000
                WHERE id = 3;
             UPDATE items SET lost = 1, lost_on = '2024-02-05' WHERE id = 4;",
        )
        .unwrap();
    desk
}

fn period() -> [Vec<Given>; 2] {
    [date(2024, 3, 1), date(2024, 3, 31)].map(|day| vec![Given::Day(day)])
}

/// A ready report as its cells, `-` for one with no value.
fn ready(desk: &Desk, operator: i64, report: &str, answers: &[Vec<Given>]) -> Vec<String> {
    let page = desk
        .answered(
            operator,
            Ready::by_name(report).unwrap().definition,
            answers,
        )
        .unwrap();
    (page.lines.iter())
        .map(|line| {
            let cells = line.iter().map(|cell| {
                cell.as_ref()
                    .map_or_else(|| "-".to_owned(), ToString::to_string)
            });
            cells.collect::<Vec<_>>().join(" ")
        })
        .collect()
}

#[test]
fn an_exception_says_what_the_desk_did_and_never_for_whom() {
    let desk = library();
    let mut shown = rows(
        "desk_exception",
        &[
            "kind",
            "opened_on",
            "opened_at",
            "reason",
            "branch.name",
            "item.barcode",
        ],
        Value::Null,
    );
    shown["show"]["rows"]["order"] = json!([{"by": "opened_at"}]);
    assert_eq!(
        desk.lines(BOTH, &shown),
        [
            "1 2024-03-01 2024-03-01T10:00:00 - East -",
            "1 2024-03-10 2024-03-10T09:05:07 Course reading East A1",
            "3 2024-03-12 2024-03-12T23:30:00 Head of the desk West A1",
        ]
    );
    // The branches of the operator, as a loan.
    assert_eq!(
        desk.lines(WEST, &rows("desk_exception", &["branch.name"], Value::Null)),
        ["West"]
    );
    let entity = EntityId::DeskException.entity();
    assert!(!(entity.fields.iter()).any(|field| matches!(field.exposure, Exposure::Personal(_))));
    assert!(!(entity.relations.iter()).any(|relation| relation.target == EntityId::Patron));
}

#[test]
fn the_account_that_opened_an_exception_is_for_whoever_manages_the_accounts() {
    let desk = library();
    let by = rows("desk_exception", &["staff", "opened_on"], Value::Null);
    let refused = desk.answered(BOTH, &by.to_string(), &[]);
    assert!(
        matches!(
            &refused,
            Err(RunError::Refused(CompileError::Forbidden { permission, .. }))
                if *permission == Permission::StaffAccounts
        ),
        "{refused:?}"
    );
    desk.db
        .execute(
            "INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'staff_accounts')",
            [],
        )
        .unwrap();
    let mut lines = desk.lines(BOTH, &by);
    lines.sort();
    assert_eq!(
        lines,
        ["- 2024-03-01", "both 2024-03-10", "west 2024-03-12"]
    );
}

#[test]
fn the_ready_reports_of_the_desk_have_the_counts_of_its_tables() {
    let desk = library();
    // The total, the checkouts, and the renewals of each reason.
    assert_eq!(
        ready(&desk, BOTH, "exceptions", &period()),
        [
            "East - 1 1 0",
            "East Course reading 1 1 0",
            "West Head of the desk 1 0 1",
        ]
    );
    assert_eq!(
        ready(&desk, BOTH, "sign-ins", &period()),
        ["East Adult 7", "East Child 2", "West Adult 1"]
    );
    for entity in ["desk_exception", "opac_sign_ins"] {
        let of = match entity {
            "desk_exception" => "opened_on",
            _ => "day",
        };
        let refused = desk.answered(
            CATALOGER,
            &rows(entity, &[of], Value::Null).to_string(),
            &[],
        );
        assert!(
            matches!(
                &refused,
                Err(RunError::Refused(CompileError::Closed { .. }))
            ),
            "{refused:?}"
        );
    }
}

/// Of every branch, as every report of the collection, and for whoever opens the Studio.
#[test]
fn the_lost_items_equal_their_table() {
    let desk = library();
    let lost: Vec<String> = desk
        .db
        .prepare(
            "SELECT b.name || ' ' || i.lost_on || ' ' || i.lost || ' ' || i.barcode || ' Tides '
                    || coalesce(i.replacement_price_cents, '-')
             FROM items i JOIN branches b ON b.id = i.home_branch
             WHERE i.lost <> 0 ORDER BY b.name, i.lost_on DESC",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(lost.len(), 3);
    assert_eq!(ready(&desk, CATALOGER, "lost", &[]), lost);
    let page = (desk.answered(BOTH, Ready::by_name("lost").unwrap().definition, &[])).unwrap();
    assert!(
        format!("{:?}", page.totals).contains("5550"),
        "{:?}",
        page.totals
    );
}
