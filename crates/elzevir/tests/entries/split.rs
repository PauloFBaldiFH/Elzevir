// SPDX-License-Identifier: GPL-3.0-or-later
//! Nobody loses a screen in the split of the broad permissions (evolution roadmap item
//! W2-06; docs/specs/operations/staff-profiles.md, item 43). Before the split, every
//! combination of the six permissions it touches was signed in and the screens it opened
//! were written to `snapshots/screens-before-w2-06.txt`, which stays as it was recorded.
//! The test gives each combination to an account by the stored names of that time, lets
//! the migration of the split convert them, and asks every screen again: each combination
//! must still open every screen it opened.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};

use super::permissions::screens;
use super::{library, open, request, sign_in, start, status, stock, submit};

/// The permissions the split touches, by the names they were stored under before it.
const BROAD: [&str; 6] = [
    "circulation",
    "desk_exception",
    "holds",
    "fines",
    "patrons",
    "administration",
];

/// The record made before the split.
const BEFORE: &str = include_str!("../snapshots/screens-before-w2-06.txt");

/// The stored names of combination `mask`, one bit per name of [`BROAD`].
fn combination(mask: usize) -> Vec<&'static str> {
    BROAD
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// The schema version before the split.
const BEFORE_THE_SPLIT: i64 = 231;

/// Undoes what the migrations after the split added, since they run again after it: the
/// enrolment notice (docs/specs/circulation/expiry-notices.md).
const UNDO_LATER: &str = "ALTER TABLE notices DROP COLUMN expires;
    ALTER TABLE patron_categories DROP COLUMN tell_enrolment_end;
    ALTER TABLE circulation_settings DROP COLUMN membership_expiry_days_notice;";

fn login(mask: usize) -> String {
    format!("split-{mask}")
}

/// One account per combination, each signed in to the staff interface and holding the
/// combination's stored names; the store is then opened again from the schema version
/// before the split, so that the split's migration converts them as it converts a library.
fn accounts(data: &Path) {
    let store = open(data);
    for mask in 0..1 << BROAD.len() {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login(mask),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface].into(),
            }),
        );
    }
    store.shutdown().unwrap();
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for mask in 0..1 << BROAD.len() {
        for name in combination(mask) {
            connection
                .execute(
                    "INSERT INTO staff_permissions (staff_id, permission)
                     SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
                    (login(mask), name),
                )
                .unwrap();
        }
    }
    connection
        .execute_batch(&format!(
            "{UNDO_LATER} PRAGMA user_version = {BEFORE_THE_SPLIT};"
        ))
        .unwrap();
    drop(connection);
    open(data).shutdown().unwrap();
}

/// For each combination, the screens it opens, one line each: `names: routes`.
fn record(data: &Path) -> String {
    let (server, address) = start(data);
    let routes = screens();
    let mut table = String::new();
    for mask in 0..1 << BROAD.len() {
        let cookie = sign_in(address, &login(mask));
        let opened: Vec<&str> = routes
            .iter()
            .filter(|route| {
                let answer = request(address, "GET", route, &cookie, "");
                match status(&answer) {
                    "403" => false,
                    "500" | "" => panic!("{route}: {answer}"),
                    _ => true,
                }
            })
            .map(String::as_str)
            .collect();
        let names = combination(mask);
        let names = if names.is_empty() {
            "-".to_owned()
        } else {
            names.join(" ")
        };
        writeln!(table, "{names}: {}", opened.join(" ")).unwrap();
    }
    drop(server);
    table
}

/// Every combination of the broad permissions opens, after the split, every screen it
/// opened before.
#[test]
fn no_combination_of_the_broad_permissions_loses_a_screen() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    accounts(data.path());
    let after = record(data.path());
    let mut lost = String::new();
    for (before, now) in BEFORE.lines().zip(after.lines()) {
        let (names, routes) = before.split_once(": ").unwrap();
        let had: BTreeSet<&str> = routes.split_whitespace().collect();
        let has: BTreeSet<&str> = now.split_once(": ").unwrap().1.split_whitespace().collect();
        for route in had.difference(&has) {
            writeln!(lost, "{names} lost {route}").unwrap();
        }
    }
    assert!(
        BEFORE.lines().count() == after.lines().count() && lost.is_empty(),
        "{lost}\nthe record of now:\n{after}"
    );
}
