// SPDX-License-Identifier: GPL-3.0-or-later
//! The reports that answer by address, and the keys, on the real server
//! (docs/specs/operations/reports.md, "Reports by address").

use std::net::SocketAddr;

use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, start};
use super::institution::{Who, only_runs, refuses};
use super::{STUDIO, import, stacks};

const LIST: &str = "/equipe/relatorios/instituicao";
const KEYS: &str = "/equipe/relatorios/chaves";
const ANSWERS: &str = "q.codes=C0001%0AC0002&q.branch=71&q.since=2026-02-01&q.price=1.5";

/// What the address says: the status and headers, and the JSON.
fn ask(addr: SocketAddr, path: &str, key: Option<&str>) -> (String, Value) {
    let headers = key.map(|key| format!("Authorization: Bearer {key}\r\n"));
    let answer = super::super::send(addr, "GET", path, &headers.unwrap_or_default(), "");
    let (headers, body) = answer.split_once("\r\n\r\n").unwrap();
    (headers.to_owned(), serde_json::from_str(body).unwrap())
}

fn refusal(addr: SocketAddr, path: &str, key: Option<&str>) -> (u16, Value) {
    let (headers, body) = ask(addr, path, key);
    let status = headers.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body)
}

/// The key that the page shows once.
fn new_key(who: &Who, name: &str) -> String {
    let page = who.post(KEYS, &format!("acao=criar&nome={name}&dias=30"));
    assert_status(&page, 200);
    assert!(page.contains("cache-control: no-store"), "{page}");
    let shown = page.split("class=\"report-key\"").nth(1).unwrap();
    let key = shown.split("value=\"").nth(1).unwrap();
    let key = key.split('"').next().unwrap().to_owned();
    assert_eq!(key.len(), 64, "{key}");
    assert!(!who.get(KEYS).contains(&key), "only once");
    key
}

#[test]
fn a_marked_report_answers_a_key_with_the_same_result_while_it_is_valid() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.import("Shelf");
    assert_status(&sender.give(1, "Shelf", "grupo=&subgrupo="), 303);
    let address = format!("/api/v1/reports/1?{ANSWERS}");
    let unauthorized = json!({"error": "unauthorized"});
    assert_eq!(refusal(addr, &address, None), (401, unauthorized.clone()));

    let key = new_key(&sender, "Site");
    let page = sender.get(KEYS);
    assert!(page.contains("Site") && page.contains("None yet"), "{page}");
    refuses(
        &sender.post(KEYS, "acao=criar&nome=&dias=30"),
        "No key was created",
    );
    let not_found = json!({"error": "not_found"});
    assert_eq!(
        refusal(addr, &address, Some(&key)),
        (404, not_found.clone())
    );

    let page = sender.get(&format!("{LIST}/1"));
    assert!(page.contains("Does not answer by address"), "{page}");
    assert!(!page.contains("/api/v1/reports/1"), "{page}");
    let mark = format!("{LIST}/1/endereco");
    assert_status(&sender.post(&mark, "acao=marcar&validade=7"), 400);
    assert_status(&sender.post(&mark, "acao=marcar&validade=60"), 303);
    let page = sender.get(&format!("{LIST}/1"));
    for words in [
        "/api/v1/reports/1",
        "<code>q.codes</code>",
        "Only an administrator",
    ] {
        assert!(page.contains(words), "{words}: {page}");
    }

    let (headers, result) = ask(addr, &address, Some(&key));
    assert!(headers.contains(" 200 "), "{headers} {result}");
    for header in [
        "content-type: application/json",
        "cache-control: no-store",
        "last-modified: ",
    ] {
        assert!(headers.contains(header), "{header}: {headers}");
    }
    assert!(!headers.contains("access-control"), "{headers}");
    assert_eq!(result["title"], "Shelf");
    assert_eq!(result["total"], 2);
    assert_eq!(result["columns"][0], "Barcode");
    assert_eq!(result["rows"][0][0], "C0001");
    assert_eq!(result["rows"][0].as_array().unwrap().len(), 6);

    // The Items change, and the answer is the same until its validity ends.
    db.execute("UPDATE items SET price_cents = 9900", [])
        .unwrap();
    assert_eq!(ask(addr, &address, Some(&key)).1, result);
    let other = address.replace("C0002", "C0003");
    assert_ne!(ask(addr, &other, Some(&key)).1, result);
    db.execute(
        "UPDATE report_results SET ran_at = '2020-01-01T00:00:00Z'",
        [],
    )
    .unwrap();
    let again = ask(addr, &address, Some(&key)).1;
    assert_ne!(again, result);
    assert_eq!(again["total"], 2);
    let listed = sender.get(&format!("{STUDIO}/1/rodar"));
    assert!(listed.contains("by address"), "{listed}");

    // What is wrong names its parameter.
    for (wrong, question) in [
        (address.replace("&q.price=1.5", ""), "q.price"),
        (address.replace("1.5", "1,5x"), "q.price"),
        (address.replace("branch=71", "branch=999"), "q.branch"),
        (format!("{address}&q.colour=red"), "q.colour"),
        (format!("{address}&page=2"), "page"),
    ] {
        let expected = json!({"error": "bad_request", "question": question});
        assert_eq!(
            refusal(addr, &wrong, Some(&key)),
            (400, expected),
            "{wrong}"
        );
    }
    assert_eq!(
        refusal(addr, &address, Some("x")),
        (401, unauthorized.clone())
    );
    for missing in ["/api/v1/reports/99", "/api/v1/reports/abc"] {
        assert_eq!(refusal(addr, missing, Some(&key)), (404, not_found.clone()));
        assert_eq!(refusal(addr, missing, None), (401, unauthorized.clone()));
    }

    // The History has who marked it and who made the key, never the key.
    let trail = sender.get(&format!("{STUDIO}/1/alteracoes"));
    assert!(trail.contains("Report answers by address"), "{trail}");

    let deleted = sender.post(KEYS, "acao=apagar&chave=1&nome=Site");
    assert!(deleted.contains("The key was deleted."), "{deleted}");
    assert_eq!(refusal(addr, &address, Some(&key)), (401, unauthorized));
    assert_status(&sender.post(&mark, "acao=marcar&validade="), 303);
    let page = sender.get(&format!("{LIST}/1"));
    assert!(!page.contains("/api/v1/reports/1"), "{page}");
}

