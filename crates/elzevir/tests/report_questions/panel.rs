// SPDX-License-Identifier: GPL-3.0-or-later
//! The manager's page (docs/specs/operations/reports.md, "Manager's page"): each number is the
//! total of the report its button opens, and a library pins a report and takes it off.

use std::fmt::Write as _;
use std::net::SocketAddr;

use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::pressed::attribute;
use super::{keep, run, shelve};

const PANEL: &str = "/equipe/relatorios/painel";
const LIST: &str = "/equipe/relatorios/estudio/lista";

/// Ten Items, one of them withdrawn, with two loans and one that came back, holds in two
/// states, two patrons and one anonymized, and a debt paid in part.
fn desk(db: &rusqlite::Connection) {
    shelve(db, 10);
    db.execute_batch(
        "UPDATE items SET withdrawn = 1 WHERE id = 7010;
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires,
                              anonymized_at) VALUES
            (71, 'P71', 'Fictional', 71, 71, '2024-01-01', '2030-01-01', NULL),
            (72, 'P72', 'Imaginary', 72, 71, '2024-01-01', '2030-01-01', NULL),
            (73, 'P73', '', 71, 71, '2024-01-01', '2030-01-01', '2025-01-01T00:00:00Z');
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (90, 7001, 71, 71, '2024-03-02T09:05:07-03:00[America/Sao_Paulo]',
             '2024-03-16T23:59:00-03:00[America/Sao_Paulo]', 0),
            (91, 7002, 71, 71, '2098-03-02T09:05:07-03:00[America/Sao_Paulo]',
             '2098-03-16T23:59:00-03:00[America/Sao_Paulo]', 0);
         INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                            created_at, found) VALUES
            (71, 71, 7003, 71, 0, '2024-03-01', '2024-03-01T10:00:00-03:00[America/Sao_Paulo]', 'W'),
            (72, 71, NULL, 72, 1, '2024-03-01', '2024-03-01T10:00:00-03:00[America/Sao_Paulo]', NULL);",
    )
    .unwrap();
}

fn grant(db: &rusqlite::Connection, login: &str, permissions: &[&str]) {
    for permission in permissions {
        db.execute(
            "INSERT INTO staff_permissions (staff_id, permission)
             SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
            [login, permission],
        )
        .unwrap();
    }
}

fn branches(db: &rusqlite::Connection, login: &str, branches: &[i64]) {
    for branch in branches {
        db.execute(
            "INSERT INTO report_branch_grants (staff_id, branch_id)
             SELECT id, ?2 FROM staff_accounts WHERE login = ?1",
            rusqlite::params![login, branch],
        )
        .unwrap();
    }
}

/// A report on the page: its title, the numbers it shows, and the fields of its button.
struct Card {
    name: String,
    numbers: Vec<String>,
    fields: Vec<(String, String)>,
}

