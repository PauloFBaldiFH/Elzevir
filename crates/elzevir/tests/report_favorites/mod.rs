// SPDX-License-Identifier: GPL-3.0-or-later
//! A favorite follows its private definition independently of revisions.

use super::{
    Permission, StaffCommand, WriteCommand, assert_status, csrf, hash_password, library, open,
    request, sign_in, start, submit,
};

#[test]
fn only_the_owner_can_mark_a_visible_report_without_creating_a_revision() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    for login in ["owner", "peer"] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.into(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, Permission::ReportStudio]
                    .into_iter()
                    .collect(),
            }),
        );
    }
    store.shutdown().unwrap();
    let (_server, addr) = start(data.path());
    let path = "/equipe/relatorios/estudio";
    let owner = sign_in(addr, "owner");
    let peer = sign_in(addr, "peer");
    let get = |who: &str, query: &str| request(addr, "GET", &format!("{path}?{query}"), who, "");
    let post = |who: &str, suffix: &str, body: &str| {
        request(
            addr,
            "POST",
            &format!("{path}{suffix}"),
            &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
            body,
        )
    };
    let page = get(&owner, "");
    let token = csrf(&page);
    let save = |args: &str| post(&owner, "", &format!("csrf={token}&format=save&{args}"));
    assert_status(&save("name=Stacks"), 303);
    let marker = |who: &str, csrf: &str, state: bool| {
        post(
            who,
            "/favorito",
            &format!("csrf={csrf}&report_id=1&favorite={state}"),
        )
    };
    let filter = "favorites=true&method=blocks&page_size=10&order=recent";
    assert!(!get(&owner, filter).contains(">Stacks</a>"));
    assert_status(&marker(&owner, "invalid", true), 403);
    assert_status(&marker(&peer, csrf(&get(&peer, "")), true), 404);
    for _ in 0..2 {
        assert_status(&marker(&owner, token, true), 303);
    }
    assert!(get(&owner, filter).contains(">Stacks</a>"));
    assert!(!get(&peer, filter).contains("Stacks"));
    check_categories(&owner, &peer, get, post);
    assert_status(&save("name=Renamed&id=1&revision=1"), 303);
    assert_status(&save("name=Copy"), 303);
    let filtered = get(&owner, &format!("{filter}&category=Rare%20books"));
    assert!(!get(&owner, "category=Rare%20books").contains(">Copy</a>"));
    assert!(filtered.contains(">Renamed</a>") && !filtered.contains(">Copy</a>"));
    assert!(!get(&owner, &format!("{filter}&q=Copy")).contains(">Renamed</a>"));
    assert_status(
        &post(
            &owner,
            "/categoria",
            &format!("csrf={token}&report_id=1&category=+"),
        ),
        303,
    );
    assert!(!get(&owner, "category=Rare%20books").contains(">Renamed</a>"));
    assert!(get(&owner, filter).contains(">Renamed</a>"));
    assert_status(&marker(&owner, token, false), 303);
    let empty = get(&owner, filter);
    assert!(empty.contains("No saved report matches this search."));
    assert!(get(&owner, "").contains(">Renamed</a>"));
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    assert_eq!(
        count("SELECT count(*) FROM report_revisions WHERE report_id=1"),
        2
    );
    assert_eq!(count("SELECT count(*) FROM report_favorites"), 0);
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE kind='reports.category' AND command NOT LIKE '%Rare%' AND json_extract(command,'$.report_id')=1"
        ),
        2
    );
    assert_eq!(
        count(
            "SELECT count(*) FROM audit_log WHERE kind='reports.favorite' AND json_extract(command,'$.report_id')=1 AND command NOT LIKE '%Stacks%'"
        ),
        3
    );
}

pub(super) fn check_revoked_sql(addr: std::net::SocketAddr, path: &str, form: &str, token: &str) {
    for (action, change) in [
        ("favorito", "favorite=true"),
        ("categoria", "category=Rare"),
    ] {
        let response = request(
            addr,
            "POST",
            &format!("{path}/{action}"),
            form,
            &format!("csrf={token}&report_id=3&{change}"),
        );
        assert_status(&response, 404);
    }
}

pub(super) fn check_page_clamping(db: &rusqlite::Connection, library: impl Fn(&str) -> String) {
    db.execute(
        "INSERT INTO report_favorites SELECT id FROM report_definitions WHERE name='Shelf-10'",
        [],
    )
    .unwrap();
    let only = library("q=Shelf-&favorites=true&page_size=10&page=2");
    assert_status(&only, 200);
    assert!(only.contains(">Shelf-10</a>") && !only.contains(">Shelf-00</a>"));
    assert!(!only.contains(r#"name="page""#));
}

fn check_categories(
    owner: &str,
    peer: &str,
    get: impl Fn(&str, &str) -> String,
    post: impl Fn(&str, &str, &str) -> String,
) {
    let filter = "category=Rare%20books&favorites=true";
    assert!(!get(owner, filter).contains(">Stacks</a>"));
    let assign = |who: &str, token: &str, name: &str| {
        post(
            who,
            "/categoria",
            &format!("csrf={token}&report_id=1&category={name}"),
        )
    };
    let page = get(owner, "");
    let token = csrf(&page);
    assert_status(&assign(owner, "bad", "Rare"), 403);
    assert_status(&assign(peer, csrf(&get(peer, "")), "Rare"), 404);
    assert_status(&assign(owner, token, &"x".repeat(61)), 400);
    assert_status(&assign(owner, token, "A%0AB"), 400);
    assert_status(&assign(owner, token, "+Rare+books+"), 303);
    assert!(get(owner, filter).contains(">Stacks</a>"));
    assert!(!get(owner, "category=rare%20books").contains(">Stacks</a>"));
    assert!(!get(peer, "").contains("Rare books"));
}
