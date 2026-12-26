// SPDX-License-Identifier: GPL-3.0-or-later
//! The header's first reading executes (interface §22 item 2; decision F-07; evolution
//! roadmap item W2-01): the bar's form is a `POST`, and without scripts the answer is the
//! scope's desk with the result, at the session's active branch.

use std::net::SocketAddr;

use super::super::store_access::{lend_first_item, open};
use super::super::{assert_status, csrf, library, request, send, sign_in, start, stock};

/// The page under its header.
fn in_main(page: &str) -> &str {
    page.split_once("<main").map_or(page, |(_, main)| main)
}

/// Sends the header's form and returns the answer.
fn bar(address: SocketAddr, cookie: &str, token: &str, scope: &str, code: &str) -> String {
    request(
        address,
        "POST",
        "/equipe/busca",
        &format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&escopo={scope}&q={code}"),
    )
}

/// The branch each check-in was recorded at, oldest first.
fn checkin_desks(data: &std::path::Path) -> Vec<i64> {
    let store = open(data);
    let desks = store
        .readers()
        .read(|connection| {
            let mut statement = connection.prepare(
                "SELECT json_extract(command, '$.Circulation.Checkin.desk') FROM audit_log
                 WHERE kind = 'circ.checkin' ORDER BY seq",
            )?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<i64>, _>>()
        })
        .unwrap();
    store.shutdown().unwrap();
    desks
}

#[test]
fn the_first_reading_returns_the_item_at_the_active_branch() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let home = request(address, "GET", "/equipe/barra?escopo=devolucao", &cir, "");
    // The bar's form sends a POST with the session's token (§22 item 2).
    assert!(
        home.contains(
            r#"<form class="search-row" action="/equipe/busca" method="post" role="search">"#
        ),
        "{home}"
    );
    let token = csrf(&home).to_owned();

    // The session is at the annex, the Item's home: returned, nothing to send.
    let back = bar(address, &cir, &token, "devolucao", "0001");
    assert_status(&back, 200);
    assert!(
        back.contains("Returned: 0001.")
            && !back.contains("Send it to")
            && back.contains(r#"value="" autofocus data-scan"#)
            && !in_main(&back).contains("Silva")
            && back.contains(r#"name="volta" value="/equipe/circulacao/devolucao""#),
        "{back}"
    );
    // Read again at once, the desk says that it was already returned.
    let again = bar(address, &cir, &token, "devolucao", "0001");
    assert_status(&again, 200);
    assert!(
        again.contains("0001 had already been returned at "),
        "{again}"
    );

    // Moved to Ana's branch, the same reading sends the Item home to the annex.
    let moved = request(
        address,
        "POST",
        "/equipe/unidade",
        &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&unidade=1&volta=/equipe"),
    );
    assert_status(&moved, 303);
    drop(server);
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-03T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let token = csrf(&request(address, "GET", "/equipe/barra?escopo=", &cir, "")).to_owned();
    let sent = bar(address, &cir, &token, "devolucao", "0001");
    assert_status(&sent, 200);
    assert!(sent.contains("Send it to Anexo."), "{sent}");
    drop(server);
    // Each check-in, the repeated one included, is recorded at the branch the
    // session was at.
    assert_eq!(checkin_desks(data.path()), [2, 2, 1]);
}

/// The network has the desk send a returned Item by a button, or takes no return at all here
/// (docs/specs/circulation/branch-rules.md, items 7 and 8).
#[test]
fn the_desk_sends_the_item_by_hand_or_says_where_it_is_returned() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let token = csrf(&request(address, "GET", "/equipe/barra?escopo=", &cir, "")).to_owned();
    let post = |to: &str, body: &str| {
        request(
            address,
            "POST",
            to,
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&{body}"),
        )
    };
    // At Ana's branch; the Item belongs to the annex.
    assert_status(&post("/equipe/unidade", "unidade=1&volta=/equipe"), 303);
    let database = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let choose = |set: &str| {
        let sql = format!("UPDATE circulation_settings SET row_version = 1, {set}");
        assert_eq!(database.execute(&sql, []).unwrap(), 1);
    };
    let count = |table: &str| -> i64 {
        let sql = format!("SELECT count(*) FROM {table}");
        database.query_row(&sql, [], |row| row.get(0)).unwrap()
    };

    choose("return_at = 'homebranch'");
    let refused = bar(address, &cir, &token, "devolucao", "0001");
    assert!(
        refused.contains("Nothing was returned: the library chose at which branches")
            && refused.contains("Return it at Anexo."),
        "{refused}"
    );
    // The record of the patron and the page of transfers say it too, with the branch.
    let record = post(
        &format!("/equipe/leitores/{ana}/circulacao"),
        "desk=1&op=return:0001",
    );
    assert!(record.contains("Return it at Anexo."), "{record}");
    let moved = post(
        "/equipe/circulacao/transferencias",
        "desk=1&to=2&barcode=0001&op=send",
    );
    assert!(moved.contains("Return it at Anexo."), "{moved}");
    assert_eq!((count("loans"), count("transfers")), (1, 0));

    choose("return_at = 'anywhere', send_back_at_once = 0");
    let asked = bar(address, &cir, &token, "devolucao", "0001");
    assert!(
        asked.contains("It belongs at Anexo: send it there.")
            && asked.contains(r#"<input type="hidden" name="to" value="2">"#),
        "{asked}"
    );
    assert_eq!((count("loans"), count("transfers")), (0, 0));
    let sent = post(
        "/equipe/circulacao/transferencias",
        "desk=1&to=2&barcode=0001&op=send",
    );
    assert_status(&sent, 200);
    assert_eq!(count("transfers"), 1);
}

#[test]
fn the_first_reading_renews_and_a_refusal_stays_in_sight() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let token = csrf(&request(address, "GET", "/equipe/barra?escopo=", &cir, "")).to_owned();
    // No rule gives renewals: the refusal names the barcode and the rule, not the patron.
    let refused = bar(address, &cir, &token, "renovacao", "0001");
    assert_status(&refused, 422);
    assert!(
        refused.contains("0001")
            && refused.contains("Source: no circulation rule")
            && !in_main(&refused).contains("Silva"),
        "{refused}"
    );
    let unknown = bar(address, &cir, &token, "renovacao", "999999");
    assert_status(&unknown, 422);
    drop(server);
}

#[test]
fn the_bar_form_is_checked_like_any_other() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let token = csrf(&request(address, "GET", "/equipe/barra?escopo=", &cir, "")).to_owned();
    // A search scope goes where the GET goes.
    let search = bar(address, &cir, &token, "leitores", "Ana");
    assert_status(&search, 303);
    assert!(
        search.contains("location: /equipe/leitores?q=Ana"),
        "{search}"
    );
    // An empty reading opens the desk; an unknown scope is a bad request.
    let empty = send(
        address,
        "POST",
        "/equipe/busca",
        &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&escopo=devolucao&q="),
    );
    assert!(
        empty.contains("location: /equipe/circulacao/devolucao"),
        "{empty}"
    );
    assert_status(&bar(address, &cir, &token, "nada", "x"), 400);
    // A forged token, and an account without circulation, are refused.
    assert_status(&bar(address, &cir, "forged", "devolucao", "0001"), 403);
    let cat = sign_in(address, "cat");
    let cat_token = csrf(&request(address, "GET", "/equipe/barra?escopo=", &cat, "")).to_owned();
    assert_status(&bar(address, &cat, &cat_token, "devolucao", "0001"), 403);
    drop(server);
}
