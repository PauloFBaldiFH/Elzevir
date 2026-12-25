// SPDX-License-Identifier: GPL-3.0-or-later
//! The results that are kept of a report, at their screens (docs/specs/operations/reports.md,
//! "Kept results").

use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, request, sign_in, start};
use super::files::download;
use super::institution::{Who, only_runs, refuses};
use super::{STUDIO, keep, run, shelve, stacks};

/// The address a page leads to, which must be `path` with a number after it.
pub(super) fn led_to(page: &str, path: &str) -> String {
    assert_status(page, 303);
    let to = page
        .lines()
        .find_map(|line| line.strip_prefix("location: "));
    let to = to.unwrap().trim().to_owned();
    assert!(to.starts_with(path), "{to}");
    to
}

const ANSWERS: &str = "q.codes=C0001%0AC0002%0AC0003&q.branch=71&q.since=2026-02-01&q.price=1";

#[test]
fn a_result_is_kept_opened_downloaded_and_deleted() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    sender.keep("Shelf");
    let report = format!("{STUDIO}/1/rodar");
    let kept = format!("{STUDIO}/1/guardados");
    assert!(
        sender
            .get(&report)
            .contains("Nothing is kept of this report.")
    );

    // The result has the button, and pressing it keeps the whole with the same answers.
    let ran = run(addr, &sender.cookie, &report, ANSWERS);
    assert_status(&ran, 200);
    assert!(ran.contains(&format!("formaction=\"{kept}\"")), "{ran}");
    let one = led_to(
        &sender.post(&kept, &format!("{ANSWERS}&sorted=-1&size=20")),
        &kept,
    );
    // The Items change, and what was kept does not.
    db.execute("UPDATE items SET barcode = 'X' || barcode", [])
        .unwrap();
    let page = sender.get(&one);
    assert_status(&page, 200);
    assert!(page.contains("cache-control: no-store"), "{page}");
    for words in [
        "<h1>Shelf</h1>",
        "by sender",
        "kept until somebody deletes it",
        "<dt>Barcodes</dt>",
        "East",
    ] {
        assert!(page.contains(words), "{words}: {page}");
    }
    let (third, first) = (page.find("<td>C0003"), page.find("<td>C0001"));
    assert!(
        third.is_some() && third < first,
        "in the order it was kept: {page}"
    );
    assert!(!page.contains("name=\"sort\""), "it is a record: {page}");
    let listed = sender.get(&report);
    assert!(listed.contains(&format!("<a href=\"{one}\">")), "{listed}");

    let (headers, file) = download(addr, &sender.cookie, &one, "format=csv&csv_bom=true");
    assert!(
        headers.starts_with("HTTP/1.1 200") || headers.starts_with("HTTP/1.0 200"),
        "{headers}"
    );
    assert!(headers.contains("Shelf.csv"), "{headers}");
    let file = String::from_utf8(file).unwrap();
    assert_eq!(file.lines().count(), 4, "{file}");

    // A wrong answer or no token keeps nothing.
    assert_status(&sender.post(&kept, "q.codes="), 422);
    assert_status(&request(addr, "POST", &kept, &sender.cookie, ""), 415);
    let headers = "Content-Type: application/x-www-form-urlencoded\r\n";
    let headers = format!("{}{headers}", sender.cookie);
    for path in [&kept, &one, &format!("{one}/apagar")] {
        assert_status(&request(addr, "POST", path, &headers, "csrf=x"), 403);
    }

    // The History of the report says who kept it and who opened it.
    let history = sender.get(&format!("{STUDIO}/1/alteracoes"));
    assert!(history.contains("Kept a result of report 1"), "{history}");

    let deleted = sender.post(&format!("{one}/apagar"), "");
    let back = led_to(&deleted, &report);
    let back = sender.get(back.split('#').next().unwrap());
    assert!(back.contains("The kept result was deleted."), "{back}");
    let gone = sender.get(&one);
    assert_status(&gone, 404);
    assert!(gone.contains("This kept result is not here"), "{gone}");
}

