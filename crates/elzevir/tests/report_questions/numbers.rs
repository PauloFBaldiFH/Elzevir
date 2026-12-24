// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows a number of a report is made of (docs/specs/operations/reports.md, "From a number
//! to its rows"), opened as a browser does when the number is pressed.

use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::patrons::logged;
use super::pressed::pressed;
use super::{STUDIO, keep, run, send, shelve};

const LIST: &str = "/equipe/relatorios/estudio/lista";

#[test]
fn a_number_opens_its_rows_which_can_be_saved() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 200);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_branch = json!({
        "version": 2, "entity": "item",
        "questions": [{"name": "least"}, {"name": "dear"}],
        "filter": {"where": {"field": "price", "is": {"at_least": {"question": "dear"}}}},
        "show": {"summary": {
            "groups": [{"field": "home_branch.id", "title": "Branch"}], "across": "lost",
            "measures": [{"of": {"count": "id"}, "title": "Copies"}, {"of": {"sum": "price"}}],
            "keep": {"where": {"field": {"count": "id"}, "is": {"at_least": {"question": "least"}}}},
            "totals": true
        }}
    });
    assert_status(&keep(addr, &sender, "By branch", &by_branch), 303);
    let path = format!("{STUDIO}/1/rodar");
    let answers = "q.least=1&q.dear=10";
    let page = send(addr, &sender, &path, answers);
    assert!(page.contains(">150</button>"), "{page}");
    assert!(page.contains("Press a number to open the rows it is made of, in another tab."));
    // Nothing is behind a zero: no lost Item in the second branch.
    assert!(
        page.contains(r#"value="0.5""#) && !page.contains(r#"value="1.5""#),
        "{page}"
    );

    let open = |cell: &str| {
        let token = csrf(&request(addr, "GET", STUDIO, &sender, "")).to_owned();
        let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
        let form = format!("csrf={token}&{}", pressed(&page, cell));
        request(addr, "POST", LIST, &headers, &form)
    };
    let east = open("0.1");
    assert_status(&east, 200);
    assert!(east.contains("cache-control: no-store"));
    assert!(
        east.contains("150 lines in the whole report. Page 1 of 3."),
        "{east}"
    );
    assert!(east.contains("<h1>Rows of “By branch”</h1>"));
    assert!(east.contains("Branch: 71 · Copies"), "{east}");
    // The question about the branches is not one about their Items.
    assert!(
        east.contains(r#"name="q.dear" value="10""#) && !east.contains(r#"name="q.least" value"#)
    );
    assert!(east.contains("C0001") && !east.contains("C0004"));
    let lost = open("0.5");
    assert!(
        lost.contains("1 line in the whole report.") && lost.contains("C0002"),
        "{lost}"
    );
    let total = open("t.1");
    assert!(total.contains("200 lines in the whole report."), "{total}");
    assert!(total.contains("Total of the report · Copies"));
    // The rows of a sum come to it.
    let sum = open("1.2");
    assert!(sum.contains("50 lines in the whole report."), "{sum}");
    assert!(sum.contains(">525.00</"), "{sum}");

    // The rows have pages, and are saved from the page of the blocks.
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let form = format!("csrf={}&{}", csrf(&east), pressed(&east, "Next page"));
    let next = request(addr, "POST", LIST, &headers, &form);
    assert!(
        next.contains("Page 2 of 3.") && next.contains("Branch: 71 · Copies"),
        "{next}"
    );
    let blocks = east
        .split_once(r#"action="/equipe/relatorios/estudio/montar""#)
        .unwrap()
        .1;
    let definition = blocks.split_once(r#"name="definition" value=""#).unwrap().1;
    let definition = definition.split_once('"').unwrap().0.replace("&#34;", "\"");
    let definition = serde_json::from_str(&definition).unwrap();
    assert_status(&keep(addr, &sender, "In the East", &definition), 303);
    let kept = run(addr, &sender, &format!("{STUDIO}/2/rodar"), "q.dear=10");
    assert!(kept.contains("150 lines in the whole report."), "{kept}");
}

#[test]
fn a_total_of_some_lines_opens_when_they_are_all_on_the_page() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 80);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let first = |limit: u32| {
        json!({
            "version": 2, "entity": "item", "limit": limit,
            "show": {"summary": {
                "groups": [{"field": "barcode"}], "measures": [{"of": {"count": "id"}}],
                "totals": true
            }}
        })
    };
    assert_status(&keep(addr, &sender, "First", &first(60)), 303);
    let path = format!("{STUDIO}/1/rodar");
    let page = send(addr, &sender, &path, "");
    assert!(!page.contains(r#"value="t.1""#) && page.contains("show more lines per page"));
    let page = send(addr, &sender, &path, "size=100");
    let form = pressed(&page, "t.1");
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let rows = |form: &str| {
        let form = format!("csrf={}&{form}", csrf(&page));
        request(addr, "POST", LIST, &headers, &form)
    };
    let list = rows(&form);
    assert!(list.contains("60 lines in the whole report."), "{list}");

    // What the page did not carry opens nothing, and a report that cannot be read is refused.
    assert_status(&rows("cell=0.1"), 400);
    assert_status(&rows(&form.replace("&cell=", "&other=1&cell=9")), 400);
    let forged = request(addr, "POST", LIST, &headers, &format!("csrf=no&{form}"));
    assert_status(&forged, 403);
}

#[test]
fn a_line_that_cannot_be_asked_for_says_why() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 4);
    db.execute("UPDATE items SET last_seen = '2026' WHERE id = 7001", [])
        .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_day = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "last_seen"}], "measures": [{"of": {"count": "id"}}]
        }}
    });
    assert_status(&keep(addr, &sender, "By day", &by_day), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let rows = |cell: &str| {
        let form = format!("csrf={}&{}", csrf(&page), pressed(&page, cell));
        request(addr, "POST", LIST, &headers, &form)
    };
    let refused = rows("0.1");
    assert_status(&refused, 422);
    assert!(
        refused.contains("a date that is not in the calendar"),
        "{refused}"
    );
    assert!(rows("1.1").contains("3 lines in the whole report."));
}

