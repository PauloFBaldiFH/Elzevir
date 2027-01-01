// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds another system places and changes by the staff API, through the running server
//! (docs/specs/operations/staff-api.md, items 24 and 25): the test is the other system, with
//! an account that reaches one branch. Everybody is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration helpers fail the test on error, and a missing JSON key reads as null"
)]

mod common;
#[path = "../../elzevir-web/tests/contract/mod.rs"]
#[expect(dead_code, reason = "only the check against a schema is used here")]
mod contract;
#[expect(dead_code, reason = "the readings have more to ask")]
mod other_system;
mod running_server;

use elzevir_app::staff::Permission;
use other_system::Library;
use serde_json::{Value, json};

const PATRONS: &str = "/api/v1/staff/patrons";
const HOLDS: &str = "/api/v1/staff/holds";
const HOLD: &str = "/api/v1/staff/holds/{id}";

const NEEDED: [Permission; 4] = [
    Permission::SeePatrons,
    Permission::EditPatrons,
    Permission::Holds,
    Permission::ReorderHolds,
];

/// Somebody new, who owes nothing.
#[track_caller]
fn registers(library: &Library, card: &str, surname: &str) -> i64 {
    let person = json!({
        "card": card, "surname": surname, "first_name": "Ambrosina",
        "date_of_birth": "2001-02-03", "branch_id": library.branch.0, "category": "Estudante",
    });
    let head = format!("Idempotency-Key: {card}\r\n");
    let sent = person.to_string();
    let made = library.asks_with(&head, "POST", (PATRONS, PATRONS), &sent, 201);
    made["patron"].as_i64().unwrap()
}

#[track_caller]
fn places(library: &Library, key: &str, sent: &Value, status: u16) -> Value {
    let head = format!("Idempotency-Key: {key}\r\n");
    library.asks_with(&head, "POST", (HOLDS, HOLDS), &sent.to_string(), status)
}

/// Changes `hold` at `part` of its address and expects `204`.
#[track_caller]
fn does(library: &Library, method: &str, hold: i64, part: &str, sent: &Value) {
    let path = format!("{HOLDS}/{hold}{part}");
    let sent = if sent.is_null() {
        String::new()
    } else {
        sent.to_string()
    };
    let answer = library.answers(&library.bearer, method, &path, &sent);
    assert!(answer.starts_with("HTTP/1.0 204 "), "{path}: {answer}");
}

#[track_caller]
fn refuses(library: &Library, method: &str, hold: i64, part: &str, sent: &Value) -> Value {
    let path = format!("{HOLDS}/{hold}{part}");
    let written = format!("{HOLD}{part}");
    library.asks(method, (&written, &path), &sent.to_string(), 409)
}

#[track_caller]
fn holds_of(library: &Library, asked: &str) -> Vec<Value> {
    let path = format!("{HOLDS}?{asked}");
    let page = library.asks("GET", (HOLDS, &path), "", 200);
    page["holds"].as_array().unwrap().clone()
}

/// The Instance and an Item of it that nobody has and that may be lent.
fn free(library: &Library) -> (i64, i64) {
    let sql = "SELECT instance_id, id FROM items
               WHERE barcode IS NOT NULL AND id NOT IN (SELECT item_id FROM loans)
                 AND not_for_loan = 0 AND lost = 0 AND withdrawn = 0 AND damaged = 0
                 AND instance_id NOT IN (SELECT instance_id FROM holds)
               ORDER BY id LIMIT 1";
    let row = library
        .database()
        .query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?)));
    row.unwrap()
}

#[test]
fn a_system_places_a_hold_once_and_takes_it_through_its_life() {
    let library = Library::new(&NEEDED);
    let first = registers(&library, "N1", "Teixeira");
    let second = registers(&library, "N2", "Lamparina");
    let (instance, item) = free(&library);
    let pickup = library.branch.0;
    let on_record = json!({"patron": first, "instance": instance, "pickup_id": pickup});
    let placed = places(&library, "one", &on_record, 201);
    assert_eq!(placed["position"], 1);
    assert_eq!(places(&library, "one", &on_record, 201), placed);
    let on_item = json!({"patron": second, "item": item, "pickup_id": pickup});
    let other = places(&library, "two", &on_item, 201);
    assert_eq!(other["position"], 2);
    let (hold, other) = (
        placed["hold"].as_i64().unwrap(),
        other["hold"].as_i64().unwrap(),
    );

    let on_record = format!("instance={instance}");
    let queue = holds_of(&library, &on_record);
    assert_eq!(queue.len(), 2);
    assert_eq!(queue[0]["patron"], first);
    assert_eq!(queue[0]["status"], "pending");
    assert_eq!(queue[0]["item_only"], false);
    assert_eq!(queue[1]["item"], item);
    assert_eq!(queue[1]["item_only"], true);
    assert_eq!(holds_of(&library, &format!("patron={second}")).len(), 1);
    assert_eq!(
        holds_of(&library, &format!("pickup_id={pickup}&status=waiting")).len(),
        0
    );

    let until = json!({"until": "2099-01-01"});
    does(&library, "PUT", hold, "/suspension", &until);
    let mine = format!("patron={first}");
    assert_eq!(holds_of(&library, &mine)[0]["suspended"], true);
    assert_eq!(
        holds_of(&library, &mine)[0]["suspended_until"],
        "2099-01-01"
    );
    does(&library, "DELETE", hold, "/suspension", &Value::Null);
    assert_eq!(holds_of(&library, &mine)[0]["suspended"], false);

    let up = json!({"position": 1, "reason": "An exam tomorrow"});
    does(&library, "PUT", other, "/position", &up);
    assert_eq!(holds_of(&library, &on_record)[0]["patron"], second);
    let nowhere = json!({"position": 9, "reason": "An exam tomorrow"});
    let refused = refuses(&library, "PUT", other, "/position", &nowhere);
    assert_eq!(refused["reason"], "position");
    let silent = json!({"position": 2, "reason": " "});
    let refused = refuses(&library, "PUT", other, "/position", &silent);
    assert_eq!(refused["reason"], "reason");

    let nobody = json!({"pickup": "Nowhere"});
    let refused = refuses(&library, "PUT", hold, "/pickup", &nobody);
    assert_eq!(refused["reason"], "unknown");

    let path = format!("{HOLDS}/{hold}?reason=Nothing");
    let refused = library.asks("DELETE", (HOLD, &path), "", 409);
    assert_eq!(refused["reason"], "reason");
    let reason = "INSERT INTO hold_cancellation_reasons (name) VALUES ('Lost')";
    library.database().execute(reason, []).unwrap();
    does(&library, "DELETE", hold, "?reason=Lost", &Value::Null);
    assert!(holds_of(&library, &mine).is_empty());
    let gone = format!("{HOLDS}/{hold}");
    library.asks("DELETE", (HOLD, &gone), "", 404);
    let kept = "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
                WHERE l.actor IS NOT NULL AND l.kind LIKE 'circ.%'
                  AND e.entity_kind = 5 AND e.entity_id = ?1";
    let lines: i64 = library
        .database()
        .query_row(kept, [first], |row| row.get(0))
        .unwrap();
    // Placed, suspended, resumed and cancelled.
    assert_eq!(lines, 4);
}

