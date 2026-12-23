// SPDX-License-Identifier: GPL-3.0-or-later
//! What a summary keeps and adds up, on the page that runs it
//! (docs/specs/operations/reports.md, "Report definition", item 3).

use serde_json::json;

use super::{STUDIO, import, run, shelve, stacks};
use crate::report_favorites::sharing_accounts;
use crate::{assert_status, request, sign_in, start};

#[test]
fn a_summary_asks_what_a_line_must_measure_to_stay() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_branch = json!({
        "version": 2, "entity": "item", "questions": [{"name": "least"}],
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}],
            "measures": [{"of": {"sum": "price"}}],
            "keep": {"where": {
                "field": {"count": "barcode"}, "is": {"at_least": {"question": "least"}}
            }}
        }}
    });
    assert_status(&import(addr, &sender, "Large branches", &by_branch), 303);
    let path = format!("{STUDIO}/1/rodar");
    let form = request(addr, "GET", &path, &sender, "");
    assert!(
        form.contains(r#"<label for="q-least">Barcode: how many</label>"#),
        "{form}"
    );
    assert!(form.contains(r#"inputmode="numeric""#));

    // 900 Items in one branch, 300 in the other, 10.50 each.
    let both = run(addr, &sender, &path, "q.least=300");
    assert!(both.contains("2 lines in the whole report."), "{both}");
    let large = run(addr, &sender, &path, "q.least=301");
    assert!(large.contains("1 line in the whole report."), "{large}");
    assert!(large.contains("<tr><td>East</td><td>9450.00</td></tr>"));
    let none = run(addr, &sender, &path, "q.least=901");
    assert!(none.contains("No line passes the filter"));
}

#[test]
fn percentages_add_up_and_the_total_is_of_the_whole_report() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let by_branch = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.name"}],
            "measures": [
                {"of": {"count": "id"}, "title": "Copies"},
                {"of": {"count": "id"}, "share": true},
                {"of": {"sum": "price"}}
            ],
            "totals": true
        }}
    });
    assert_status(&import(addr, &sender, "By branch", &by_branch), 303);
    let path = format!("{STUDIO}/1/rodar");
    let page = run(addr, &sender, &path, "");
    for part in [
        ">Item ID: how many (%)</button>",
        "<tr><td>East</td><td>900</td><td>75.00</td><td>9450.00</td></tr>",
        "<tr><td>West</td><td>300</td><td>25.00</td><td>3150.00</td></tr>",
        r#"<tfoot><tr><th scope="row">Total of the report</th><td>1200</td><td>100.00</td><td>12600.00</td></tr></tfoot>"#,
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let csv = run(addr, &sender, &path, "size=50&format=csv");
    assert!(
        csv.contains("East,900,75.00,9450.00\r\nWest,300,25.00,3150.00\r\n")
            && csv.contains("Total of the report,1200,100.00,12600.00\r\n"),
        "{csv}"
    );
    let json = run(addr, &sender, &path, "size=50&format=json");
    assert!(
        json.contains(r#""total":2,"totals":[null,1200,100.00,12600.00]}"#),
        "{json}"
    );

    // The rows themselves: 50 on the page, all of them in the total.
    let prices = json!({
        "version": 2, "entity": "item",
        "show": {"rows": {
            "columns": [{"field": "price"}, {"field": "barcode"}], "totals": [1]
        }}
    });
    assert_status(&import(addr, &sender, "Prices", &prices), 303);
    let page = run(addr, &sender, &format!("{STUDIO}/2/rodar"), "sort=-2");
    assert_eq!(page.matches("<td>10.50</td>").count(), 50);
    assert!(
        page.contains(
            r#"<tr><th scope="row">12600.00</th><td>Total of the report</td></tr></tfoot>"#
        ),
        "{page}"
    );
}

#[test]
fn a_summary_by_parts_of_a_day_names_them_and_asks_for_one() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 3);
    db.execute_batch(
        "UPDATE items SET last_seen = '2026-03-02' WHERE barcode = 'C0001';
         UPDATE items SET last_seen = '2026-03-31' WHERE barcode = 'C0002';
         UPDATE items SET last_seen = '2026-04-05' WHERE barcode = 'C0003';",
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let seen = json!({
        "version": 2, "entity": "item", "questions": [{"name": "days"}, {"name": "since"}],
        "show": {"summary": {
            "groups": [
                {"field": "last_seen.month"}, {"field": "last_seen.week"},
                {"field": "last_seen.weekday"}
            ],
            "measures": [{"of": {"count": "id"}}]
        }},
        "filter": {"all": [
            {"where": {"field": "last_seen.weekday", "is": {"one_of_answers": "days"}}},
            {"where": {"field": "last_seen.month", "is": {"at_least": {"question": "since"}}}}
        ]}
    });
    assert_status(&import(addr, &sender, "Seen", &seen), 303);
    let path = format!("{STUDIO}/1/rodar");
    let form = request(addr, "GET", &path, &sender, "");
    for part in [
        "<legend>Last seen on: day of the week</legend>",
        r#"name="q.days" value="0""#,
        r#"<label for="q-since">Last seen on: month</label>"#,
        r#"<input type="date" id="q-since""#,
    ] {
        assert!(form.contains(part), "{part}: {form}");
    }
    let every = "q.days=0&q.days=1&q.days=2&q.since=2026-03-20";
    let page = run(addr, &sender, &path, every);
    for part in [
        "<tr><td>March 2026</td><td>2026-03-01</td><td>Monday</td><td>1</td></tr>",
        "<tr><td>March 2026</td><td>2026-03-29</td><td>Tuesday</td><td>1</td></tr>",
        "<tr><td>April 2026</td><td>2026-04-05</td><td>Sunday</td><td>1</td></tr>",
    ] {
        assert!(page.contains(part), "{part}: {page}");
    }
    let csv = run(addr, &sender, &path, &format!("{every}&size=50&format=csv"));
    assert!(csv.contains("2026-04,2026-04-05,Sunday,1\r\n"), "{csv}");
    let mondays = run(addr, &sender, &path, "q.days=1&q.since=2026-03-20");
    assert!(mondays.contains("1 line in the whole report."));
}
