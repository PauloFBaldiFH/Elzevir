// SPDX-License-Identifier: GPL-3.0-or-later
//! Reports written in SQL over the relations of the report model
//! (docs/specs/operations/reports.md, "Relations for SQL"): the page that writes them, where
//! they run, and what the History keeps.

use std::fmt::Write as _;
use std::net::SocketAddr;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::{STUDIO, import_file, run, shelve};

pub(super) fn allow(db: &rusqlite::Connection, permissions: &[&str], logins: &[&str]) {
    for login in logins {
        for permission in permissions {
            db.execute(
                "INSERT INTO staff_permissions (staff_id, permission)
                 SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
                [login, permission],
            )
            .unwrap();
        }
    }
}

/// Sends the form of the page at `path`.
pub(super) fn send(addr: SocketAddr, who: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let token = csrf(&request(addr, "GET", path, who, "")).to_owned();
    let mut form = format!("csrf={token}");
    for (name, value) in fields {
        write!(form, "&{name}=").unwrap();
        for byte in value.bytes() {
            write!(form, "%{byte:02X}").unwrap();
        }
    }
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(addr, "POST", path, &headers, &form)
}

const JOINED: &str = "SELECT work.title AS \"The title\", branch.name, count(*) AS items\r\n\
    FROM item\r\n\
    JOIN instance ON instance.id = item.instance\r\n\
    JOIN work ON work.id = instance.work\r\n\
    JOIN branch ON branch.id = item.home_branch\r\n\
    GROUP BY work.title, branch.name ORDER BY branch.name";