fn cards(page: &str) -> Vec<Card> {
    let list = page.split_once(r#"<ul class="panel-cards">"#).unwrap().1;
    let list = list.split_once("</ul>").unwrap().0;
    (list.split("<li ").skip(1))
        .map(|card| {
            let within = |from: &str, to: &str| {
                (card.split(from).skip(1))
                    .map(|part| part.split_once(to).unwrap().0.to_owned())
                    .collect::<Vec<_>>()
            };
            Card {
                name: (within("<h2 ", "</h2>").first())
                    .and_then(|title| title.split_once('>'))
                    .unwrap()
                    .1
                    .to_owned(),
                numbers: within("<dd>", "</dd>"),
                fields: (within("<input ", ">").iter())
                    .map(|tag| format!("input {tag}"))
                    .map(|tag| {
                        let read = |name| attribute(&tag, name).unwrap();
                        (read("name"), read("value"))
                    })
                    .collect(),
            }
        })
        .collect()
}

fn post(addr: SocketAddr, who: &str, path: &str, fields: &[(String, String)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        write!(body, "&{name}=").unwrap();
        for byte in value.bytes() {
            write!(body, "%{byte:02X}").unwrap();
        }
    }
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(addr, "POST", path, &headers, body.trim_start_matches('&'))
}

/// The numbers of the line of totals of a report that ran, without their buttons.
fn totals(page: &str) -> Vec<String> {
    let line = page.split_once("Total of the report</").unwrap().1;
    let line = line.split_once("</tr>").unwrap().0;
    (line.split("<td").skip(1))
        .map(|cell| {
            (cell.split('<').map(|part| part.rsplit('>').next().unwrap()))
                .collect::<String>()
                .trim()
                .to_owned()
        })
        .collect()
}

#[test]
fn each_number_is_the_total_of_the_report_it_opens() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    desk(&db);
    db.execute_batch(
        "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                    created_at, updated_at)
         VALUES (71, 'OVERDUE', 1250, 750, 71, '2024-03-20T10:00:00-03:00[America/Sao_Paulo]',
                 '2024-03-20T10:00:00-03:00[America/Sao_Paulo]');",
    )
    .unwrap();
    grant(&db, "sender", &["operate_desk", "holds", "see_patrons"]);
    branches(&db, "sender", &[71, 72]);
    branches(&db, "recipient", &[71]);
    grant(&db, "recipient", &["operate_desk"]);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let page = request(addr, "GET", PANEL, &sender, "");
    assert_status(&page, 200);
    assert!(page.contains("cache-control: no-store"));
    let shown = cards(&page);
    let told: Vec<_> = (shown.iter())
        .map(|card| (card.name.as_str(), card.numbers.join(" ")))
        .collect();
    let expected = [
        ("Items in the collection", "9"),
        ("Titles in the catalog", "1"),
        ("Checkouts this month", "1"),
        ("Open loans", "2"),
        ("Overdue loans", "1"),
        ("Holds in progress", "2"),
        ("Holds ready for pickup", "1"),
        ("Registered patrons", "2"),
        ("Owed by patrons", "7.50"),
    ];
    assert_eq!(told.len(), expected.len(), "{page}");
    for (card, (name, number)) in told.iter().zip(expected) {
        assert_eq!(card.0, name);
        assert!(card.1.ends_with(number), "{card:?}");
    }
    for card in &shown {
        let opened = post(addr, &sender, LIST, &card.fields);
        assert_status(&opened, 200);
        assert!(opened.contains(&format!("<h1>{}</h1>", card.name)));
        assert_eq!(totals(&opened), card.numbers, "{}: {opened}", card.name);
    }
    assert!(page.contains("are of your report branches: East, West."));
    // Nobody is named, on a page with their loans, holds, and debts.
    for name in ["Fictional", "Imaginary", "P71", "P72"] {
        assert!(!page.contains(name), "{name}");
    }
    // Without the permission of the choice, nothing offers it.
    assert!(!page.contains("Reports pinned to this page"));

    // Another branch, and what an account may not read, with why.
    let recipient = sign_in(addr, "recipient");
    let page = request(addr, "GET", PANEL, &recipient, "");
    let names: Vec<_> = cards(&page).into_iter().map(|card| card.name).collect();
    assert_eq!(names.len(), 6, "{names:?}");
    let unseen = page
        .split_once("Numbers your account does not see")
        .unwrap()
        .1;
    for (name, entity) in [
        ("Holds in progress", "Hold"),
        ("Holds ready for pickup", "Hold"),
        ("Registered patrons", "Patron"),
    ] {
        let line = format!("<strong>{name}</strong>: This report reads “{entity}”, which needs");
        assert!(unseen.contains(&line), "{unseen}");
    }
    let stranger = sign_in(addr, "other");
    let page = request(addr, "GET", PANEL, &stranger, "");
    assert_eq!(cards(&page).len(), 2);
    assert!(!page.contains("report branches"));
}

fn choose(addr: SocketAddr, who: &str, field: &str, value: &str) -> String {
    let page = request(addr, "GET", PANEL, who, "");
    let fields = [("csrf", csrf(&page)), (field, value)];
    let fields = fields.map(|(name, value)| (name.to_owned(), value.to_owned()));
    post(addr, who, PANEL, &fields)
}

/// Gives a report of this person to the institution, with the title it has.
fn give(addr: SocketAddr, who: &str, id: i64, name: &str) -> String {
    let page = request(addr, "GET", PANEL, who, "");
    let fields = [("csrf", csrf(&page)), ("revision", "1"), ("name", name)];
    let mut fields = fields
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .to_vec();
    fields.extend(["grupo", "subgrupo"].map(|place| (place.to_owned(), String::new())));
    let path = format!("/equipe/relatorios/estudio/{id}/instituicao");
    post(addr, who, &path, &fields)
}

/// Items by what each report says of them.
fn items(rest: &Value) -> Value {
    let mut report = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [{"field": "barcode"}, {"field": "price"}], "totals": [2]}}
    });
    let (Some(report_parts), Some(rest)) = (report.as_object_mut(), rest.as_object()) else {
        return report;
    };
    report_parts.extend(rest.clone());
    report
}

