// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of the block editor opens a report and saves its next revision
//! (docs/specs/operations/reports.md, "Page of the block editor").

use std::fmt::Write as _;
use std::net::SocketAddr;

use serde_json::{Value, json};

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::{STUDIO, by_barcodes, import, run};

fn shown(definition: &Value) -> String {
    let text = definition.to_string();
    // As the page writes it inside the form.
    text.replace('&', "&#38;").replace('"', "&#34;")
}

/// The form as the page sends it.
fn form(revision: i64, name: &str, definition: &str) -> String {
    let mut form = format!("revision={revision}");
    for (field, value) in [("name", name), ("definition", definition)] {
        write!(form, "&{field}=").unwrap();
        for byte in value.bytes() {
            write!(form, "%{byte:02X}").unwrap();
        }
    }
    form
}

fn save(addr: SocketAddr, who: &str, path: &str, form: &str) -> String {
    run(addr, who, path, form)
}

fn titles() -> Value {
    json!({"version": 2, "entity": "work", "show": {"rows": {"columns": [{"field": "title"}]}}})
}

#[test]
fn a_report_is_made_opened_and_changed_with_blocks() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let blank = format!("{STUDIO}/montar");
    let own = format!("{STUDIO}/1/montar");

    let studio = request(addr, "GET", STUDIO, &sender, "");
    assert!(studio.contains(&format!(r#"href="{blank}""#)));
    let page = request(addr, "GET", &blank, &sender, "");
    assert_status(&page, 200);
    assert!(page.contains(r#"name="revision" value="0""#));
    assert!(page.contains("needs JavaScript"));

    let made = save(
        addr,
        &sender,
        &blank,
        &form(0, " Titles ", &titles().to_string()),
    );
    assert_status(&made, 303);
    assert!(
        made.contains(&format!("location: {own}?saved=true")),
        "{made}"
    );
    let page = request(addr, "GET", &format!("{own}?saved=true"), &sender, "");
    assert_status(&page, 200);
    assert!(page.contains("Saved as revision 1."));
    assert!(page.contains(r#"value="Titles""#));
    assert!(page.contains(&shown(&titles())), "{page}");

    // The other pages of the report lead to its blocks.
    let link = format!(r#"href="{own}""#);
    for from in [STUDIO.to_owned(), format!("{STUDIO}/1/rodar")] {
        assert!(
            request(addr, "GET", &from, &sender, "").contains(&link),
            "{from}"
        );
    }

    let codes = by_barcodes().to_string();
    let changed = save(addr, &sender, &own, &form(1, "By barcode", &codes));
    assert_status(&changed, 303);
    let page = request(addr, "GET", &own, &sender, "");
    assert!(page.contains(r#"name="revision" value="2""#));
    assert!(!page.contains("Saved as revision"));

    // An earlier revision opens from the history, and saving it follows the latest one.
    let history = format!("{STUDIO}/1/historico?revision=1");
    let page = request(addr, "GET", &history, &sender, "");
    assert!(page.contains("?revision=1&amp;edit=true"), "{page}");
    let sent = request(addr, "GET", &format!("{history}&edit=true"), &sender, "");
    assert!(
        sent.contains(&format!("location: {own}?revision=1")),
        "{sent}"
    );
    let page = request(addr, "GET", &format!("{own}?revision=1"), &sender, "");
    assert!(page.contains("the blocks of revision 1"));
    assert!(page.contains(r#"name="revision" value="2""#));
    assert!(page.contains(&shown(&titles())));
}

#[test]
fn blocks_that_are_not_saved_come_back_with_the_reason() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let (blank, own) = (format!("{STUDIO}/montar"), format!("{STUDIO}/1/montar"));
    let body = titles().to_string();
    assert_status(&save(addr, &sender, &blank, &form(0, "Titles", &body)), 303);
    assert_status(&save(addr, &sender, &blank, &form(0, "Others", &body)), 303);
    assert_status(&save(addr, &sender, &own, &form(1, "Titles", &body)), 303);

    let long = titles().to_string().replace("title", &"t".repeat(8192));
    let refused = |path: &str, revision, name: &str, body: &str, status, why: &str| {
        let page = save(addr, &sender, path, &form(revision, name, body));
        assert_status(&page, status);
        assert!(page.contains(why), "{why}: {page}");
        let kept = body.replace('&', "&#38;").replace('"', "&#34;");
        assert!(page.contains(&kept), "{why}: the blocks are gone");
        assert!(page.contains(&format!(r#"name="revision" value="{revision}""#)));
    };
    refused(&own, 1, "Titles", &body, 409, "revision 2 was saved after");
    refused(
        &own,
        2,
        "Others",
        &body,
        409,
        "already have a report with this name",
    );
    refused(
        &blank,
        0,
        "Titles",
        &body,
        409,
        "already have a report with this name",
    );
    refused(
        &blank,
        0,
        "  ",
        &body,
        422,
        "a name of up to 100 characters",
    );
    refused(
        &blank,
        0,
        &"n".repeat(101),
        &body,
        422,
        "a name of up to 100 characters",
    );
    refused(&blank, 0, "Long", &long, 422, "and the limit is 8192");
    let unknown = body.replace("title", "shoe_size");
    refused(
        &blank,
        0,
        "Shoes",
        &unknown,
        422,
        "did not accept this report",
    );
    refused(&blank, 0, "Broken", "{", 422, "did not accept this report");

    // The limits of the library.
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "UPDATE report_definitions SET revision = 100 WHERE id = 1",
        [],
    )
    .unwrap();
    db.execute(
        "UPDATE report_revisions SET revision = 100 WHERE report_id = 1 AND revision = 2",
        [],
    )
    .unwrap();
    refused(&own, 100, "Titles", &body, 409, "the limit of revisions");
    for n in 2..100 {
        db.execute_batch(&format!(
            "INSERT INTO report_definitions (owner, name, revision)
                 SELECT owner, 'R{n}', 1 FROM report_definitions WHERE id = 1;
             INSERT INTO report_revisions (report_id, revision, mode, body)
                 SELECT last_insert_rowid(), 1, mode, body FROM report_revisions
                 WHERE report_id = 2;"
        ))
        .unwrap();
    }
    refused(&blank, 0, "One more", &body, 409, "you have 100 reports");
}

#[test]
fn only_the_owner_opens_the_blocks_and_only_of_this_format() {
    let data = sharing_accounts();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let other = sign_in(addr, "other");
    let old = json!({"version": 1, "columns": ["item_id"], "filter": null});
    assert_status(&import(addr, &sender, "By barcode", &by_barcodes()), 303);
    let own = format!("{STUDIO}/1/montar");
    let body = titles().to_string();

    assert_status(&request(addr, "GET", &own, &other, ""), 404);
    let token = csrf(&request(addr, "GET", STUDIO, &other, "")).to_owned();
    let post = |path: &str, who: &str, body: &str| {
        let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
        request(addr, "POST", path, &headers, body)
    };
    let sent = format!("csrf={token}&{}", form(1, "Mine", &body));
    assert_status(&post(&own, &other, &sent), 404);
    // Neither a token of another session nor a report of no number.
    assert_status(&post(&own, &sender, &sent), 403);
    let blank = format!("{STUDIO}/montar");
    assert_status(&save(addr, &sender, &blank, &form(3, "Mine", &body)), 400);
    assert_status(&request(addr, "GET", &own, "", ""), 303);

    // A report of version 1 is still changed in the form editor.
    let encoded = old
        .to_string()
        .bytes()
        .fold(String::new(), |mut text, byte| {
            write!(text, "%{byte:02X}").unwrap();
            text
        });
    let form = format!("mode=blocks&name=Old&definition={encoded}&format=save");
    assert_status(&run(addr, &sender, STUDIO, &form), 303);
    let sent = request(addr, "GET", &format!("{STUDIO}/2/montar"), &sender, "");
    assert_status(&sent, 303);
    assert!(sent.contains(&format!("location: {STUDIO}?id=2")), "{sent}");
}
