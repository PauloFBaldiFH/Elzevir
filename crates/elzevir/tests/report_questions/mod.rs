// SPDX-License-Identifier: GPL-3.0-or-later
//! A saved report that asks something runs from a plain form
//! (docs/specs/operations/reports.md, "Report questions").

mod address;
mod converted;
mod deliveries;
mod editor;
mod files;
mod institution;
mod kept;
mod loans;
mod numbers;
mod panel;
mod patrons;
mod pressed;
mod schedules;
mod sending;
mod slots;
mod statement_questions;
mod statements;
mod summaries;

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
    shelve(db, 1200);
}

fn shelve(db: &rusqlite::Connection, items: usize) {
    db.execute_batch(&format!(
        "INSERT INTO branches (id, name) VALUES (71, 'East'), (72, 'West');
         INSERT INTO circulation_policies (id, name) VALUES (71, 'Shelf');
         INSERT INTO works (id, title) VALUES (71, 'Tales <of> the sea');
         INSERT INTO instances (id, work_id, title) VALUES (71, 71, 'Tales');
         WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {items})
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            lost, last_seen, price_cents)
         SELECT 7000 + i, 71, printf('C%04d', i), CASE WHEN i % 4 THEN 71 ELSE 72 END, 71, 71,
                i = 2, '2026-01-05', 1050 FROM n;"
    ))
    .unwrap();
}

/// Saves a new report as the page of the blocks does.
fn keep(addr: SocketAddr, who: &str, name: &str, definition: &Value) -> String {
    let form = editor::form(0, name, &definition.to_string());
    run(addr, who, &format!("{STUDIO}/montar"), &form)
}

/// Sends the definition file of a report.
fn import(addr: SocketAddr, who: &str, name: &str, definition: &Value) -> String {
    let file = json!({"version": 1, "name": name, "definition": {"blocks": definition}});
    import_file(addr, who, &file.to_string())
}

fn import_file(addr: SocketAddr, who: &str, file: &str) -> String {
    let token = csrf(&request(addr, "GET", STUDIO, who, "")).to_owned();
    let part = "--part\r\nContent-Disposition: form-data; name=";
    let body = format!(
        "{part}\"csrf\"\r\n\r\n{token}\r\n{part}\"file\"; filename=\"r.json\"\r\n\
         Content-Type: application/json\r\n\r\n{file}\r\n--part--\r\n"
    );
    let headers = format!("{who}Content-Type: multipart/form-data; boundary=part\r\n");
    request(addr, "POST", &format!("{STUDIO}/importar"), &headers, &body)
}

/// The answer of a report, with each number that opens its rows as plain text.
fn run(addr: SocketAddr, who: &str, path: &str, answers: &str) -> String {
    let mut page = send(addr, who, path, answers);
    while let Some((before, rest)) = page.split_once(r#"<button name="cell""#) {
        let text = rest.split_once('>').unwrap().1;
        page = format!("{before}{}", text.replacen("</button>", "", 1));
    }
    page
}

