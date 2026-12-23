// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds in a report (docs/specs/operations/reports.md, "Holds in a report"), run as the Studio
//! runs them, against the tables that hold them.

use elzevir_app::reports::compiler::CompileError;
use elzevir_app::reports::run::RunError;
use elzevir_app::staff::Permission;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::patron_tests::{DESK, EAST, ask, library, lines, rows};

/// Both accounts work on the holds of the first branch. Title 1 has a queue there, with one
/// hold of the second branch in it, and title 2 has an Item set aside and one on its way.
fn holds() -> (tempfile::TempDir, Connection) {
    let (dir, db) = library();
    db.execute_batch(
        "INSERT INTO staff_permissions (staff_id, permission) VALUES (7, 'holds'), (8, 'holds');
         INSERT INTO works (id, title) VALUES (2, 'Winds');
         INSERT INTO instances (id, work_id, title) VALUES (2, 2, 'Winds');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
            VALUES (5, 2, 'B1', 1, 1, 1), (6, 2, 'B2', 1, 2, 1);
         INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, item_level, found, waiting_since, expires_on, suspended,
                            suspended_until, channel) VALUES
            (1, 1, 1, NULL, 1, 1, '2024-03-01', '2024-03-01T09:00:00-05:00', 0, NULL, NULL,
             NULL, 0, NULL, 2),
            (2, 2, 1, 2, 1, 2, '2024-03-02', '2024-03-02T09:00:00-05:00', 1, NULL, NULL,
             NULL, 1, '2024-04-01', 1),
            (3, 3, 1, NULL, 2, 3, '2024-03-03', '2024-03-03T09:00:00-05:00', 0, NULL, NULL,
             NULL, 0, NULL, 2),
            (4, 2, 2, 5, 1, 0, '2024-03-04', '2024-03-04T09:00:00-05:00', 0, 'W', '2024-03-10',
             '2024-03-17', 0, NULL, 2),
            (5, 1, 2, 6, 1, 0, '2024-03-05', '2024-03-05T09:00:00-05:00', 1, 'T', NULL, NULL, 0,
             NULL, 4);
         INSERT INTO hold_cancellation_requests (hold_id, requested_at)
            VALUES (4, '2024-03-11T09:00:00-04:00');
         INSERT INTO ended_holds (id, patron_id, instance_id, item_id, pickup_id, placed_on,
                                  ended_at, outcome, cancellation_reason, channel) VALUES
            (1, NULL, 1, 1, 1, '2024-01-02', '2024-01-09T10:00:00-05:00', 'FILLED', NULL, NULL),
            (2, 1, 99, NULL, 1, '2024-02-02', '2024-02-09T10:30:00-05:00', 'CANCELLED',
             'Damaged', 3),
            (3, 1, 1, NULL, 2, '2024-02-03', '2024-02-09T10:30:00-05:00', 'CANCELLED', NULL, 1);",
    )
    .unwrap();
    (dir, db)
}

#[test]
fn a_hold_is_one_row_active_or_ended() {
    let (dir, _db) = holds();
    let columns = [
        "id",
        "standing",
        "channel",
        "position",
        "item_level",
        "instance.title",
        "item.barcode",
        "suspended_until",
        "waiting_since",
        "expires_on",
        "cancel_requested",
        "ended_at",
        "cancellation_reason",
    ];
    // Those picked up at the second branch are not of this account.
    assert_eq!(
        lines(ask(&dir, DESK, &rows("hold", &columns)).unwrap()),
        [
            // Its title is gone from the catalog.
            "-2 | 6 | 3 | - | - | - | - | - | - | - | - | 2024-02-09T10:30:00 | Damaged",
            "-1 | 5 | - | - | - | Tides | A1 | - | - | - | - | 2024-01-09T10:00:00 | -",
            "1 | 1 | 2 | 1 | 0 | Tides | - | - | - | - | 0 | - | -",
            "2 | 2 | 1 | 2 | 1 | Tides | A2 | 2024-04-01 | - | - | 0 | - | -",
            "4 | 4 | 2 | - | 0 | Winds | B1 | - | 2024-03-10 | 2024-03-17 | 1 | - | -",
            "5 | 3 | 4 | - | 1 | Winds | B2 | - | - | - | 0 | - | -",
        ]
    );
}

