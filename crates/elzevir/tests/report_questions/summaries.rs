// SPDX-License-Identifier: GPL-3.0-or-later
//! What a summary keeps and adds up, on the page that runs it
//! (docs/specs/operations/reports.md, "Report definition", item 3).

use serde_json::json;

use super::{STUDIO, import, run, stacks};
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
