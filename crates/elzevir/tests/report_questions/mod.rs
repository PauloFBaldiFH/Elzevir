// SPDX-License-Identifier: GPL-3.0-or-later
//! A saved report that asks something runs from a plain form
//! (docs/specs/operations/reports.md, "Report questions").

use std::fmt::Write as _;
use std::net::SocketAddr;

use serde_json::{Value, json};

use super::report_favorites::sharing_accounts;
use super::{assert_status, csrf, request, sign_in, start};

const STUDIO: &str = "/equipe/relatorios/estudio";

/// Items by a pasted list of barcodes, some branches, and a day, or by their location.
fn by_barcodes() -> Value {
    json!({
        "version": 2, "entity": "item",
        "questions": [
            {"name": "codes", "title": "Barcodes"}, {"name": "branch"}, {"name": "since"},
            {"name": "price"}
        ],
        "show": {"rows": {
            "columns": [
                {"field": "barcode"}, {"field": "instance.work.title", "title": "Title"},
                {"field": "home_branch.name"}, {"field": "price"}, {"field": "last_seen"},
                {"field": "lost"}
            ],
            "order": [{"by": "id"}]
        }},
        "filter": {"all": [
            {"where": {"field": "barcode", "is": {"one_of_answers": "codes"}}},
            {"where": {"field": "home_branch.id", "is": {"one_of_answers": "branch"}}},
            {"where": {"field": "last_seen", "is": {"less": {"question": "since"}}}},
            {"where": {"field": "price", "is": {"at_least": {"question": "price"}}}}
        ]}
    })
}

/// 1,200 Items, C0001 to C1200, every fourth one in the second branch.
fn stacks(db: &rusqlite::Connection) {
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (71, 'East'), (72, 'West');
         INSERT INTO circulation_policies (id, name) VALUES (71, 'Shelf');
         INSERT INTO works (id, title) VALUES (71, 'Tales <of> the sea');
         INSERT INTO instances (id, work_id, title) VALUES (71, 71, 'Tales');
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1200)
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            lost, last_seen, price_cents)
         SELECT 7000 + i, 71, printf('C%04d', i), CASE WHEN i % 4 THEN 71 ELSE 72 END, 71, 71,
                i = 2, '2026-01-05', 1050 FROM n;",
    )
    .unwrap();
}

fn import(addr: SocketAddr, who: &str, name: &str, definition: &Value) -> String {
    let token = csrf(&request(addr, "GET", STUDIO, who, "")).to_owned();
    let file = json!({"version": 1, "name": name, "definition": {"blocks": definition}});
    let part = "--part\r\nContent-Disposition: form-data; name=";
    let body = format!(
        "{part}\"csrf\"\r\n\r\n{token}\r\n{part}\"file\"; filename=\"r.json\"\r\n\
         Content-Type: application/json\r\n\r\n{file}\r\n--part--\r\n"
    );
    let headers = format!("{who}Content-Type: multipart/form-data; boundary=part\r\n");
    request(addr, "POST", &format!("{STUDIO}/importar"), &headers, &body)
}

fn run(addr: SocketAddr, who: &str, path: &str, answers: &str) -> String {
    let form = request(addr, "GET", path, who, "");
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={}&{answers}", csrf(&form));
    request(addr, "POST", path, &headers, &body)
}

