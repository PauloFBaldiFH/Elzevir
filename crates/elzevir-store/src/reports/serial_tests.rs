// SPDX-License-Identifier: GPL-3.0-or-later
//! Subscriptions and their issues in a report (docs/specs/operations/reports.md, "Serials in a
//! report"), run as the Studio runs them, against what the Serials screens read.

use std::collections::BTreeMap;

use elzevir_app::reports::compiler::CompileError;
use elzevir_app::reports::run::RunError;
use elzevir_app::staff::Permission;
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::serial::receiving::IssueState;
use rusqlite::Connection;
use serde_json::json;

use super::patron_tests::{DESK, EAST, ask, library, lines, rows};
use crate::serial_issues::read_issues;

/// The account of the desk receives issues. A monthly at each branch, and one at the first that
/// ended; the first monthly has an issue in each state.
fn serials() -> (tempfile::TempDir, Connection) {
    let (dir, db) = library();
    db.execute_batch(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (8, 'receive_issues');
         INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Reading room');
         INSERT INTO serial_frequencies (id, name, position, unit, issues_per_unit,
                units_per_issue) VALUES (900, 'Each month', 900, 'month', 1, 1);
         INSERT INTO serial_patterns (id, name, position, formula)
            VALUES (900, 'Plain', 900, 'No. {X}');
         INSERT INTO subscriptions (id, instance_id, branch_id, sublocation_id, call_number,
                frequency_id, pattern_id, value_x, value_y, value_z, inner_x, inner_y, inner_z,
                first_issue, start_date, end_date, grace_days, note, closed) VALUES
            (1, 1, 1, 1, 'P 10', 900, 900, 1, 0, 0, 0, 0, 0, '2023-01-01', '2023-01-01',
             '2024-12-31', 5, 'By post', 0),
            (2, 1, 2, NULL, NULL, 900, 900, 1, 0, 0, 0, 0, 0, '2023-01-01', '2023-01-01', NULL,
             0, NULL, 0),
            (3, 1, 1, NULL, NULL, 900, 900, 1, 0, 0, 0, 0, 0, '2020-01-01', '2020-01-01',
             '2020-12-31', 0, NULL, 1);
         INSERT INTO subscription_renewals (subscription_id, renewed_on)
            VALUES (1, '2024-01-02');
         INSERT INTO serial_issues (id, subscription_id, status, planned, published, value_x,
                value_y, value_z, number, published_on, claims, claimed_on) VALUES
            (101, 2, 'late', '2024-02-01', '2024-02-01', 1, 0, 0, NULL, NULL, 0, NULL),
            (102, 3, 'arrived', '2020-02-01', '2020-02-01', 1, 0, 0, NULL, NULL, 0, NULL),
            (103, 1, 'late', '2024-02-01', '2024-02-01', 2, 0, 0, 'Special', 'Carnival 2024', 2,
             '2024-03-01'),
            (104, 1, 'arrived', NULL, NULL, 3, 0, 0, NULL, NULL, 0, NULL);",
    )
    .unwrap();
    for (id, state) in (1_i64..).zip(IssueState::ALL) {
        db.execute(
            "INSERT INTO serial_issues (id, subscription_id, status, planned, published,
                                        value_x, value_y, value_z)
             VALUES (?1, 1, ?2, '2024-01-01', '2024-01-02', 1, 0, 0)",
            rusqlite::params![id, state.as_str()],
        )
        .unwrap();
    }
    (dir, db)
}

#[test]
fn a_subscription_is_of_its_branch() {
    let (dir, _db) = serials();
    let columns = [
        "id",
        "instance.title",
        "closed",
        "starts_on",
        "ends_on",
        "renewed_on",
        "grace_days",
        "call_number",
        "location",
        "note",
        "issue_count",
        "branch.name",
    ];
    assert_eq!(
        lines(ask(&dir, DESK, &rows("subscription", &columns)).unwrap()),
        [
            "1 | Tides | 0 | 2023-01-01 | 2024-12-31 | 2024-01-02 | 5 | P 10 | Reading room | \
             By post | 16 | East",
            "3 | Tides | 1 | 2020-01-01 | 2020-12-31 | - | 0 | - | - | - | 1 | East",
        ]
    );
    for entity in ["subscription", "serial_issue"] {
        let refused = ask(&dir, EAST, &rows(entity, &["id"])).unwrap_err();
        let label = format!("studio-entity-{}", entity.replace('_', "-"));
        let RunError::Refused(CompileError::Closed { entity, permission }) = refused else {
            panic!("{refused:?}");
        };
        assert_eq!(
            (entity, permission),
            (label.as_str(), Permission::ReceiveIssues)
        );
    }
}

/// Expected, arrived, late, and every other state, by subscription, as its list of issues has
/// them.
#[test]
fn the_issues_of_a_subscription_are_those_of_its_list() {
    let (dir, db) = serials();
    db.execute("INSERT INTO report_branch_grants VALUES (8, 2)", [])
        .unwrap();
    let body = json!({
        "version": 2, "entity": "serial_issue",
        "show": {"summary": {
            "groups": [{"field": "subscription.id"}, {"field": "state"}],
            "measures": [{"of": {"count": "id"}}]
        }}
    });
    let mut listed = Vec::new();
    for subscription in [1, 2, 3] {
        let mut states = BTreeMap::<u8, usize>::new();
        for issue in read_issues(&db, SubscriptionId(subscription)).unwrap() {
            *states.entry(issue.state.code()).or_default() += 1;
        }
        let counts = states.into_iter();
        listed.extend(counts.map(|(state, count)| format!("{subscription} | {state} | {count}")));
    }
    assert_eq!(listed.len(), IssueState::ALL.len() + 2);
    let mut read = lines(ask(&dir, DESK, &body).unwrap());
    read.sort();
    listed.sort();
    assert_eq!(read, listed);
}

#[test]
fn an_issue_has_its_dates_and_its_claims() {
    let (dir, _db) = serials();
    let columns = [
        "id",
        "planned_on",
        "published_on",
        "printed_date",
        "written_number",
        "claims",
        "claimed_on",
        "subscription.instance.title",
    ];
    let mut body = rows("serial_issue", &columns);
    body["filter"] = json!({"where": {"field": "id", "is": {"more": {"number": 100}}}});
    assert_eq!(
        lines(ask(&dir, DESK, &body).unwrap()),
        [
            "102 | 2020-02-01 | 2020-02-01 | - | - | 0 | - | Tides",
            "103 | 2024-02-01 | 2024-02-01 | Carnival 2024 | Special | 2 | 2024-03-01 | Tides",
            // The staff added it with no date.
            "104 | - | - | - | - | 0 | - | Tides",
        ]
    );
}