/// Offers one report of four, and refuses the others, and those who may not choose.
fn refuses(addr: SocketAddr, sender: &str, recipient: &str) {
    // Only what can be pinned is offered, and what was not offered is refused with why.
    let page = request(addr, "GET", PANEL, sender, "");
    assert!(page.contains(r#"<option value="1.1">Two &#60;old&#62; Items</option>"#));
    assert_eq!(page.matches("<option ").count(), 1, "{page}");
    for (pin, why) in [
        ("2.1", "This report asks something each time it runs"),
        ("3.1", "This report reads personal data of patrons"),
        ("1.7", "it was saved again after this page opened"),
        ("4.1", "only a report of the institution can be"),
        ("9.1", "only a report of the institution can be"),
    ] {
        let refused = choose(addr, sender, "pin", pin);
        assert_status(&refused, 409);
        assert!(refused.contains(r#"role="alert" tabindex="-1" autofocus>"#));
        assert!(refused.contains(why), "{refused}");
        assert_eq!(
            cards(&refused)
                .iter()
                .filter(|card| card.name.contains("old"))
                .count(),
            0
        );
    }
    assert_status(&choose(addr, sender, "pin", "1"), 400);
    assert_status(&choose(addr, recipient, "pin", "1.1"), 403);
}

/// Three reports given to the institution, of which the page can show the first, and one that
/// stays with its author.
fn made(addr: SocketAddr, sender: &str) {
    let two = json!({"filter": {"where": {"field": "id", "is": {"at_most": {"number": 7002}}}}});
    assert_status(&keep(addr, sender, "Two <old> Items", &items(&two)), 303);
    let asks = json!({
        "questions": [{"name": "dear"}],
        "filter": {"where": {"field": "price", "is": {"at_least": {"question": "dear"}}}}
    });
    assert_status(&keep(addr, sender, "Dear", &items(&asks)), 303);
    let named = json!({"version": 2, "entity": "patron",
        "show": {"rows": {"columns": [{"field": "name"}]}}});
    assert_status(&keep(addr, sender, "Names", &named), 303);

    for (id, name) in [(1, "Two <old> Items"), (2, "Dear"), (3, "Names")] {
        assert_status(&give(addr, sender, id, name), 303);
    }
    assert_status(&keep(addr, sender, "Mine", &items(&two)), 303);
}

/// An account that only runs reports sees the numbers, and opens those of the institution.
fn only_opens_the_pinned(addr: SocketAddr, db: &rusqlite::Connection) {
    super::institution::only_runs(db, "recipient", &[]);
    let runner = sign_in(addr, "recipient");
    let page = request(addr, "GET", PANEL, &runner, "");
    assert_status(&page, 200);
    let last = cards(&page).pop().unwrap();
    assert_eq!(last.numbers.first().map(String::as_str), Some("3"));
    let own = "/equipe/relatorios/estudio/1/rodar";
    assert!(page.contains(&format!(r#"href="{own}""#)));
    assert!(
        page.contains("it needs the permission “Report studio”"),
        "{page}"
    );
    assert_eq!(page.matches(r#"name="definition""#).count(), 0);
    assert_status(&request(addr, "GET", own, &runner, ""), 200);
    assert_status(&choose(addr, &runner, "remove", "1"), 403);
    // The number of an earlier revision says so, as the report opens as it is now.
    let before = "This number is of an earlier revision";
    assert!(!page.contains(before));
    let pin = |revision: i64| {
        db.execute("UPDATE report_pins SET revision = ?1", [revision])
            .unwrap();
    };
    pin(1);
    let page = request(addr, "GET", PANEL, &runner, "");
    assert!(page.contains(before), "{page}");
    pin(2);
}

#[test]
fn a_library_pins_a_report_at_its_revision_and_takes_it_off() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    desk(&db);
    grant(&db, "sender", &["system", "see_patrons"]);
    grant(&db, "other", &["system"]);
    branches(&db, "sender", &[71]);
    let (_server, addr) = start(data.path());
    let [sender, recipient, other] = ["sender", "recipient", "other"].map(|who| sign_in(addr, who));
    made(addr, &sender);
    refuses(addr, &sender, &recipient);

    // Whoever may choose pins a report that someone else made.
    let pinned = choose(addr, &other, "pin", "1.1");
    assert_status(&pinned, 303);
    assert!(pinned.contains(&format!("location: {PANEL}?pinned=1")));
    let page = request(addr, "GET", &format!("{PANEL}?pinned=1"), &sender, "");
    assert!(page.contains("“Two &#60;old&#62; Items” is on this page now."));
    assert!(!page.contains("<option "));

    // Everyone sees it, with the lines and the column added up, as the report itself says.
    let page = request(addr, "GET", PANEL, &recipient, "");
    let shown = cards(&page);
    let card = shown.last().unwrap();
    assert_eq!(card.name, "Two &#60;old&#62; Items");
    assert_eq!(card.numbers.len(), 2);
    assert_eq!(card.numbers[0], "2");
    let opened = post(addr, &recipient, LIST, &card.fields);
    assert!(opened.contains("2 lines in the whole report."), "{opened}");
    assert_eq!(totals(&opened).last(), card.numbers.last());

    // What is saved later waits to be pinned again.
    let three = json!({"filter": {"where": {"field": "id", "is": {"at_most": {"number": 7003}}}}});
    let form = super::editor::form(1, "Some Items", &items(&three).to_string());
    assert_status(
        &run(addr, &sender, "/equipe/relatorios/estudio/1/montar", &form),
        303,
    );
    let held = |who: &str| {
        let page = request(addr, "GET", PANEL, who, "");
        let last = cards(&page).pop().unwrap();
        (last.name, last.numbers[0].clone(), page)
    };
    let (name, number, page) = held(&sender);
    assert_eq!((name.as_str(), number.as_str()), ("Some Items", "2"));
    assert!(page.contains("Some Items (saved again after it was pinned)"));
    assert_status(&choose(addr, &sender, "pin", "1.2"), 303);
    // It stays, and opens, after the account of its author is closed.
    db.execute(
        "INSERT INTO disabled_staff (staff_id) SELECT id FROM staff_accounts WHERE login = 'sender'",
        [],
    )
    .unwrap();
    let (_, number, page) = held(&recipient);
    assert_eq!(number, "3");
    let opened = post(addr, &recipient, LIST, &cards(&page).pop().unwrap().fields);
    assert!(opened.contains("3 lines in the whole report."), "{opened}");

    only_opens_the_pinned(addr, &db);

    // Whoever may choose takes it off, and the report stays as it was.
    let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
    let reports = "SELECT count(*) FROM report_definitions d JOIN report_revisions r
                   ON r.report_id = d.id WHERE d.id = 1 AND d.revision = 2";
    assert_eq!(count(reports), 2);
    assert_status(&choose(addr, &recipient, "remove", "1"), 403);
    let removed = choose(addr, &other, "remove", "1");
    assert!(removed.contains(&format!("location: {PANEL}?removed=true")));
    let page = request(
        addr,
        "GET",
        &format!("{PANEL}?removed=true"),
        &recipient,
        "",
    );
    assert!(page.contains("The report left this page."));
    assert_eq!(cards(&page).len(), 2);
    assert_eq!(
        (count(reports), count("SELECT count(*) FROM report_pins")),
        (2, 0)
    );
    // Each choice is in the History, with the report and without its title; a run is not.
    let logged = |pinned: i64| {
        count(&format!(
            "SELECT count(*) FROM audit_log WHERE kind = 'reports.pin' AND command NOT LIKE '%Items%'
             AND json_extract(command, '$.report_id') = 1
             AND json_extract(command, '$.pinned') = {pinned}"
        ))
    };
    assert_eq!((logged(1), logged(0)), (2, 1));
    let trail = request(
        addr,
        "GET",
        "/equipe/relatorios/estudio/1/alteracoes",
        &other,
        "",
    );
    assert_eq!(
        trail
            .matches("Reports on the page of library numbers changed")
            .count(),
        3
    );
    // The report that was opened, twice.
    assert_eq!(
        count("SELECT count(*) FROM audit_log WHERE kind = 'reports.run'"),
        2
    );
}

#[test]
fn the_page_holds_twelve_pinned_reports() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    grant(&db, "sender", &["system"]);
    let body = items(&json!({})).to_string();
    for id in 1..=13 {
        db.execute(
            "INSERT INTO report_definitions (id, owner, name, revision)
             VALUES (?1, NULL, printf('Kept %02d', ?1), 1)",
            [id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO report_revisions (report_id, revision, mode, body)
             VALUES (?1, 1, 'blocks', ?2)",
            rusqlite::params![id, body],
        )
        .unwrap();
    }
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    for id in 1..=12 {
        assert_status(&choose(addr, &sender, "pin", &format!("{id}.1")), 303);
    }
    // A total of nothing is told as such, by what it counts.
    let page = request(addr, "GET", PANEL, &sender, "");
    assert!(page.contains("<dt>Items</dt><dd>0</dd>"), "{page}");
    let full = choose(addr, &sender, "pin", "13.1");
    assert_status(&full, 409);
    assert!(full.contains("This page already has all the pinned reports it holds."));
    assert_eq!(cards(&full).len(), 14);
    // One that is there can still take its place again.
    assert_status(&choose(addr, &sender, "pin", "12.1"), 303);
    assert_status(&choose(addr, &sender, "remove", "3"), 303);
    assert_status(&choose(addr, &sender, "pin", "13.1"), 303);
    // A report that is deleted leaves the page.
    let page = request(addr, "GET", PANEL, &sender, "");
    let deleted = [
        ("csrf", csrf(&page)),
        ("acao", "apagar"),
        ("revision", "1"),
        ("name", "Kept 13"),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()));
    let gone = post(addr, &sender, "/equipe/relatorios/instituicao/13", &deleted);
    assert_status(&gone, 303);
    let page = request(addr, "GET", PANEL, &sender, "");
    assert_eq!(cards(&page).len(), 13, "{page}");
    assert!(!page.contains("Kept 13"));
}