#[test]
fn a_public_report_answers_anybody_and_only_an_administrator_makes_it() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let counted = json!({"version": 2, "entity": "item", "show": {"summary": {
        "groups": [{"field": "home_branch.name"}], "measures": [{"of": {"count": "id"}}]}}});
    let loans = json!({"version": 2, "entity": "loan",
        "show": {"rows": {"columns": [{"field": "id"}]}}});
    for (id, name, body) in [(1, "Counted", &counted), (2, "Loans", &loans)] {
        assert_status(&import(addr, &sender.cookie, name, body), 303);
        assert_status(&sender.give(id, name, "grupo=&subgrupo="), 303);
        let marked = sender.post(&format!("{LIST}/{id}/endereco"), "acao=marcar&validade=5");
        assert_status(&marked, 303);
    }
    let (one, two) = (format!("{LIST}/1/endereco"), format!("{LIST}/2/endereco"));
    refuses(&sender.post(&one, "acao=publicar"), "Nothing was changed");
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, 'system' FROM staff_accounts WHERE login = 'sender'",
        [],
    )
    .unwrap();
    refuses(
        &sender.post(&two, "acao=publicar"),
        "each line of it is about one person",
    );
    assert_status(&sender.post(&one, "acao=publicar"), 303);
    let page = sender.get(&format!("{LIST}/1"));
    assert!(page.contains("Public: it answers anybody"), "{page}");

    let (headers, result) = ask(addr, "/api/v1/reports/1", None);
    assert!(headers.contains(" 200 "), "{headers} {result}");
    for header in [
        "cache-control: public, max-age=",
        "access-control-allow-origin: *",
    ] {
        assert!(headers.contains(header), "{header}: {headers}");
    }
    assert_eq!(result["rows"], json!([["East", 900], ["West", 300]]));
    assert_eq!(refusal(addr, "/api/v1/reports/2", None).0, 401);

    assert_status(&sender.post(&one, "acao=fechar"), 303);
    assert_eq!(refusal(addr, "/api/v1/reports/1", None).0, 401);
}

#[test]
fn a_key_reads_what_its_account_may() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let named = json!({"version": 2, "entity": "patron",
        "show": {"rows": {"columns": [{"field": "surname"}]}}});
    let see = |login: &str| {
        db.execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'see_patrons' FROM staff_accounts WHERE login = ?1",
            [login],
        )
        .unwrap();
    };
    see("sender");
    assert_status(&import(addr, &sender.cookie, "Named", &named), 303);
    assert_status(&sender.give(1, "Named", "grupo=&subgrupo="), 303);
    let mark = format!("{LIST}/1/endereco");
    assert_status(&sender.post(&mark, "acao=marcar&validade=60"), 303);

    // One that only runs reports makes keys, and marks nothing.
    only_runs(&db, "other", &[]);
    let other = Who::new(addr, "other");
    let page = other.get(KEYS);
    assert_status(&page, 200);
    let token = super::super::csrf(&page).to_owned();
    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        other.cookie
    );
    let post = |path: &str, fields: &str| {
        let body = format!("csrf={token}&{fields}");
        super::super::send(addr, "POST", path, &headers, &body)
    };
    let made = post(KEYS, "acao=criar&nome=Sheet&dias=30");
    let key = made.split("size=\"64\" value=\"").nth(1).unwrap();
    let key = key.split('"').next().unwrap();
    assert_status(&post(&mark, "acao=marcar&validade="), 403);
    let forbidden = json!({"error": "forbidden"});
    assert_eq!(
        refusal(addr, "/api/v1/reports/1", Some(key)),
        (403, forbidden)
    );
    see("other");
    let (headers, result) = ask(addr, "/api/v1/reports/1", Some(key));
    assert!(headers.contains(" 200 "), "{headers} {result}");
    // Each answer with a personal field is noted, also the one that was kept.
    ask(addr, "/api/v1/reports/1", Some(key));
    let noted: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'reports.run'
               AND instr(command, '\"surname\"')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(noted, 2);
}