#[test]
fn a_query_is_written_run_saved_and_run_where_the_reports_run() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 120);
    allow(&db, &["report_sql"], &["sender"]);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let blank = format!("{STUDIO}/sql");

    // What the page starts with runs as it is.
    let page = request(addr, "GET", &blank, &sender, "");
    assert_status(&page, 200);
    assert!(page.contains("<code>item</code> · Item"), "{page}");
    assert!(page.contains("<dt><code>home_branch</code></dt>"));
    let text = page.split("autofocus>\n").nth(1).unwrap();
    let first = text
        .split("</textarea>")
        .next()
        .unwrap()
        .replace("&#62;", ">");
    let ran = send(addr, &sender, &blank, &[("sql", &first)]);
    assert_status(&ran, 200);
    assert!(ran.contains("<td>East</td><td>90</td>"), "{ran}");

    let ran = send(addr, &sender, &blank, &[("sql", JOINED)]);
    assert_status(&ran, 200);
    assert!(ran.contains("cache-control: no-store"));
    assert!(ran.contains(">The title</th>"));
    let east = "<td>Tales &#60;of&#62; the sea</td><td>East</td><td>90</td>";
    assert!(ran.contains(east), "{ran}");
    assert!(ran.contains("2 lines in the whole report. Page 1 of 1."));
    // It is not in the library, so leaving would lose it.
    assert!(ran.contains(r#"data-unsaved="true""#));

    let named = [("sql", JOINED), ("name", "By branch"), ("format", "save")];
    let saved = send(addr, &sender, &blank, &named);
    assert_status(&saved, 303);
    let own = format!("{STUDIO}/1/sql");
    assert!(
        saved.contains(&format!("location: {own}?saved=true")),
        "{saved}"
    );
    let kept = request(addr, "GET", &format!("{own}?saved=true"), &sender, "");
    assert!(kept.contains("Saved as revision 1.") && kept.contains(r#"data-unsaved="false""#));

    // From the library it opens where every report runs.
    let opened = request(addr, "GET", &format!("{STUDIO}?id=1"), &sender, "");
    assert!(
        opened.contains(&format!("location: {STUDIO}/1/rodar")),
        "{opened}"
    );
    let shelf = request(addr, "GET", STUDIO, &sender, "");
    assert!(
        shelf.contains(&format!("{own}\">Change the query</a>")),
        "{shelf}"
    );
    let there = format!("{STUDIO}/1/rodar");
    let ran = run(addr, &sender, &there, "");
    assert_status(&ran, 200);
    assert!(ran.contains(east) && ran.contains(&format!("{own}\">Change the query</a>")));
    let file = run(addr, &sender, &there, "format=csv&size=50");
    assert_status(&file, 200);
    assert!(file.contains("The title,name,items"), "{file}");
    assert!(file.contains("Tales <of> the sea,East,90"));

    // The next revision, and one that came in between.
    let again = [
        ("sql", "SELECT id FROM branch"),
        ("name", "By branch"),
        ("revision", "1"),
    ];
    let save = [again.as_slice(), &[("format", "save")]].concat();
    assert_status(&send(addr, &sender, &own, &save), 303);
    let late = send(addr, &sender, &own, &save);
    assert_status(&late, 409);
    assert!(late.contains(r#"name="over" value="2""#), "{late}");
    let over = [again.as_slice(), &[("over", "2")]].concat();
    assert_status(&send(addr, &sender, &own, &over), 303);
    let earlier = request(addr, "GET", &format!("{own}?revision=1"), &sender, "");
    assert!(
        earlier.contains("This is the query of revision 1."),
        "{earlier}"
    );

    // The definition file takes the query to another library, and refuses what cannot run.
    let file = request(addr, "GET", &format!("{STUDIO}/1/definicao"), &sender, "");
    let file = file.split("\r\n\r\n").nth(1).unwrap();
    let came = import_file(addr, &sender, file);
    assert_status(&came, 200);
    assert!(came.contains("SELECT id FROM branch"), "{came}");
    let broken = file.replace("FROM branch", "FROM branches");
    assert_status(&import_file(addr, &sender, &broken), 422);

    let logged: Vec<String> = db
        .prepare("SELECT command FROM audit_log WHERE kind = 'reports.run' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(logged.len(), 4);
    assert!(logged.iter().all(|line| !line.contains("SELECT")));
}

#[test]
fn a_long_answer_is_read_in_pages_from_the_page_that_writes_it() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 120);
    allow(&db, &["report_sql"], &["sender"]);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let blank = format!("{STUDIO}/sql");
    let every = ("sql", "SELECT barcode FROM item ORDER BY barcode");
    let third = [every, ("name", "Codes"), ("page", "3"), ("size", "50")];
    let third = send(addr, &sender, &blank, &third);
    assert_status(&third, 200);
    assert!(
        third.contains("120 lines in the whole report. Page 3 of 3."),
        "{third}"
    );
    assert!(third.contains("<td>C0101</td>") && !third.contains("<td>C0100</td>"));
    // The way to the other pages takes the text along.
    assert!(third.contains(r#"name="sql" value="SELECT barcode FROM item ORDER BY barcode""#));
    let file = send(
        addr,
        &sender,
        &blank,
        &[every, ("name", "Codes"), ("format", "json")],
    );
    assert_status(&file, 200);
    assert!(file.contains("filename*=UTF-8''Codes.json") && file.contains("C0120"));
}

#[test]
fn a_query_that_cannot_run_says_what_to_change_and_where() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    allow(&db, &["report_sql"], &["recipient"]);
    let (_server, addr) = start(data.path());
    let who = sign_in(addr, "recipient");
    let blank = format!("{STUDIO}/sql");
    for (statement, why, place) in [
        (
            "SELECT barcode\r\nFROM elsewhere",
            "There is nothing named “elsewhere” to read.",
            Some("Line 2, column 6"),
        ),
        (
            "SELECT 'ação', colour FROM item",
            "No column is named “colour”.",
            Some("Line 1, column 16"),
        ),
        ("DELETE FROM item", "one query that reads", None),
        ("SELECT date('now')", "Use :today", None),
        (
            "SELECT id FROM item WHERE id = $value",
            "does not take a value as “$value”",
            None,
        ),
        (
            "SELECT random()",
            "The function “random” cannot be used",
            None,
        ),
    ] {
        let page = send(addr, &who, &blank, &[("sql", statement)]);
        assert_status(&page, 422);
        assert!(page.contains(why), "{statement}: {page}");
        if let Some(place) = place {
            assert!(page.contains(place), "{statement}: {page}");
        }
        assert!(page.contains(r#"id="studio-sql""#));
    }
    let refused = [
        ("sql", "SELECT colour FROM item"),
        ("name", "X"),
        ("format", "save"),
    ];
    let refused = send(addr, &who, &blank, &refused);
    assert_status(&refused, 409);
    assert!(
        refused.contains("Not saved: this query cannot run."),
        "{refused}"
    );
    // The account may write queries and not download.
    let file = [("sql", "SELECT id FROM item"), ("format", "csv")];
    assert_status(&send(addr, &who, &blank, &file), 403);
    // A source of before keeps its form, with what a sample is.
    let sample = send(
        addr,
        &who,
        &blank,
        &[("sql", "SELECT item_id FROM inventory_v1")],
    );
    assert!(
        sample.contains("the first 1,000 rows of its source"),
        "{sample}"
    );

    // Without the permission there is no page, and nothing runs.
    let other = sign_in(addr, "other");
    assert_status(&request(addr, "GET", &blank, &other, ""), 403);
    let token = csrf(&request(addr, "GET", STUDIO, &other, "")).to_owned();
    let headers = format!("{other}Content-Type: application/x-www-form-urlencoded\r\n");
    let form = format!("csrf={token}&sql=SELECT+id+FROM+item");
    assert_status(&request(addr, "POST", &blank, &headers, &form), 403);
}

#[test]
fn a_query_shows_a_patron_only_to_who_may_see_patrons_and_the_history_says_what_it_read() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires) VALUES
            (71, 'P71', 'Fictional', 'Ada', 71, 71, '2024-01-01', '2030-01-01'),
            (72, 'P72', 'Elsewhere', 'Bo', 72, 71, '2024-01-01', '2030-01-01');
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 71 FROM staff_accounts WHERE login IN ('sender', 'recipient');",
    )
    .unwrap();
    allow(&db, &["report_sql"], &["sender", "recipient"]);
    allow(&db, &["see_patrons"], &["sender"]);
    allow(&db, &["staff_accounts"], &["other"]);
    let (_server, addr) = start(data.path());
    let (sender, recipient) = (sign_in(addr, "sender"), sign_in(addr, "recipient"));
    let blank = format!("{STUDIO}/sql");
    let names = [("sql", "SELECT name, card_number FROM patron")];

    let page = request(addr, "GET", &blank, &recipient, "");
    assert!(page.contains("<code>patron</code>"), "{page}");
    assert!(!page.contains("<code>card_number</code>"));
    let refused = send(addr, &recipient, &blank, &names);
    assert_status(&refused, 403);
    assert!(
        refused.contains("needs the permission “See patrons"),
        "{refused}"
    );
    assert!(!refused.contains("Fictional") && !refused.contains("P71"));
    // The same relation, without who it is.
    let counted = [("sql", "SELECT count(*) AS patrons, min(id) FROM patron")];
    let counted = send(addr, &recipient, &blank, &counted);
    assert!(counted.contains("<td>1</td><td>71</td>"), "{counted}");

    assert!(request(addr, "GET", &blank, &sender, "").contains("<code>card_number</code>"));
    let shown = send(addr, &sender, &blank, &names);
    assert_status(&shown, 200);
    assert!(
        shown.contains("<td>Fictional, Ada</td><td>P71</td>"),
        "{shown}"
    );
    // Of the granted branches only.
    assert!(!shown.contains("Elsewhere"));

    let manager = sign_in(addr, "other");
    let trail = |login: &str| {
        let sql = "SELECT id FROM staff_accounts WHERE login = ?1";
        let id: i64 = db.query_row(sql, [login], |row| row.get(0)).unwrap();
        let path = format!("/equipe/admin/perfis/contas/{id}/historico");
        request(addr, "GET", &path, &manager, "")
    };
    let read = "with patron data: Name (surname, preferred or first name), Card number";
    assert!(trail("sender").contains(read), "{}", trail("sender"));
    assert!(!trail("recipient").contains("with patron data"));
}