#[test]
fn the_rows_with_a_patron_ask_for_the_permission_and_are_in_the_history() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 2);
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
            VALUES (71, 'P71', 'Fictional', 'Ada', 71, 71, '2024-01-01', '2030-01-01');
         INSERT INTO loans (id, item_id, patron_id, branch_id, issued_at, due, on_site) VALUES
            (90, 7001, 71, 71, '2026-03-02T09:05:07-03:00[America/Sao_Paulo]',
             '2026-03-16T23:59:00-03:00[America/Sao_Paulo]', 0),
            (91, 7002, 71, 71, '2026-03-02T09:06:07-03:00[America/Sao_Paulo]',
             '2026-03-16T23:59:00-03:00[America/Sao_Paulo]', 0);
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'operate_desk' FROM staff_accounts WHERE login = 'sender';
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 71 FROM staff_accounts WHERE login = 'sender';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let summary = |group: &str| {
        json!({
            "version": 2, "entity": "loan",
            "show": {"summary": {
                "groups": [{"field": group}], "measures": [{"of": {"count": "id"}}]
            }}
        })
    };
    assert_status(
        &keep(addr, &sender, "By branch", &summary("branch.id")),
        303,
    );
    assert_status(
        &keep(addr, &sender, "By patron", &summary("patron.name")),
        303,
    );
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let press = |page: &str| {
        let form = format!("csrf={}&{}", csrf(page), pressed(page, "0.1"));
        request(addr, "POST", LIST, &headers, &form)
    };
    let ran = |id: u8| send(addr, &sender, &format!("{STUDIO}/{id}/rodar"), "");

    // Whoever may count the loans sees them, and no patron.
    let branches = ran(1);
    let list = press(&branches);
    assert!(
        list.contains("2 lines in the whole report.") && list.contains("C0001"),
        "{list}"
    );
    assert!(!list.contains("Fictional") && !list.contains("patron.name"));
    assert_status(&ran(2), 403);
    let with_patrons = || {
        let mut kept = logged(&db);
        kept.retain(|line| line.contains(r#""patron_fields":[""#));
        kept
    };
    assert!(with_patrons().is_empty());

    let see = "INSERT INTO staff_permissions (staff_id, permission)
               SELECT id, 'see_patrons' FROM staff_accounts WHERE login = 'sender'";
    db.execute(see, []).unwrap();
    assert!(press(&branches).contains("Fictional, Ada"));
    let patrons = ran(2);
    let list = press(&patrons);
    assert!(list.contains("2 lines in the whole report."), "{list}");
    // Who it is goes as an answer, never in the report that would be saved.
    assert!(
        list.contains(r#"name="q.row1" value="Fictional, Ada""#),
        "{list}"
    );
    let written = list.split(r#"name="definition" value=""#).nth(1).unwrap();
    assert!(!written.split('"').next().unwrap().contains("Fictional"));
    let kept = with_patrons();
    assert_eq!(kept.len(), 3);
    assert!(
        kept.iter()
            .all(|line| line.contains(r#""patron_fields":["name"]"#)),
        "{kept:?}"
    );
    assert!(!kept.concat().contains("Fictional"));

    // The permission is asked again when the rows are opened.
    db.execute(
        "DELETE FROM staff_permissions WHERE permission = 'see_patrons'",
        [],
    )
    .unwrap();
    let refused = press(&patrons);
    assert_status(&refused, 403);
    assert!(refused.contains("which needs the permission") && !refused.contains("P71"));
}