#[test]
fn a_saved_report_asks_and_runs_with_a_plain_form() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let opened = import(addr, &sender, "By barcode", &by_barcodes());
    assert_status(&opened, 303);
    let path = format!("{STUDIO}/1/rodar");
    assert!(opened.contains(&format!("location: {path}")), "{opened}");

    let form = request(addr, "GET", &path, &sender, "");
    assert_status(&form, 200);
    assert!(form.contains(r#"<label for="q-codes">Barcodes</label>"#));
    assert!(form.contains(r#"<textarea id="q-codes" name="q.codes""#));
    assert!(form.contains("<legend>Home branch</legend>"));
    let east = form.find(r#"name="q.branch" value="71""#).unwrap();
    assert!(east < form.find(r#"name="q.branch" value="72""#).unwrap());
    assert!(form.contains(r#"<input type="date" id="q-since""#));
    assert!(form.contains(r#"inputmode="decimal""#));
    assert!(!form.contains("report-lines"));

    // A thousand barcodes, most of them of the shelf, with the noise of a pasted column.
    let codes = (201..=1200).fold(String::new(), |mut codes, i| {
        write!(codes, "+C{i:04}%0D%0A").unwrap();
        codes
    });
    let answers = format!("q.codes={codes}%0D%0A&q.branch=71&q.since=2026-02-01&q.price=10.50");
    let lines = run(addr, &sender, &path, &answers);
    assert_status(&lines, 200);
    assert!(lines.contains("cache-control: no-store"));
    assert!(lines.contains("The first 200 of 750 lines."));
    assert_eq!(lines.matches("<td>East</td>").count(), 200);
    assert!(!lines.contains("<td>West</td>") && !lines.contains("<td>C0204</td>"));
    assert!(lines.contains(
        "<td>C0201</td><td>Tales &#60;of&#62; the sea</td><td>East</td><td>10.50</td>\
         <td>2026-01-05</td><td>No</td>"
    ));
    assert!(lines.contains(r#"<th scope="col">Home branch · "#));
    // The answers stay, to be changed and run again.
    assert!(lines.contains("C1200") && lines.contains(r#"value="71" checked"#));
    let both = "q.codes=C0002%0AC0004&q.branch=71&q.branch=72&q.since=2026-02-01&q.price=0";
    let two = run(addr, &sender, &path, both);
    assert!(two.contains("2 lines, the whole report.") && two.contains("<td>Yes</td>"));
    let none = run(addr, &sender, &path, &both.replace("C000", "D000"));
    assert!(none.contains("No line passes the filter"));

    // What was run is listed, and what was answered is nowhere.
    let studio = request(addr, "GET", STUDIO, &sender, "");
    assert_eq!(studio.matches("data-studio-run").count(), 3);
    let kept: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE command LIKE '%C0002%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, 0);
}

#[test]
fn a_wrong_answer_is_refused_at_its_field_and_nothing_runs() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    assert_status(&import(addr, &sender, "By barcode", &by_barcodes()), 303);
    let path = format!("{STUDIO}/1/rodar");

    let wrong = "q.codes=C0001&q.branch=73&q.since=2026-02-30&q.price=ten";
    let page = run(addr, &sender, &path, wrong);
    assert_status(&page, 422);
    let at = |field: &str, mistake: &str| {
        let id = format!("id=\"m-{field}\">");
        page.split_once(&id)
            .is_some_and(|(_, after)| after.starts_with(mistake))
    };
    assert!(!page.contains("id=\"m-codes\""));
    assert!(at("branch", "This value is not in the list"));
    assert!(at("since", "This is not a date of the calendar"));
    assert!(at("price", "This is not an amount"));
    assert!(page.contains("C0001") && page.contains(r#"value="ten""#));
    // The page opens on the first answer to mend, and the header takes no focus from it.
    let (header, form) = page.split_once("class=\"report-questions\"").unwrap();
    assert!(!header.contains(" autofocus>"));
    assert_eq!(form.matches(" autofocus").count(), 1);
    assert!(form.contains(r#"name="q.branch" value="71" autofocus"#));
    assert!(!page.contains("report-lines"));

    let empty = run(addr, &sender, &path, "q.codes=%0D%0A");
    assert_eq!(empty.matches("This question needs an answer.").count(), 4);

    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let forged = request(addr, "POST", &path, &headers, "csrf=x&q.codes=C0001");
    assert_status(&forged, 403);
    assert_status(&request(addr, "GET", &path, "", ""), 303);
    let runs: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind LIKE 'reports.run%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(runs, 0);
}

#[test]
fn a_report_of_version_2_is_kept_shared_and_opened_where_it_runs() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let (sender, recipient) = (sign_in(addr, "sender"), sign_in(addr, "recipient"));
    let lost = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.name", "title": "Branch"}],
            "measures": [{"of": {"count": "id"}}, {"of": {"sum": "price"}}]
        }}
    });
    assert_status(&import(addr, &sender, "Shelf value", &lost), 303);
    // The title is taken, and a field that does not exist is not a definition.
    assert_status(&import(addr, &sender, "Shelf value", &lost), 409);
    let mut unknown = lost.clone();
    unknown["show"]["summary"]["groups"][0]["field"] = "home_branch.rowid".into();
    assert_status(&import(addr, &sender, "Other", &unknown), 422);

    let get = |who: &str, path: &str| request(addr, "GET", &format!("{STUDIO}{path}"), who, "");
    let runs_at = format!("location: {STUDIO}/1/rodar");
    for editor in ["?id=1", "?id=1&copy_revision=1", "/1/historico?edit=true"] {
        assert!(get(&sender, editor).contains(&runs_at), "{editor}");
    }
    let library = get(&sender, "");
    assert!(library.contains("/1/rodar\">Run report</a>") && !library.contains("copy_revision"));
    let history = get(&sender, "/1/historico");
    assert!(history.contains("home_branch.name") && !history.contains("copy_revision"));
    assert!(get(&sender, "/1/definicao").contains(r#""entity":"item""#));

    let own = run(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    assert_status(&own, 200);
    assert!(
        own.contains("<td>East</td><td>900</td><td>9450.00</td>"),
        "{own}"
    );
    assert!(own.contains("<td>West</td><td>300</td><td>3150.00</td>"));

    let received = format!("{STUDIO}/recebido/1/1");
    assert_status(&request(addr, "GET", &received, &recipient, ""), 404);
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let grant = format!("csrf={}&revision=1&login=recipient", csrf(&history));
    let share = format!("{STUDIO}/1/compartilhar");
    assert_status(&request(addr, "POST", &share, &headers, &grant), 303);
    let page = run(addr, &recipient, &received, "");
    assert_status(&page, 200);
    assert!(page.contains("<td>East</td><td>900</td>"));
    assert_status(&get(&recipient, "/1/rodar"), 404);
}
