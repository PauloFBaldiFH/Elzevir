// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron asks for the book of their hold to be returned sooner, on the OPAC and through
//! the API, and sees that their own loan was asked back
//! (docs/specs/circulation/recall.md, items 32 to 35; docs/specs/opac/api.md, item 16d).

use jiff::ToSpan as _;

use super::*;

const RECALL: &str = "/api/v1/patron/holds/{id}/recall";
const LOANS: &str = "/api/v1/patron/loans";
const ASK: &str = "Ask for the book to be returned sooner";
const OWN: &str = "Someone is waiting for this book";

fn moment(days: i64) -> String {
    let at =
        jiff::Zoned::now().with_time_zone(jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap());
    at.checked_add(days.days()).unwrap().to_string()
}

/// Ana waits for the book Bia has for 30 more days, or the other way round when `borrows`,
/// with the request already made. The module is on when `on`.
fn asked_for(data: &Path, borrows: bool, on: bool) -> (Server, SocketAddr, i64) {
    let (server, _, hold) = held(data, "", false);
    drop(server);
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id, enrolled,
                              expires, email)
             SELECT '000456', 'Souza', 'Bia', branch_id, category_id, enrolled, expires,
                    'bia@example.org' FROM patrons WHERE cardnumber = '000123';
         INSERT INTO due_notice_preferences (patron_id, kind, digest)
             SELECT id, 'RECALL', 0 FROM patrons WHERE cardnumber = '000456';
         INSERT INTO circulation_rules (kind, value)
             VALUES ('recalls_allowed', '1'), ('recalls_per_record', '1'), ('renewalsallowed', '5');",
    )
    .unwrap();
    if on {
        db.execute(
            "INSERT INTO module_settings (module, is_on, row_version) VALUES ('recalls', 1, 1)",
            [],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         SELECT i.id, p.id, i.home_branch, ?2, ?3, 0 FROM items i, patrons p
          WHERE i.barcode = '0001' AND p.cardnumber = ?1",
        rusqlite::params![
            if borrows { "000123" } else { "000456" },
            moment(-1),
            moment(30)
        ],
    )
    .unwrap();
    if borrows {
        db.execute(
            "UPDATE holds SET recall_asked_at = ?1, recall_due_before = ?2,
                    recall_loan_id = (SELECT id FROM loans),
                    patron_id = (SELECT id FROM patrons WHERE cardnumber = '000456')",
            [moment(0), moment(40)],
        )
        .unwrap();
    }
    drop(db);
    let (server, address) = start(data);
    (server, address, hold)
}