#[test]
fn a_kept_result_with_patrons_asks_again_and_goes_with_the_patron() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (71, 'East'), (72, 'West');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
            VALUES (71, 'P71', 'Fictional', 'Ada', 71, 71, '2024-01-01', '2030-01-01');
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 71 FROM staff_accounts WHERE login IN ('sender', 'recipient');
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 72 FROM staff_accounts WHERE login = 'other';
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'see_patrons' FROM staff_accounts WHERE login = 'sender';",
    )
    .unwrap();
    only_runs(&db, "recipient", &[]);
    only_runs(&db, "other", &["see_patrons"]);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let names = json!({
        "version": 2, "entity": "patron",
        "show": {"rows": {"columns": [{"field": "name"}]}}
    });
    assert_status(&keep(addr, &sender.cookie, "Names", &names), 303);
    assert_status(&sender.give(1, "Names", "grupo=&subgrupo="), 303);
    let kept = format!("{STUDIO}/1/guardados");
    let one = led_to(&sender.post(&kept, ""), &kept);
    let page = sender.get(&one);
    assert!(
        page.contains("Fictional, Ada") && page.contains("it is kept until"),
        "{page}"
    );

    // Without the permission, or with another branch, it says which one and shows nobody.
    for (login, why) in [
        ("recipient", "which needs the permission"),
        ("other", "not granted to your account: East"),
    ] {
        let refused = request(addr, "GET", &one, &sign_in(addr, login), "");
        assert_status(&refused, 403);
        assert!(
            refused.contains(why) || refused.contains("needs the permission"),
            "{refused}"
        );
        assert!(!refused.contains("Fictional"), "{refused}");
    }

    let history = sender.get(&format!("{STUDIO}/1/alteracoes"));
    assert!(
        history.contains("Kept a result of report 1 with patron data: Name"),
        "{history}"
    );
    let opened: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'reports.run'
             AND command LIKE '%kept%' AND command LIKE '%name%'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(opened, 1, "opening it is in the History of the account");

    // The page that deletes the report says how many results go with it.
    let deletion = sender.get("/equipe/relatorios/instituicao/1");
    assert!(
        deletion.contains("1 kept result of it goes too."),
        "{deletion}"
    );

    db.execute_batch(
        "UPDATE report_results SET content = NULL, branches = NULL, emptied_at = '2026-12-23T10:00:00Z';
         DELETE FROM report_result_lines; DELETE FROM report_result_patrons;",
    )
    .unwrap();
    let emptied = sender.get(&one);
    assert_status(&emptied, 200);
    assert!(
        emptied.contains("A patron in it was anonymized"),
        "{emptied}"
    );
    assert!(!emptied.contains("Fictional"), "{emptied}");
    let listed = sender.get(&format!("{STUDIO}/1/rodar"));
    assert!(
        listed.contains("Emptied: a patron in it was anonymized"),
        "{listed}"
    );
}

#[test]
fn a_result_over_the_limit_is_not_kept_and_says_what_to_do() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 10_001);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let all = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {"columns": [{"field": "barcode"}]}}
    });
    assert_status(&keep(addr, &sender.cookie, "All", &all), 303);
    let kept = format!("{STUDIO}/1/guardados");
    refuses(
        &sender.post(&kept, ""),
        "a kept result has up to 10000 lines",
    );
    db.execute("DELETE FROM items WHERE id = 7001", []).unwrap();
    led_to(&sender.post(&kept, ""), &kept);
}

/// A kept result draws the chart of its report over its own first lines, whatever its page.
#[test]
fn a_kept_result_has_the_chart_of_its_report() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 60);
    let (_server, addr) = start(data.path());
    let sender = Who::new(addr, "sender");
    let each = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "barcode"}], "measures": [{"of": {"count": "id"}}],
            "chart": {"draw": "bars", "measure": 1}
        }}
    });
    assert_status(&keep(addr, &sender.cookie, "Each", &each), 303);
    let figure = |page: &str| {
        let (_, figure) = page.split_once("<figure").expect(page);
        figure.split_once("</figure>").unwrap().0.to_owned()
    };
    let ran = figure(&run(addr, &sender.cookie, &format!("{STUDIO}/1/rodar"), ""));
    let kept = format!("{STUDIO}/1/guardados");
    let one = led_to(&sender.post(&kept, ""), &kept);
    db.execute("UPDATE items SET barcode = 'X' || barcode", [])
        .unwrap();
    assert_eq!(figure(&sender.get(&one)), ran);
    assert_eq!(figure(&sender.post(&one, "size=20&page=3")), ran);
}