fn send(addr: SocketAddr, who: &str, path: &str, answers: &str) -> String {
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
    let opened = keep(addr, &sender, "By barcode", &by_barcodes());
    assert_status(&opened, 303);
    let path = format!("{STUDIO}/1/rodar");
    assert!(
        opened.contains(&format!("location: {STUDIO}/1/montar")),
        "{opened}"
    );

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
    assert!(lines.contains("750 lines in the whole report. Page 1 of 15."));
    assert_eq!(lines.matches("<td>East</td>").count(), 50);
    assert!(!lines.contains("<td>West</td>") && !lines.contains("<td>C0204</td>"));
    assert!(lines.contains(
        "<td>C0201</td><td>Tales &#60;of&#62; the sea</td><td>East</td><td>10.50</td>\
         <td>2026-01-05</td><td>No</td>"
    ));
    assert!(lines.contains(">Home branch · Name</button></th>"));
    // The answers stay, to be changed and run again.
    assert!(lines.contains("C1200") && lines.contains(r#"value="71" checked"#));
    let both = "q.codes=C0002%0AC0004&q.branch=71&q.branch=72&q.since=2026-02-01&q.price=0";
    let two = run(addr, &sender, &path, both);
    assert!(
        two.contains("2 lines in the whole report. Page 1 of 1.") && two.contains("<td>Yes</td>")
    );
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
    assert_status(&keep(addr, &sender, "By barcode", &by_barcodes()), 303);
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
    // The page opens on the first answer to mend.
    let (_, form) = page.split_once("class=\"report-questions\"").unwrap();
    assert_eq!(form.matches(" autofocus").count(), 1);
    let (before, _) = form.split_once(" autofocus").unwrap();
    assert!(before.contains(r#"name="q.branch""#) && !before.contains(r#"value="71""#));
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
    assert_status(&keep(addr, &sender, "Shelf value", &lost), 303);
    // The title is taken, and a field that does not exist is not a definition.
    assert_status(&keep(addr, &sender, "Shelf value", &lost), 409);
    let mut unknown = lost.clone();
    unknown["show"]["summary"]["groups"][0]["field"] = "home_branch.rowid".into();
    assert_status(&keep(addr, &sender, "Other", &unknown), 422);

    let get = |who: &str, path: &str| request(addr, "GET", &format!("{STUDIO}{path}"), who, "");
    let runs_at = format!("location: {STUDIO}/1/rodar");
    assert!(get(&sender, "?id=1").contains(&runs_at));
    let copy = get(&sender, "?id=1&copy_revision=1");
    assert!(copy.contains("the blocks of “Shelf value”, revision 1."));
    assert!(copy.contains(r#"name="revision" value="0""#) && copy.contains("home_branch.name"));
    let blocks = format!("location: {STUDIO}/1/montar?revision=1");
    assert!(get(&sender, "/1/historico?edit=true").contains(&blocks));
    let library = get(&sender, "");
    assert!(library.contains("/1/rodar\">Run report</a>") && library.contains("copy_revision=1"));
    let history = get(&sender, "/1/historico");
    assert!(history.contains("home_branch.name") && history.contains("copy_revision=1"));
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
    assert!(page.contains("/recebido/1/1?copy=true\">Make a copy</a>"));
    let copy = get(&recipient, "/recebido/1/1?copy=true");
    assert!(copy.contains(r#"value="Shelf value""#) && copy.contains("home_branch.name"));
    assert_status(&get(&recipient, "/1/rodar"), 404);
}

#[test]
fn every_line_is_reached_by_pages_and_a_column_sorts_the_whole_report() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let west = json!({
        "version": 2, "entity": "item", "questions": [{"name": "branch"}],
        "show": {"rows": {
            "columns": [{"field": "barcode"}, {"field": "lost"}], "order": [{"by": "id"}]
        }},
        "filter": {"where": {"field": "home_branch.id", "is": {"equal": {"question": "branch"}}}}
    });
    assert_status(&keep(addr, &sender, "West", &west), 303);
    let path = format!("{STUDIO}/1/rodar");
    let page = |view: &str| {
        let page = run(addr, &sender, &path, &format!("q.branch=72&{view}"));
        assert_status(&page, 200);
        page
    };
    let barcodes = |page: &str| -> Vec<String> {
        let cells = page.split("<tr><td>").skip(1);
        cells.map(|cell| cell.chars().take(5).collect()).collect()
    };

    let mut seen = Vec::new();
    for number in 1..=3 {
        let lines = page(&format!("size=100&page={number}"));
        assert!(lines.contains(&format!(
            "300 lines in the whole report. Page {number} of 3."
        )));
        assert_eq!(lines.contains(">Previous page</button>"), number > 1);
        assert_eq!(lines.contains(">Next page</button>"), number < 3);
        seen.extend(barcodes(&lines));
    }
    let every: Vec<_> = (1..=300).map(|i| format!("C{:04}", i * 4)).collect();
    assert_eq!(seen, every);

    // The page asks for the next one with the answers it ran with and the same order.
    let last = page("size=20&sort=-1");
    assert_eq!(barcodes(&last)[..2], ["C1200", "C1196"]);
    assert!(last.contains(r#"aria-sort="descending"><button name="sort" value="1">Barcode"#));
    assert!(last.contains(r#"<input type="hidden" name="q.branch" value="72">"#));
    assert!(last.contains(r#"<input type="hidden" name="sorted" value="-1">"#));
    assert!(last.contains("<option selected>20</option>"));
    // Every line ties, so they follow the author's order.
    assert_eq!(barcodes(&page("sort=2"))[..2], ["C0004", "C0008"]);
    // Past the end is the last page, and what the page does not offer is what it starts with.
    let past = page("size=200&page=9");
    assert!(past.contains("Page 2 of 2.") && barcodes(&past).len() == 100);
    let odd = page("size=7&page=x&sort=9");
    assert!(odd.contains("Page 1 of 6.") && !odd.contains("aria-sort"));

    // A summary is sorted by its measure, and by its group where lines tie.
    let mut copied = west.clone();
    copied["show"] = json!({"summary": {
        "groups": [{"field": "barcode"}], "measures": [{"of": {"count": "id"}, "title": "Copies"}]
    }});
    assert_status(&keep(addr, &sender, "Copies by code", &copied), 303);
    let ranking = |view: &str| {
        let path = format!("{STUDIO}/2/rodar");
        run(addr, &sender, &path, &format!("q.branch=72&{view}"))
    };
    let ranked = ranking("sort=-2");
    assert!(
        ranked.contains(r#"aria-sort="descending"><button name="sort" value="2">Copies"#),
        "{ranked}"
    );
    assert_eq!(barcodes(&ranked)[..2], ["C0004", "C0008"]);
    assert_eq!(barcodes(&ranking("sort=-1"))[..2], ["C1200", "C1196"]);

    let mut first = west;
    first["limit"] = 5.into();
    assert_status(&keep(addr, &sender, "First five", &first), 303);
    let five = run(
        addr,
        &sender,
        &format!("{STUDIO}/3/rodar"),
        "q.branch=72&sort=-1",
    );
    assert_eq!(barcodes(&five)[..2], ["C0004", "C0008"]);
    assert!(
        five.contains("5 lines in the whole report.") && !five.contains(r#"<button name="sort""#)
    );
}

#[test]
fn a_shelf_list_finds_and_sorts_texts_as_the_library_reads_them() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 5);
    db.execute_batch(
        "UPDATE works SET title = 'Ações do mar', classification = '869.2';
         UPDATE items SET call_number = '869.3 A1' WHERE id = 7001;
         UPDATE items SET call_number = '869.12' WHERE id = 7002;
         UPDATE items SET last_seen = '9999-01-01' WHERE id = 7004;
         UPDATE items SET last_seen = NULL WHERE id = 7005;",
    )
    .unwrap();
    let shelf = "call_number|instance.work.classification";
    let list = json!({
        "version": 2, "entity": "item", "questions": [{"name": "title"}],
        "show": {"rows": {
            "columns": [{"field": "barcode"}, {"field": shelf}], "order": [{"by": shelf}]
        }},
        "filter": {"all": [
            {"where": {"field": "instance.work.title", "is": {"starts_with": {"question": "title"}}}},
            {"where": {"field": "last_seen", "is": {"less": {"year": 100}}}}
        ]}
    });
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    assert_status(&keep(addr, &sender, "Shelf", &list), 303);
    let path = format!("{STUDIO}/1/rodar");
    let lines = run(addr, &sender, &path, "q.title=acoes");
    assert!(lines.contains(">Call number, or Work · Classification</button></th>"));
    let place = |barcode: &str, shelf: &str| {
        lines
            .find(&format!("<td>{barcode}</td><td>{shelf}</td>"))
            .unwrap_or_else(|| panic!("{barcode} at {shelf}: {lines}"))
    };
    assert!(place("C0002", "869.12") < place("C0003", "869.2"));
    assert!(place("C0003", "869.2") < place("C0001", "869.3 A1"));
    assert!(lines.contains("3 lines in the whole report."));
    let none = run(addr, &sender, &path, "q.title=mar");
    assert!(none.contains("No line passes the filter"));
}

#[test]
fn a_list_is_one_column_with_its_name_and_sorts_the_report() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 3);
    db.execute_batch(
        "INSERT INTO works (id, title) VALUES (72, 'Without copies');
         INSERT INTO agents (id, kind, heading) VALUES (71, 1, 'Reis, Ana'), (72, 1, 'Lima, Rui');
         INSERT INTO contributions (work_id, position, agent_id, is_primary) VALUES
            (71, 0, 71, 1), (71, 1, 72, 0);",
    )
    .unwrap();
    let works = json!({
        "version": 2, "entity": "work",
        "show": {"rows": {"columns": [
            {"field": "title"},
            {"list": {"of": "contributions"}, "read": {"joined": "agent.heading"}},
            {"list": {"of": "instances"}, "read": {"measure": {"count": "id"}}}
        ]}},
        "filter": {"where": {"field": "id", "is": {"at_least": {"number": 71}}}}
    });
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    assert_status(&keep(addr, &sender, "Works", &works), 303);
    let sorted = |by: &str| {
        let page = run(addr, &sender, &format!("{STUDIO}/1/rodar"), by);
        assert_status(&page, 200);
        page
    };
    let page = sorted("sort=3");
    assert!(
        page.contains(r#"value="2">Contributions · Agent · Heading</button>"#),
        "{page}"
    );
    assert!(page.contains(r#"value="-3">Instances: how many"#), "{page}");
    let with = "<td>Tales &#60;of&#62; the sea</td><td>Reis, Ana; Lima, Rui</td><td>1</td>";
    let without = "<td>Without copies</td><td></td><td>0</td>";
    let place =
        |page: &str, line: &str| page.find(line).unwrap_or_else(|| panic!("{line}: {page}"));
    assert!(place(&page, without) < place(&page, with));
    let turned = sorted("sort=-3");
    assert!(place(&turned, with) < place(&turned, without));
}

#[test]
fn the_block_editor_gets_the_model_with_the_lists_of_this_library() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let path = format!("{STUDIO}/blocos");
    let sender = sign_in(addr, "sender");
    let answer = request(addr, "GET", &path, &sender, "");
    assert_status(&answer, 200);
    let head = answer.to_lowercase();
    assert!(head.contains("cache-control: no-store") && head.contains("application/json"));
    let (_, body) = answer.split_once("\r\n\r\n").unwrap();
    let model: Value = serde_json::from_str(body).unwrap();

    assert_eq!(model["order"][0], "item");
    assert_eq!(model["words"]["rows"], "List each %1");
    let field = |entity: &str, name: &str| {
        let fields = model["entities"][entity]["fields"].as_array().unwrap();
        fields.iter().find(|field| field["name"] == name).unwrap()
    };
    let names = |field: &Value| {
        let list = usize::try_from(field["list"].as_u64().unwrap()).unwrap();
        model["lists"][list].clone()
    };
    // The names are those of the library, and one list serves every field that uses it.
    let branches = names(field("branch", "id"));
    assert!(branches.as_array().unwrap().contains(&json!([72, "West"])));
    let policies = names(field("item", "policy"));
    assert!(policies.as_array().unwrap().contains(&json!([71, "Shelf"])));
    assert_eq!(names(field("item", "lost")), json!([[1, "Yes"], [0, "No"]]));
    assert_eq!(
        field("item", "lost")["list"],
        field("contribution", "is_primary")["list"]
    );
    assert_eq!(field("item", "barcode")["list"], Value::Null);
    assert_eq!(field("item", "call_number")["kind"], "call_number");

    // Neither the loans nor the way to them, until the account sees the desk.
    let loans = |body: &str| {
        let model: Value = serde_json::from_str(body).unwrap();
        let known = model["entities"].get("loan").is_some();
        let offered = model["order"].as_array().unwrap().contains(&json!("loan"));
        let many = model["entities"]["item"]["many"].as_array().unwrap();
        [
            known,
            offered,
            many.iter().any(|many| many["name"] == "loans"),
        ]
    };
    assert_eq!(loans(body), [false; 3]);
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, 'operate_desk' FROM staff_accounts WHERE login = 'sender'",
        [],
    )
    .unwrap();
    let desk = request(addr, "GET", &path, &sender, "");
    assert_eq!(loans(desk.split_once("\r\n\r\n").unwrap().1), [true; 3]);

    // Only for an account of the Studio.
    assert_status(&request(addr, "GET", &path, "", ""), 303);
    db.execute(
        "DELETE FROM staff_permissions WHERE permission='report_studio'",
        [],
    )
    .unwrap();
    let refused = request(addr, "GET", &path, &sender, "");
    assert_status(&refused, 403);
}