/// Entry C-06 of the acceptance corpus: the active holds patrons placed themselves, by title and place in the queue.
fn c_06() -> Value {
    let shown = [
        "patron.name",
        "patron.card_number",
        "instance.title",
        "item.barcode",
        "pickup_branch.name",
        "standing",
        "expires_on",
        "position",
    ];
    let columns: Vec<_> = (shown.iter())
        .map(|field| json!({ "field": field }))
        .collect();
    json!({
        "version": 2, "entity": "hold",
        "show": {"rows": {
            "columns": columns,
            "order": [{"by": "instance.title"}, {"by": "position"}]
        }},
        "filter": {"all": [
            {"where": {"field": "active", "is": "yes"}},
            {"where": {"field": "channel", "is": {"equal": {"number": 2}}}}
        ]}
    })
}

#[test]
fn the_holds_patrons_placed_come_with_the_patron_and_the_place() {
    let (dir, db) = holds();
    let page = ask(&dir, EAST, &c_06()).unwrap();
    assert_eq!(page.personal, ["name", "card_number"]);
    assert_eq!(
        lines(page),
        [
            "Fictional, Ada | P1 | Tides | - | East | 1 | - | 1",
            // Registered at the other branch, and picks up here.
            "Imaginary, Eva | P2 | Winds | B1 | East | 4 | 2024-03-17 | -",
        ]
    );
    // The totals are those of the tables, for each account that works on holds.
    let counted = |sql: &str| -> String {
        let count: i64 = db.query_row(sql, [], |row| row.get(0)).unwrap();
        count.to_string()
    };
    let how_many = |filter: Value| {
        let mut body = json!({
            "version": 2, "entity": "hold",
            "show": {"summary": {"measures": [{"of": {"count": "id"}}]}}
        });
        if !filter.is_null() {
            body["filter"] = filter;
        }
        lines(ask(&dir, DESK, &body).unwrap())
    };
    let active = |is: &str| json!({"where": {"field": "active", "is": is}});
    let of_active = counted("SELECT count(*) FROM holds WHERE pickup_id = 1");
    let of_ended = counted("SELECT count(*) FROM ended_holds WHERE pickup_id = 1");
    assert_eq!(how_many(active("yes")), [of_active]);
    assert_eq!(how_many(active("no")), [of_ended]);
    // Who does not see patrons gets no name, and who does not work on holds gets no hold.
    let refused = ask(&dir, DESK, &c_06()).unwrap_err();
    assert!(matches!(refused, RunError::Refused(_)), "{refused:?}");
    db.execute(
        "DELETE FROM staff_permissions WHERE permission = 'holds'",
        [],
    )
    .unwrap();
    assert_eq!(
        ask(&dir, EAST, &rows("hold", &["id"])),
        Err(RunError::Refused(CompileError::Closed {
            entity: "studio-entity-hold",
            permission: Permission::Holds
        }))
    );
}

#[test]
fn a_title_knows_its_queue() {
    let (dir, _db) = holds();
    let active = json!({"where": {"field": "active", "is": "yes"}});
    let body = json!({"version": 2, "entity": "instance", "show": {"rows": {"columns": [
        {"field": "title"},
        {"list": {"of": "holds", "where": active}, "read": {"measure": {"count": "id"}}},
        {"list": {"of": "holds"}, "read": {"measure": {"least": "placed_on"}}}
    ]}}});
    assert_eq!(
        lines(ask(&dir, EAST, &body).unwrap()),
        ["Tides | 2 | 2024-01-02", "Winds | 2 | 2024-03-04"]
    );
}
