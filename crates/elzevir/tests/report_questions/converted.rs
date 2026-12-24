// SPDX-License-Identifier: GPL-3.0-or-later
//! What the form editor wrote, and what starts from a template, a copy, or a file, opens in
//! blocks (docs/specs/operations/reports.md, "One editor for the reports of the catalog").

use elzevir_app::reports::catalog::InventorySource;
use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, request, sign_in, start};
use super::editor::{form, shown};
use super::{STUDIO, import, run, stacks};

/// Whether the page is the one of the blocks, with a definition of version 2 in it.
fn blocks(page: &str) -> bool {
    page.contains("id=\"report-board\"") && held(page).get("version") == Some(&json!(2))
}

/// The definition the page of the blocks holds, whatever the order of its keys.
fn held(page: &str) -> Value {
    let (_, text) = page
        .split_once("<textarea name=\"definition\" hidden>")
        .unwrap();
    let (text, _) = text.split_once("</textarea>").unwrap();
    serde_json::from_str(&text.replace("&#34;", "\"").replace("&#38;", "&")).unwrap()
}

#[test]
fn a_saved_report_of_every_source_of_version_1_runs_and_opens_in_blocks() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let author: i64 = db
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = 'sender'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    for source in InventorySource::ALL {
        let key = source.row_key()[0].name();
        let old = json!({
            "version": source as u8, "columns": [key], "filter": {"not": {"equal": key}}
        });
        db.execute(
            "INSERT INTO report_definitions (id, owner, name, revision) VALUES (?1, ?2, ?3, 1)",
            rusqlite::params![source as u8, author, source.name()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO report_revisions (report_id, revision, mode, body)
             VALUES (?1, 1, 'blocks', ?2)",
            rusqlite::params![source as u8, old.to_string()],
        )
        .unwrap();
    }
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let get = |path: &str| request(addr, "GET", &format!("{STUDIO}{path}"), &sender, "");

    for source in InventorySource::ALL {
        let id = source as u8;
        let runs = get(&format!("?id={id}"));
        assert!(
            runs.contains(&format!("location: {STUDIO}/{id}/rodar")),
            "{runs}"
        );
        // The number it asked for is a question of the page, which needs no script.
        let ran = run(addr, &sender, &format!("{STUDIO}/{id}/rodar"), "q.value=0");
        assert_status(&ran, 200);
        let some = ran.contains("in the whole report");
        // This small library has no line for some of the sources.
        assert!(some || ran.contains("No line passes the filter"), "{ran}");
        let page = get(&format!("/{id}/montar"));
        assert_status(&page, 200);
        assert!(blocks(&page), "{page}");
        let copy = get(&format!("?id={id}&copy_revision=1"));
        assert!(blocks(&copy) && copy.contains("revision 1. Give the copy"));
        assert!(copy.contains(r#"name="revision" value="0""#));
    }
    // What a summary of version 1 adds up is the whole collection, with a branch by its name.
    let totals = json!({"version": 1, "count": ["present", "distinct"],
        "group_by": ["home_branch_id"], "columns": ["item_id", "instance_id"],
        "filter": {"greater_or_equal": "item_id"}});
    db.execute(
        "UPDATE report_revisions SET body = ?1 WHERE report_id = 15",
        [totals.to_string()],
    )
    .unwrap();
    let summary = run(addr, &sender, &format!("{STUDIO}/15/rodar"), "q.value=7000");
    assert!(
        summary.contains("<td>71</td><td>East</td><td>900</td><td>1</td>"),
        "{summary}"
    );
    assert!(summary.contains("<td>72</td><td>West</td><td>300</td><td>1</td>"));

    let library = get("?page_size=50");
    assert!(!library.contains("id=\"report-editor\""), "{library}");
    assert_eq!(
        library.matches("/montar\">Change the blocks</a>").count(),
        15
    );

    // Saving adds a revision of version 2, and the first one stays as it was and still opens.
    let new = json!({"version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "barcode"}]}}});
    let own = format!("{STUDIO}/1/montar");
    let saved = run(addr, &sender, &own, &form(1, "Codes", &new.to_string()));
    assert_status(&saved, 303);
    assert!(get("/1/montar").contains(&shown(&new)));
    let first = get("/1/montar?revision=1");
    assert!(blocks(&first) && first.contains("These are the blocks of revision 1."));
    let body: String = db
        .query_row(
            "SELECT body FROM report_revisions WHERE report_id = 1 AND revision = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["version"], 1);
}

#[test]
fn a_template_and_a_file_start_as_blocks_that_are_not_saved() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    stacks(&db);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let get = |path: &str| request(addr, "GET", &format!("{STUDIO}{path}"), &sender, "");

    let list = get("/modelos");
    let link = format!("href=\"{STUDIO}/modelo?template=");
    let mut opened = 0;
    for template in list.split(&link).skip(1) {
        let template = template.split('"').next().unwrap();
        let page = get(&format!("/modelo?template={template}"));
        assert_status(&page, 200);
        assert!(blocks(&page), "{template}");
        opened += 1;
    }
    assert!(opened >= 35, "{opened}");
    // The branch that was picked is in the condition, and nothing is asked.
    let branch = get("/modelo?template=owning_branch&branch=72");
    let kept = held(&branch);
    let condition = json!({"where": {"field": "home_branch.id", "is": {"equal": {"number": 72}}}});
    assert_eq!(kept["filter"], condition, "{kept}");
    assert!(kept.get("questions").is_none(), "{kept}");

    let old = json!({"version": 1, "columns": ["item_id"], "filter": null});
    let new =
        json!({"version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "id"}]}}});
    for definition in [&old, &new] {
        let page = import(addr, &sender, "From a file", definition);
        assert_status(&page, 200);
        assert!(blocks(&page) && held(&page) == new, "{page}");
        assert!(page.contains(r#"value="From a file""#));
    }
    let unknown = json!({"version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "rowid"}]}}});
    assert_status(&import(addr, &sender, "Wrong", &unknown), 422);
    assert!(!get("").contains("From a file"));
}