/// The library lets the desk go past what the rules refuse.
fn lets_pass(library: &Library) {
    let choice = "UPDATE circulation_settings SET allow_hold_policy_override = 1";
    assert_eq!(library.database().execute(choice, []).unwrap(), 1);
}

#[test]
fn what_the_rules_refuse_needs_an_exception_the_account_may_open() {
    let mut library = Library::new(&NEEDED);
    lets_pass(&library);
    let (instance, _) = free(&library);
    // Who is restricted.
    let mut sent = json!({
        "patron": library.near.0, "instance": instance, "pickup_id": library.branch.0,
    });
    let refused = places(&library, "x", &sent, 409);
    assert_eq!(refused["reason"], "restricted");
    assert_eq!(refused["exception"], "not_permitted");
    sent["exception"] = json!({"note": "The dean asked"});
    let refused = places(&library, "x", &sent, 409);
    assert_eq!(refused["exception"], "not_permitted");

    library = Library::new(&[&NEEDED[..], &[Permission::DeskException]].concat());
    lets_pass(&library);
    let near = library.near.0;
    sent["patron"] = near.into();
    let mut plain = sent.clone();
    plain.as_object_mut().unwrap().remove("exception");
    assert_eq!(places(&library, "x", &plain, 409)["exception"], "possible");
    sent["exception"] = json!({});
    let refused = places(&library, "x", &sent, 409);
    assert_eq!(refused["reason"], "exception_reason");
    sent["exception"] = json!({"reason": "Nothing"});
    let refused = places(&library, "x", &sent, 409);
    assert_eq!(refused["reason"], "exception_reason");
    let reason = "INSERT INTO desk_exception_reasons (name) VALUES ('Teaching')";
    library.database().execute(reason, []).unwrap();
    sent["exception"] = json!({"reason": "Teaching", "note": "The dean asked"});
    places(&library, "x", &sent, 201);
    let kept = "SELECT count(*) FROM audit_log
                WHERE kind = 'circ.place_hold' AND command LIKE '%The dean asked%'";
    let lines: i64 = library
        .database()
        .query_row(kept, [], |row| row.get(0))
        .unwrap();
    assert_eq!(lines, 1);
}

#[test]
fn a_system_sees_and_changes_only_the_holds_of_the_patrons_it_sees() {
    let library = Library::new(&NEEDED);
    let (far, near) = (library.far.0, library.near.0);
    let (instance, _) = free(&library);
    let pickup = library.branch.0;
    let sent = json!({"patron": far, "instance": instance, "pickup_id": pickup});
    places(&library, "far", &sent, 404);
    let place = "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                    created_at)
                 VALUES (?1, ?2, ?3, 1, '2026-12-01',
                         '2026-12-01T10:00:00-03:00[America/Sao_Paulo]')";
    let database = library.database();
    database.execute(place, [far, instance, pickup]).unwrap();
    let hidden = database.last_insert_rowid();
    assert!(holds_of(&library, &format!("instance={instance}")).is_empty());
    assert!(holds_of(&library, &format!("patron={far}")).is_empty());
    let path = format!("{HOLDS}/{hidden}");
    library.asks("DELETE", (HOLD, &path), "", 404);

    // Each patron of a page counts as one read in a list, however many holds are theirs.
    let before = library.opened(library.near);
    let theirs = holds_of(&library, &format!("patron={near}"));
    assert!(!theirs.is_empty());
    assert_eq!(library.opened(library.near), before + 1);
    for wrong in [
        "",
        "status=waiting",
        "patron=1&status=lost",
        "patron=1&page=0",
    ] {
        let path = format!("{HOLDS}?{wrong}");
        library.asks("GET", (HOLDS, &path), "", 400);
    }
    let both = json!({"patron": near, "instance": 1, "item": 1, "pickup_id": pickup});
    places(&library, "both", &both, 400);

    let answer = library.answers(&library.without_patrons, "GET", HOLDS, "");
    assert!(answer.starts_with("HTTP/1.0 403 "), "{answer}");
}