fn act(address: SocketAddr, patron: &str, path: &str, fields: &str) -> String {
    let headers = format!("{patron}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, fields)
}

/// The value of the hidden field `name`, ready to send.
fn hidden(page: &str, name: &str) -> String {
    let (_, rest) = page
        .split_once(&format!("name=\"{name}\" value=\""))
        .unwrap();
    let value = rest.split_once('"').unwrap().0;
    [
        (":", "%3A"),
        ("[", "%5B"),
        ("]", "%5D"),
        ("/", "%2F"),
        ("+", "%2B"),
    ]
    .into_iter()
    .fold(value.to_owned(), |value, (from, to)| {
        value.replace(from, to)
    })
}

#[test]
fn the_patron_asks_for_the_book_and_withdraws_the_request() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = asked_for(data.path(), false, true);
    let patron = patron_sign_in(address);
    let path = format!("/conta/reservas/{hold}/devolucao");
    let account = request(address, "GET", ACCOUNT, &patron, "");
    assert!(
        account.contains(&format!("<a href=\"{path}\">{ASK}</a>")),
        "{account}"
    );
    let page = request(address, "GET", &path, &patron, "");
    assert_status(&page, 200);
    assert!(
        page.contains("The book is on loan until") && page.contains("must return it by"),
        "{page}"
    );
    assert!(!page.contains("Bia") && !page.contains("Souza"), "{page}");
    let ask = format!(
        "csrf={}&op=pedir&emprestimo={}&prazo={}",
        csrf(&page),
        hidden(&page, "emprestimo"),
        hidden(&page, "prazo")
    );
    assert_status(
        &act(address, &patron, &path, &ask.replace("csrf=", "csrf=x")),
        403,
    );
    let done = follow(address, &patron, &act(address, &patron, &path, &ask));
    assert!(
        done.contains("Request made: the book was asked back.")
            && done.contains("Asked back: it is due on"),
        "{done}"
    );
    // The same page sent again asks for nothing.
    let again = follow(address, &patron, &act(address, &patron, &path, &ask));
    assert!(again.contains("role=\"alert\""), "{again}");

    // Whoever has it gets the message, and the History says the patron asked.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let told: i64 = db
        .query_row(
            "SELECT count(*) FROM notices n JOIN patrons p ON p.id = n.patron_id
             WHERE n.kind = 'RETURN_RECALLED_ITEM' AND p.cardnumber = '000456'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(told, 1);
    let actor: Option<i64> = db
        .query_row(
            "SELECT actor FROM audit_log WHERE kind = 'recalls.ask'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(actor, None);

    let open = request(address, "GET", &path, &patron, "");
    let withdraw = format!("csrf={}&op=retirar", csrf(&open));
    let back = follow(address, &patron, &act(address, &patron, &path, &withdraw));
    assert!(back.contains("Request withdrawn."), "{back}");
    assert!(back.contains(ASK), "{back}");
    // A hold of somebody else says nothing.
    let other = request(address, "GET", "/conta/reservas/999/devolucao", &patron, "");
    assert!(other.contains("location: /conta\r\n"), "{other}");
}

#[test]
fn whoever_has_the_book_sees_that_somebody_waits_and_not_who() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, _) = asked_for(data.path(), true, true);
    let patron = patron_sign_in(address);
    let account = request(address, "GET", ACCOUNT, &patron, "");
    assert!(account.contains(OWN), "{account}");
    assert!(account.contains("name=\"pedido_de_volta\""), "{account}");
    assert!(!account.contains("action=\"/conta/renovar\""), "{account}");
    assert!(
        !account.contains("Bia") && !account.contains("Souza"),
        "{account}"
    );
    let token = api_token(address);
    let (status, _, loans) = api(address, "GET", LOANS, LOANS, Some(&token), "");
    assert_eq!((status, &loans[0]["asked_back"]), (200, &true.into()));
}

#[test]
fn an_application_asks_and_withdraws_through_the_api() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = asked_for(data.path(), false, true);
    let token = api_token(address);
    let me = Some(token.as_str());
    let uri = format!("{HOLDS}/{hold}/recall");
    let send = |method: &str, uri: &str, me| api(address, method, uri, RECALL, me, "");
    let state = || api(address, "GET", HOLDS, HOLDS, me, "").2[0]["recall"]["state"].clone();
    assert_eq!(state(), "possible");
    assert_eq!(send("PUT", &uri, None).0, 401);
    assert_eq!(send("PUT", &format!("{HOLDS}/999/recall"), me).0, 404);
    assert_eq!(send("DELETE", &format!("{HOLDS}/999/recall"), me).0, 404);
    let nothing = send("DELETE", &uri, me);
    assert_eq!(
        (nothing.0, &nothing.2["reason"]),
        (409, &"not_asked".into())
    );
    assert_eq!(send("PUT", &uri, me).0, 204);
    assert_eq!(state(), "asked");
    let again = send("PUT", &uri, me);
    assert_eq!(
        (again.0, &again.2["reason"]),
        (409, &"already_asked".into())
    );
    assert_eq!(send("DELETE", &uri, me).0, 204);
    assert_eq!(state(), "possible");
}

#[test]
fn with_the_module_off_neither_the_page_nor_the_api_has_it() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, hold) = asked_for(data.path(), false, false);
    let patron = patron_sign_in(address);
    let account = request(address, "GET", ACCOUNT, &patron, "");
    assert!(!account.contains(ASK), "{account}");
    assert!(!account.contains("pedido_de_volta"), "{account}");
    let path = format!("/conta/reservas/{hold}/devolucao");
    assert_status(&request(address, "GET", &path, &patron, ""), 404);
    let token = api_token(address);
    let me = Some(token.as_str());
    let (_, _, holds) = api(address, "GET", HOLDS, HOLDS, me, "");
    assert!(holds[0]["recall"].is_null(), "{holds}");
    let uri = format!("{HOLDS}/{hold}/recall");
    assert_eq!(api(address, "PUT", &uri, RECALL, me, "").0, 404);
}
