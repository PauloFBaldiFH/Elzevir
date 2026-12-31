// SPDX-License-Identifier: GPL-3.0-or-later
//! Asking for a book on loan back from the queue of its title
//! (docs/specs/circulation/recall.md, items 1, 16 and 19 to 26; card H-01a).

use jiff::ToSpan as _;

use super::*;

const LIST: &str = "/equipe/circulacao/pedidos-de-devolucao";

/// The library of [`queued`] with Item 0002 lent for 30 days to the patron in position 5, and
/// a rule that lets each patron ask for one book of a title back. Returns the patrons, the
/// title, and the borrower.
fn lent(data: &Path) -> (Vec<i64>, i64, i64) {
    let (ids, instance) = queued(data);
    let borrower = *ids.get(4).unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute("DELETE FROM holds WHERE patron_id = ?1", [borrower])
        .unwrap();
    db.execute(
        "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         SELECT id, ?1, home_branch, ?2, ?3, 0 FROM items WHERE barcode = '0002'",
        rusqlite::params![
            borrower,
            format!("{}T10:00:00-03:00[America/Sao_Paulo]", today()),
            format!("{}T23:59:00-03:00[America/Sao_Paulo]", today() + 30.days()),
        ],
    )
    .unwrap();
    db.execute_batch(
        "INSERT INTO circulation_rules (kind, value)
             VALUES ('recalls_allowed', '3'), ('recalls_per_record', '1'), ('renewalsallowed', '5');
         INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'manage_recalls' FROM staff_accounts WHERE login = 'fila';",
    )
    .unwrap();
    (ids, instance, borrower)
}

fn turn_on(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let changed = db
        .execute(
            "INSERT INTO module_settings (module, is_on, row_version) VALUES ('recalls', 1, 1)",
            [],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

fn get(address: SocketAddr, who: &str, path: &str) -> String {
    request(address, "GET", path, who, "")
}

fn post(address: SocketAddr, who: &str, path: &str, fields: &str) -> String {
    request(
        address,
        "POST",
        path,
        &format!("{who}Content-Type: application/x-www-form-urlencoded\r\n"),
        fields,
    )
}

#[test]
fn a_book_is_asked_back_from_the_queue_and_neither_patron_is_named() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance, borrower) = lent(data.path());
    turn_on(data.path());
    let (first, _) = hold_of(data.path(), ids[0]);
    let (second, _) = hold_of(data.path(), ids[1]);
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");

    // Only the first of the queue may ask.
    let queue = get(address, &who, &format!("{TITLES}/{instance}"));
    let link = format!("{LIST}/{first}");
    assert!(queue.contains(&format!("href=\"{link}\"")), "{queue}");
    assert!(!queue.contains(&format!("{LIST}/{second}\"")), "{queue}");
    let refused = get(address, &who, &format!("{LIST}/{second}"));
    assert_status(&refused, 200);
    assert!(refused.contains("role=\"alert\""), "{refused}");
    assert!(!refused.contains("value=\"pedir\""), "{refused}");

    let page = get(address, &who, &link);
    assert_status(&page, 200);
    assert!(page.contains("Item 0002, on loan until"), "{page}");
    assert!(page.contains("It will be due on"), "{page}");
    let hidden = |name: &str| {
        let value = after(&page, &format!("name=\"{name}\" value=\""));
        value
            .replace(':', "%3A")
            .replace('[', "%5B")
            .replace(']', "%5D")
            .replace('/', "%2F")
    };
    let ask = format!(
        "csrf={}&op=pedir&emprestimo={}&prazo={}",
        csrf(&page),
        hidden("emprestimo"),
        hidden("prazo"),
    );
    let asked = post(address, &who, &link, &ask);
    assert_status(&asked, 303);
    let said = get(address, &who, &link);
    assert!(said.contains("The book was asked back."), "{said}");
    assert!(said.contains("value=\"retirar\""), "{said}");
    // The same page sent again changes nothing.
    assert_status(&post(address, &who, &link, &ask), 422);

    // The list and the page name nobody; the borrower's record does not say who asked.
    let list = get(address, &who, LIST);
    assert!(list.contains(&format!("href=\"{link}\"")), "{list}");
    let record = get(address, &who, &format!("/equipe/leitores/{borrower}"));
    assert!(record.contains("Asked back: was due on"), "{record}");
    for page in [&list, &said] {
        assert!(!page.contains("Leitor "), "{page}");
    }
    assert!(!record.contains("Leitor 01"), "{record}");

    let back = post(
        address,
        &who,
        &link,
        &format!("csrf={}&op=retirar", csrf(&said)),
    );
    assert_status(&back, 303);
    let list = get(address, &who, LIST);
    assert!(!list.contains(&link), "{list}");
    drop(server);
}

#[test]
fn with_the_module_off_or_without_the_permission_nothing_is_there() {
    let data = tempfile::tempdir().unwrap();
    let (ids, instance, _) = lent(data.path());
    let (first, _) = hold_of(data.path(), ids[0]);
    let (server, address) = start(data.path());
    let who = sign_in(address, "fila");
    let queue = get(address, &who, &format!("{TITLES}/{instance}"));
    assert!(!queue.contains("pedidos-de-devolucao"), "{queue}");
    assert_status(&get(address, &who, LIST), 404);
    drop(server);

    turn_on(data.path());
    let (server, address) = start(data.path());
    let who = sign_in(address, "res");
    let queue = get(address, &who, &format!("{TITLES}/{instance}"));
    assert_status(&queue, 200);
    assert!(!queue.contains("pedidos-de-devolucao"), "{queue}");
    assert_status(&get(address, &who, &format!("{LIST}/{first}")), 403);
    drop(server);
}
