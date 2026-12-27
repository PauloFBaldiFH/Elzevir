// SPDX-License-Identifier: GPL-3.0-or-later
//! Transfers and notices in a report (docs/specs/operations/reports.md, "Transfers and notices in
//! a report"), run as the Studio runs them, against the tables that hold them.

use elzevir_app::notice_center::NoticeState;
use elzevir_app::reports::compiler::CompileError;
use elzevir_app::reports::run::RunError;
use elzevir_app::staff::Permission;
use elzevir_app::transfers::TransferWhy;
use elzevir_domain::notice::Transport;
use elzevir_domain::notice_text::NoticeTextKind;
use rusqlite::Connection;
use serde_json::{Value, json};

use super::patron_tests::{DESK, EAST, ask, library, lines, rows};

/// The account of the desk also works on transfers. A third branch sends to the second, and
/// neither is granted.
fn sent() -> (tempfile::TempDir, Connection) {
    let (dir, db) = library();
    db.execute_batch(
        "INSERT INTO staff_permissions (staff_id, permission)
            VALUES (8, 'circulation_back_office');
         INSERT INTO branches (id, name) VALUES (3, 'North');
         INSERT INTO transfers (id, item_id, from_branch, to_branch, reason, sent_at,
                                arrived_at) VALUES
            (1, 1, 1, 2, 'Manual', '2024-03-01T23:30:00-05:00', '2024-03-04T09:00:00-05:00'),
            (2, 1, 2, 1, 'ReturnToHome', '2024-03-05T09:00:00-05:00', NULL),
            (3, 99, 1, 3, 'Reserve', '2024-03-05T10:00:00-05:00', '2024-03-06T09:00:00-05:00'),
            (4, 2, 3, 2, 'Manual', '2024-03-05T10:00:00-05:00', NULL),
            (5, 3, 1, 2, 'StockrotationAdvance', '2024-03-07T10:00:00-05:00', NULL);
         INSERT INTO notices (id, patron_id, kind, level, branch_id, transport, to_address,
                              status, day, created_at, sent_at, expires) VALUES
            (1, 1, 'OVERDUE', 2, 1, 'email', 'ada@example.org', 'sent', '2024-03-01',
             '2024-03-01T06:00:00-05:00', '2024-03-01T06:05:00-05:00', NULL),
            (2, 2, 'HOLD', NULL, 1, 'mobile', NULL, 'failed', '2024-03-02',
             '2024-03-02T06:00:00-05:00', '2024-03-02T06:05:00-05:00', NULL),
            (3, 3, 'MEMBERSHIP_EXPIRY', NULL, 1, 'print', NULL, 'pending', '2024-03-02',
             '2024-03-02T06:00:00-05:00', NULL, '2024-04-01'),
            (4, 1, 'DUE', NULL, 2, 'email', 'ada@example.org', 'sent', '2024-03-02',
             '2024-03-02T06:00:00-05:00', '2024-03-02T06:05:00-05:00', NULL),
            (5, 1, 'PATRON_MESSAGE', NULL, 1, 'email', 'ada@example.org', 'pending',
             '2024-03-03', '2024-03-03T06:00:00-05:00', NULL, NULL);",
    )
    .unwrap();
    (dir, db)
}

/// How many rows of `entity` there are for each value of `group`, with this filter.
fn counted(entity: &str, group: &str, filter: &Value) -> Value {
    json!({
        "version": 2, "entity": entity,
        "show": {"summary": {
            "groups": [{"field": group}], "measures": [{"of": {"count": "id"}}]
        }},
        "filter": filter
    })
}

/// What a query of the tables answers, written as the lines of a report.
fn table(db: &Connection, sql: &str) -> Vec<String> {
    let mut statement = db.prepare(sql).unwrap();
    let read = statement
        .query_map([], |row| {
            let named: rusqlite::types::Value = row.get(0)?;
            let count: i64 = row.get(1)?;
            Ok(match named {
                rusqlite::types::Value::Text(name) => format!("{name} | {count}"),
                rusqlite::types::Value::Integer(number) => format!("{number} | {count}"),
                other => panic!("{other:?}"),
            })
        })
        .unwrap();
    read.collect::<Result<_, _>>().unwrap()
}

#[test]
fn a_transfer_is_of_both_its_branches() {
    let (dir, db) = sent();
    let columns = [
        "id",
        "in_transit",
        "reason",
        "sent_on",
        "arrived_at",
        "item.barcode",
        "from_branch.name",
        "to_branch.name",
    ];
    // The other end of a travel is another branch: its row is of the account, and its name is
    // the one of a branch the account does not read.
    assert_eq!(
        lines(ask(&dir, DESK, &rows("transfer", &columns)).unwrap()),
        [
            "1 | 0 | 1 | 2024-03-01 | 2024-03-04T09:00:00 | A1 | East | West",
            "2 | 1 | 2 | 2024-03-05 | - | A1 | West | East",
            // Its Item is gone from the catalog.
            "3 | 0 | 4 | 2024-03-05 | 2024-03-06T09:00:00 | - | East | North",
            // A reason of another system.
            "5 | 1 | - | 2024-03-07 | - | A3 | East | West",
        ]
    );
    let in_transit = json!({"where": {"field": "in_transit", "is": "yes"}});
    let body = counted("transfer", "to_branch.name", &in_transit);
    assert_eq!(
        lines(ask(&dir, DESK, &body).unwrap()),
        table(
            &db,
            "SELECT b.name, count(*) FROM transfers t JOIN branches b ON b.id = t.to_branch
             WHERE t.arrived_at IS NULL AND (t.from_branch = 1 OR t.to_branch = 1)
             GROUP BY b.name ORDER BY b.name"
        )
    );
    // It is work of the back office, which the other account does not do.
    assert_eq!(
        ask(&dir, EAST, &rows("transfer", &["id"])),
        Err(RunError::Refused(CompileError::Closed {
            entity: "studio-entity-transfer",
            permission: Permission::CirculationBackOffice
        }))
    );
}

