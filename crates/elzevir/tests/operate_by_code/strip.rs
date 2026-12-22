// SPDX-License-Identifier: GPL-3.0-or-later
//! The header's result strip (interface §22 item 2; barcode-scan.md, item 20; evolution
//! roadmap item W2-01): a reading sent by the strip's script is answered with one line,
//! never with a page, and the line never names the patron.

use std::net::SocketAddr;

use super::super::store_access::{lend_first_item, open};
use super::super::{assert_status, csrf, library, request, sign_in, start, stock};

/// Sends the header's form as the strip's script does and returns the answer.
pub(super) fn reading(
    address: SocketAddr,
    cookie: &str,
    token: &str,
    scope: &str,
    code: &str,
) -> String {
    request(
        address,
        "POST",
        "/equipe/busca",
        &format!("{cookie}HX-Request: true\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!("csrf={token}&escopo={scope}&q={code}"),
    )
}

/// The answer's body.
pub(super) fn body(answer: &str) -> &str {
    answer
        .split_once("\r\n\r\n")
        .map_or(answer, |(_, body)| body)
}

/// Whether `line` is one line of the strip and nothing else: no page, no header, and no
/// patron's name, card number or ID number.
pub(super) fn one_line(line: &str) -> bool {
    let body = body(line).trim();
    body.starts_with("<li class=\"strip-line")
        && body.ends_with("</li>")
        && !body.contains("<html")
        && !body.contains("staff-bar")
        && !["Ana", "Silva", "000123", "529.982.247-25", "52998224725"]
            .iter()
            .any(|patron| body.contains(patron))
}

/// How many check-ins and renewals the audit trail holds.
fn operations(data: &std::path::Path) -> i64 {
    let store = open(data);
    let count = store
        .readers()
        .read(|connection| {
            connection.query_row(
                "SELECT count(*) FROM audit_log WHERE kind IN ('circ.checkin', 'circ.renew')",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    store.shutdown().unwrap();
    count
}

#[test]
fn each_reading_is_answered_with_one_line_that_names_no_patron() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let home = request(address, "GET", "/equipe/barra?escopo=", &cir, "");
    // The strip waits under the bar, empty and hidden, with its count's words.
    assert!(
        home.contains(r#"<section class="bar-strip" id="bar-strip""#)
            && home.contains(r#"data-count="In this sequence: {done} done, {refused} refused.""#)
            && home.contains(r#"<ol class="strip-lines" role="log" aria-live="polite"></ol>"#),
        "{home}"
    );
    let token = csrf(&home).to_owned();

    // A renewal refused: its line says so with the rule's source.
    let refused = reading(address, &cir, &token, "renovacao", "0001");
    assert_status(&refused, 200);
    assert!(
        one_line(&refused)
            && refused.contains(r#"data-outcome="refused""#)
            && refused.contains("Not renewed: 0001.")
            && refused.contains("Source: no circulation rule"),
        "{refused}"
    );
    // The return that follows is done, at the active branch, and the line says it.
    let returned = reading(address, &cir, &token, "devolucao", "0001");
    assert_status(&returned, 200);
    assert!(
        one_line(&returned)
            && returned.contains(r#"data-outcome="done""#)
            && returned.contains(r#"<span class="strip-code">0001</span>"#)
            && returned.contains("Returned: 0001."),
        "{returned}"
    );
    // An Item no longer on loan, and a code that matches nothing: one line each.
    let again = reading(address, &cir, &token, "renovacao", "0001");
    assert!(
        one_line(&again)
            && again.contains("0001 is not on loan.")
            && again.contains(r#"href="/equipe/circulacao/exemplar?codigo=0001""#),
        "{again}"
    );
    let unknown = reading(address, &cir, &token, "devolucao", "999999");
    assert!(
        one_line(&unknown) && unknown.contains(r#"data-outcome="refused""#),
        "{unknown}"
    );
    drop(server);
    // The return is the one operation done, recorded once; the refusals changed nothing.
    assert_eq!(operations(data.path()), 1);
}

#[test]
fn a_scope_the_account_may_not_use_is_refused_on_its_line() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-03-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let token = csrf(&request(address, "GET", "/equipe/barra?escopo=", &cat, "")).to_owned();
    let refused = reading(address, &cat, &token, "devolucao", "0001");
    assert_status(&refused, 403);
    // The fact, the permission asked for and the next step, as the refusal page says them.
    assert!(
        one_line(&refused)
            && refused.contains(r#"data-outcome="refused""#)
            && refused.contains("cat")
            && refused.contains("permission"),
        "{refused}"
    );
    // A forged token still gets the bare refusal.
    assert_status(&reading(address, &cat, "forged", "devolucao", "0001"), 403);
    drop(server);
    assert_eq!(operations(data.path()), 0);
}
