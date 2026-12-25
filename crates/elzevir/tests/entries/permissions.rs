// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff screens each permission opens, compared with the record kept in
//! `snapshots/screens-by-permission.txt` (evolution roadmap item W1-8c, PR 4; reused by
//! W2-06, the split of the circulation permission). A change of who may open what shows
//! in the pull request as a change of that file, permission by permission.

use std::fmt::Write as _;

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password};
use serde_json::Value;

use super::{every_module_on, library, open, request, sign_in, start, status, stock, submit};

/// The registry's screens that open alone: no parameter and no selection of another screen.
pub(super) fn screens() -> Vec<String> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data/elzevir/staff-screens.json"
    );
    let json: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut routes: Vec<String> = json
        .get("screens")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|screen| screen.get("from").is_none())
        .filter_map(|screen| screen.get("route").and_then(Value::as_str))
        .filter(|route| !route.contains('{'))
        .map(str::to_owned)
        .collect();
    routes.sort();
    routes
}

/// For each screen, the permissions that open it alone (besides signing in to the staff
/// interface): `everyone` when signing in is enough, `none` when no single one does.
#[test]
fn each_permission_opens_the_screens_on_record() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    for permission in Permission::ALL {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: format!("p-{}", permission.as_str()),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }),
        );
    }
    store.shutdown().unwrap();
    stock(data.path());
    every_module_on(data.path());
    let (server, address) = start(data.path());
    let accounts: Vec<(Permission, String)> = Permission::ALL
        .into_iter()
        .map(|permission| {
            let login = format!("p-{}", permission.as_str());
            (permission, sign_in(address, &login))
        })
        .collect();
    let mut table = String::new();
    for route in screens() {
        let opening: Vec<&str> = accounts
            .iter()
            .filter(|(_, cookie)| {
                // The refusal page is the only "no": a screen that needs data the library
                // has not made yet (a 404 or a 400) let the account in.
                let answer = request(address, "GET", &route, cookie, "");
                match status(&answer) {
                    "403" => false,
                    "500" | "" => panic!("{route}: {answer}"),
                    _ => true,
                }
            })
            .map(|(permission, _)| permission.as_str())
            .collect();
        let opening = if opening.len() == accounts.len() {
            "everyone".to_owned()
        } else if opening.is_empty() {
            "none".to_owned()
        } else {
            opening.join(" ")
        };
        writeln!(table, "{route}: {opening}").unwrap();
    }
    drop(server);
    assert!(
        table == include_str!("../snapshots/screens-by-permission.txt"),
        "the screens each permission opens changed; if on purpose, write this into \
         crates/elzevir/tests/snapshots/screens-by-permission.txt:\n{table}"
    );
}
