// SPDX-License-Identifier: GPL-3.0-or-later
//! The blocks of the editor over a collection larger than the old sample
//! (docs/specs/operations/reports.md, "Report in the editor").

use std::fmt::Write as _;
use std::net::SocketAddr;

use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, sign_in, start};
use super::{STUDIO, run, stacks};

/// Sends the form of the editor with these blocks.
pub(super) fn blocks(addr: SocketAddr, who: &str, definition: &Value, form: &str) -> String {
    let mut encoded = String::new();
    for byte in definition.to_string().bytes() {
        write!(encoded, "%{byte:02X}").unwrap();
    }
    let body = format!("mode=blocks&name=Shelf&definition={encoded}&{form}");
    run(addr, who, STUDIO, &body)
}

pub(super) fn items() -> Value {
    json!({"version": 1, "columns": ["item_id", "home_branch_id", "withdrawn"],
           "filter": {"equal": "home_branch_id"}})
}

#[test]
fn the_editor_runs_its_blocks_over_the_whole_collection() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let send = |form: &str| blocks(addr, &sender, &items(), form);

    let first = send("format=html&value=71");
    assert_status(&first, 200);
    assert!(first.contains("900 lines in the whole report. Page 1 of 18."));
    assert!(!first.contains("sampled"), "{first}");
    assert!(first.contains("<td>7001</td><td>71</td><td>No</td>"));
    // The next page asks for the same blocks, not for a cursor.
    assert!(first.contains(r#"<input type="hidden" name="value" value="71">"#));
    let last = send("format=html&value=71&page=18&size=50");
    assert!(last.contains("<td>8199</td>") && !last.contains(r#"name="page" value="19""#));
    let turned = send("format=html&value=71&size=20&sort=-1");
    assert!(turned.contains("Page 1 of 45.") && turned.contains("<td>8199</td>"));

    let file = send("format=csv&value=72&size=50&sort=-1");
    assert_status(&file, 200);
    assert!(file.contains("filename*=UTF-8''Shelf.csv"));
    let lines: Vec<_> = file.split("\r\n\r\n").nth(1).unwrap().lines().collect();
    assert_eq!(lines.len(), 301);
    assert_eq!(lines[1], "8200,72,No");

    // What the old way offered is gone, and says so with no half answer.
    for gone in ["browse", "summary", "full_csv"] {
        assert_status(&send(&format!("format={gone}&value=71")), 400);
    }
}

#[test]
fn the_editor_counts_and_adds_up_the_whole_collection() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    db.execute("UPDATE items SET withdrawn = 1 WHERE id > 8180", [])
        .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");

    let count = blocks(addr, &sender, &items(), "format=count&value=71");
    assert_status(&count, 200);
    assert!(count.contains("Matching items: <strong>900</strong>"));
    assert!(count.contains(r#"value="15">15</meter>"#), "{count}");
    assert!(count.contains(r#"value="885">885</meter>"#));

    let totals = json!({"version": 1, "count": ["present", "distinct"],
        "group_by": ["home_branch_id"], "columns": ["item_id", "instance_id"],
        "filter": {"greater_or_equal": "item_id"}});
    let summary = blocks(addr, &sender, &totals, "format=html&value=7000");
    assert_status(&summary, 200);
    // A branch keeps its name beside its number.
    assert!(
        summary.contains("<td>71</td><td>East</td><td>900</td><td>1</td>"),
        "{summary}"
    );
    assert!(summary.contains("<td>72</td><td>West</td><td>300</td><td>1</td>"));
    assert_status(
        &blocks(addr, &sender, &totals, "format=count&value=7000"),
        422,
    );
}
