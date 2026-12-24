// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a merge of authorities through the server (docs/specs/catalog/authority-merge.md,
//! items 57 to 62): the offer that goes with the merge, the entry of the History, the page,
//! and what it says when another merge stands in the way.

use std::net::SocketAddr;
use std::path::Path;

use super::bin_pages::{number, restore};
use super::undo_pages::offered;
use crate::{assert_status, library, request, sign_in, start, stock};

/// Three spellings of a fictional author; the first Work names two of them in one role.
fn spellings(data: &Path) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO agents (id, kind, heading) VALUES
                 (700, 1, 'Fictícia, Ana'), (701, 1, 'Fictícia, Ana, 1950-'),
                 (702, 1, 'Ficticia, A.');
             INSERT INTO contributions (work_id, position, agent_id, role_term, is_primary)
             VALUES (1, 80, 700, 'autora', 0), (1, 81, 701, 'autora', 0),
                    (1, 82, 702, 'autora', 0);",
        )
        .unwrap();
}

/// Sends the merge as its dialog does; the answer.
fn merge(address: SocketAddr, session: &str, from: i64, into: i64, versions: (i64, i64)) -> String {
    let page = request(address, "GET", "/equipe/acervo", session, "");
    let (_, rest) = page.split_once("data-csrf=\"").unwrap();
    let token = rest.split_once('"').unwrap().0;
    let headers = format!("{session}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let body = format!(
        r#"{{"into":{into},"from_version":{},"into_version":{}}}"#,
        versions.0, versions.1
    );
    let uri = format!("/equipe/acervo/autoridade/{from}/fundir");
    let answer = request(address, "POST", &uri, &headers, &body);
    assert_status(&answer, 200);
    answer
}

fn named(data: &Path, agent: i64) -> i64 {
    number(
        data,
        &format!("SELECT count(*) FROM contributions WHERE agent_id = {agent}"),
    )
}

#[test]
fn a_merge_of_authorities_is_offered_undone_and_undone_from_the_history() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    spellings(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");

    let merged = merge(address, &cat, 700, 701, (1, 1));
    let page = offered(&merged).expect("the merge is offered").to_owned();
    assert!(page.ends_with("/autoridade-700"), "{page}");
    // The old address leads to the kept one for as long as the merge stands.
    let old = "/equipe/acervo/autoridade/700/campos";
    let led = request(address, "GET", old, &cat, "");
    assert_status(&led, 301);
    assert!(led.to_lowercase().contains("no-cache"), "{led}");

    let history = "/equipe/acervo/autoridade/701/historico";
    let lines = request(address, "GET", history, &cat, "");
    assert!(lines.contains(&format!("href=\"{page}\"")), "{lines}");
    assert!(
        lines.contains("Undo the merge of “Fictícia, Ana”…"),
        "{lines}"
    );
    let shown = request(address, "GET", &page, &cat, "");
    assert_status(&shown, 200);
    for said in [
        "Changed by cat on ",
        "“Fictícia, Ana” is an authority again, apart from “Fictícia, Ana, 1950-”",
        "1 Work that named it",
        "Undo</button>",
    ] {
        assert!(shown.contains(said), "{said}: {shown}");
    }

    // A later merge into the same one, in the same Work, goes first.
    let version = number(data.path(), "SELECT row_version FROM agents WHERE id = 701");
    let later = merge(address, &cat, 702, 701, (1, version));
    let later = offered(&later).unwrap().to_owned();
    let refused = restore(address, &cat, &page, "");
    assert_status(&refused, 409);
    for said in [
        "The merge was not undone.",
        "“Ficticia, A.” was merged into the same authority since",
    ] {
        assert!(refused.contains(said), "{said}: {refused}");
    }
    assert_status(&restore(address, &cat, &later, ""), 200);
    let undone = restore(address, &cat, &page, "");
    assert_status(&undone, 200);
    for said in [
        "Merge undone. “Fictícia, Ana” is an authority again.",
        "1 Work names it again.",
    ] {
        assert!(undone.contains(said), "{said}: {undone}");
    }
    for agent in [700, 701, 702] {
        assert_eq!(named(data.path(), agent), 1, "{agent}");
    }
    assert_status(&request(address, "GET", old, &cat, ""), 200);

    // Nothing left to undo: neither the History offers it nor the page does it.
    let lines = request(address, "GET", history, &cat, "");
    assert!(!lines.contains("Undo the merge of"), "{lines}");
    assert!(lines.contains("Undid a merge of authorities"), "{lines}");
    let twice = request(address, "GET", &page, &cat, "");
    assert_status(&twice, 200);
    assert!(twice.contains("There is nothing to undo here"), "{twice}");
    drop(server);
}

#[test]
fn undoing_a_merge_of_authorities_asks_for_the_permission_the_token_and_the_merge() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    spellings(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let merged = merge(address, &cat, 700, 701, (1, 1));
    let page = offered(&merged).unwrap().to_owned();

    let form = "Content-Type: application/x-www-form-urlencoded\r\n";
    let forged = request(address, "POST", &page, &format!("{cat}{form}"), "csrf=x");
    assert_status(&forged, 403);
    let cir = sign_in(address, "cir");
    let html = format!("{cir}Accept: text/html\r\n");
    let refused = request(address, "GET", &page, &html, "");
    assert_status(&refused, 403);
    assert!(refused.contains("Cataloging"), "{refused}");
    // What is not an authority, and an entry that never was.
    for none in [
        page.replace("autoridade-700", "obra-1"),
        "/equipe/acervo/desfazer/999999/autoridade-700".to_owned(),
    ] {
        assert_status(&request(address, "GET", &none, &cat, ""), 404);
    }
    drop(server);
    assert_eq!(named(data.path(), 701), 1);
}
