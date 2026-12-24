// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the statement that a patron owes nothing, through the running server
//! (docs/specs/circulation/discharge.md, items 1 to 11; evolution roadmap item Q-01).

use super::{assert_status, csrf, library, request, request_bytes, sign_in, start, stock};
use crate::store_access::{lend_first_item, open};

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

fn contains(page: &str, wanted: &[&str]) {
    for text in wanted {
        assert!(page.contains(text), "{text}: {page}");
    }
}

#[test]
fn a_statement_is_refused_with_the_title_still_out_and_issued_after_the_return() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
    lend_first_item(&store, ana, "2026-12-01T10:00:00-03:00");
    store.shutdown().unwrap();
    let sql = |sql: &str| {
        rusqlite::Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute(sql, [])
            .unwrap()
    };
    let (_server, address) = start(data.path());
    let (record, page) = (
        format!("/equipe/leitores/{ana}"),
        format!("/equipe/leitores/{ana}/quitacao"),
    );
    // The desk without the permission gets the page that explains.
    let html = format!("{}Accept: text/html\r\n", sign_in(address, "cir"));
    let locked = request(address, "GET", &page, &html, "");
    assert_status(&locked, 403);
    contains(&locked, &["Issue the discharge of a patron"]);
    sql("INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'issue_discharges' FROM staff_accounts WHERE login = 'cir'");

    let who = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &who, "");
    let post = |path: &str, body: &str| {
        let token = csrf(&get(&record)).to_owned();
        let body = format!("csrf={token}&{body}");
        request(address, "POST", path, &format!("{who}{FORM}"), &body)
    };

    // Off, as in a new Koha: no link, and the page says who turns it on.
    let link = format!("href=\"{page}\"");
    assert!(!get(&record).contains(&link));
    let off = get(&page);
    contains(
        &off,
        &[
            "This library does not issue discharges.",
            "No statement was issued to this patron.",
        ],
    );
    assert!(!off.contains("Issue the statement on the date"), "{off}");
    assert_status(&post(&page, ""), 422);
    sql("UPDATE circulation_settings SET use_discharge = 1");
    contains(&get(&record), &[&link]);

    // On loan: the title is told, there is no button, and a form sent anyway is refused.
    let stopped = get(&page);
    contains(
        &stopped,
        &[
            "1 item on loan",
            "Dom Casmurro · 0001",
            "?secao=emprestimos",
        ],
    );
    assert!(!stopped.contains("<button type=\"submit\" autofocus>Issue"));
    let refused = post(&page, "");
    assert_status(&refused, 422);
    contains(&refused, &["The statement was not issued", "Dom Casmurro"]);

    // Returned late, with the fine still owed; then paid.
    let back = post("/equipe/circulacao/devolucao", "barcode=0001&desk=1");
    assert!(!back.starts_with("HTTP/1.0 4"), "{back}");
    sql("UPDATE account_lines SET outstanding = 0");
    let ready = get(&page);
    contains(
        &ready,
        &["autofocus>Issue the statement on the date</button>"],
    );
    assert_status(&post(&page, ""), 303);
    let issued = get(&page);
    contains(
        &issued,
        &["Statement issued. Print it below.", "On the date", "Code: "],
    );
    assert!(!get(&page).contains("Statement issued. Print it below."));

    // The paper, only on the record of its patron.
    let from = issued.split_once("<li id=\"discharge-").unwrap().1;
    let number = from.split_once('"').unwrap().0;
    let paper = request_bytes(address, &format!("{page}/{number}/declaracao"), &who);
    assert!(String::from_utf8_lossy(&paper).starts_with("HTTP/1.0 200"));
    assert!(paper.windows(5).any(|bytes| bytes == b"%PDF-"));
    let other = format!("/equipe/leitores/999/quitacao/{number}/declaracao");
    assert_status(&get(&other), 404);

    // The History says it, and the patron goes on borrowing.
    contains(
        &get(&format!("{record}/historico")),
        &["Discharge issued, on the date"],
    );
    let lent = post(
        &format!("{record}/circulacao"),
        "op=lend&barcode=0001&desk=1",
    );
    assert!(!lent.starts_with("HTTP/1.0 4"), "{lent}");
    contains(&get(&page), &["1 item on loan", "Code: "]);
}