#[test]
fn a_notice_says_its_type_its_channel_and_what_became_of_it() {
    let (dir, db) = sent();
    let columns = [
        "id",
        "kind",
        "channel",
        "state",
        "queued_on",
        "sent_at",
        "branch.name",
    ];
    assert_eq!(
        lines(ask(&dir, DESK, &rows("notice", &columns)).unwrap()),
        [
            "1 | 9 | 1 | 3 | 2024-03-01 | 2024-03-01T06:05:00 | East",
            // What failed was not sent, whatever its last try.
            "2 | 11 | 2 | 4 | 2024-03-02 | - | East",
            "3 | 16 | 3 | 2 | 2024-03-02 | - | East",
            // Of a type with no name yet.
            "5 | - | 1 | 1 | 2024-03-03 | - | East",
        ]
    );
    let of_sent = json!({"where": {"field": "state", "is": {"equal": {"number": 3}}}});
    db.execute("INSERT INTO report_branch_grants VALUES (8, 2)", [])
        .unwrap();
    assert_eq!(
        lines(ask(&dir, DESK, &counted("notice", "channel", &of_sent)).unwrap()),
        table(
            &db,
            "SELECT 1, count(*) FROM notices WHERE status = 'sent' AND transport = 'email'"
        )
    );
    // Whom it was written to asks for the permission that sees patrons.
    let to = rows("notice", &["id", "patron.name"]);
    let refused = ask(&dir, DESK, &to).unwrap_err();
    assert!(matches!(refused, RunError::Refused(_)), "{refused:?}");
    assert_eq!(
        lines(ask(&dir, EAST, &to).unwrap()),
        [
            "1 | Fictional, Ada",
            "2 | Imaginary, Eva",
            "3 | Fictional",
            "5 | Fictional, Ada"
        ]
    );
}

#[test]
fn each_name_stored_has_the_number_its_name_has() {
    let (dir, db) = library();
    db.execute(
        "INSERT INTO staff_permissions VALUES (8, 'circulation_back_office')",
        [],
    )
    .unwrap();
    for (item, why) in (1_i64..).zip(TransferWhy::ALL) {
        db.execute(
            "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
             VALUES (?1, 1, 2, ?2, '2024-03-01T09:00:00-05:00')",
            rusqlite::params![item, why.stored()],
        )
        .unwrap();
    }
    let numbers = |codes: Vec<u8>| -> Vec<String> { codes.iter().map(u8::to_string).collect() };
    assert_eq!(
        lines(ask(&dir, DESK, &rows("transfer", &["reason"])).unwrap()),
        numbers(TransferWhy::ALL.iter().map(|why| why.code()).collect())
    );

    let to_patrons = NoticeTextKind::ALL.map(|kind| (!kind.to_another()).then_some(kind));
    let kinds: Vec<_> = to_patrons.into_iter().flatten().collect();
    let states = [("pending", false), ("sent", true), ("failed", true)];
    let mut expected = Vec::new();
    for kind in kinds {
        for channel in Transport::ALL {
            for (status, tried) in states {
                let (name, level) = match kind.as_str().split_at_checked(7) {
                    Some(("OVERDUE", level)) => ("OVERDUE", level.parse::<i64>().ok()),
                    _ => (kind.as_str(), None),
                };
                let expires = name.starts_with("MEMBERSHIP_").then_some("2024-04-01");
                let at = tried.then_some("2024-03-01T09:00:00-05:00");
                let day = format!("2024-03-{:02}", expected.len() % 28 + 1);
                db.execute(
                    "INSERT INTO notices (patron_id, kind, level, branch_id, transport, status,
                                          day, created_at, sent_at, expires)
                     VALUES (1, ?1, ?2, 1, ?3, ?4, ?5, '2024-03-01T09:00:00-05:00', ?6, ?7)",
                    rusqlite::params![name, level, channel.as_str(), status, day, at, expires],
                )
                .unwrap();
                let state = NoticeState::of(status, *channel).unwrap();
                expected.push(format!(
                    "{} | {} | {}",
                    kind.code(),
                    channel.code(),
                    state.code()
                ));
            }
        }
    }
    // A page has at most 200 lines.
    let mut read = Vec::new();
    for channel in Transport::ALL {
        let mut body = rows("notice", &["kind", "channel", "state"]);
        let of = json!({"equal": {"number": channel.code()}});
        body["filter"] = json!({"where": {"field": "channel", "is": of}});
        read.extend(lines(ask(&dir, DESK, &body).unwrap()));
    }
    read.sort();
    expected.sort();
    assert_eq!(read, expected);
}
