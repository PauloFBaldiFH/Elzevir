// SPDX-License-Identifier: GPL-3.0-or-later
//! The buttons of the lines of a report, sent as a browser sends them: with every field of
//! their form, in its order (docs/specs/operations/reports.md, "Report result").

use std::fmt::Write as _;

use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, sign_in, start};
use super::blocks::{blocks, items};
use super::{STUDIO, import, run, stacks};

/// The value of an attribute of a tag, as text.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let value = tag.split_once(&format!(" {name}=\""))?.1;
    let value = value.split_once('"')?.0;
    let written = [
        ("&#34;", "\""),
        ("&#39;", "'"),
        ("&#60;", "<"),
        ("&#62;", ">"),
    ];
    let value = written
        .iter()
        .fold(value.to_owned(), |value, (code, text)| {
            value.replace(code, text)
        });
    Some(value.replace("&#38;", "&"))
}

/// What a browser sends when the button with this text is pressed.
fn pressed(page: &str, button: &str) -> String {
    let form = page.split_once(r#"id="report-lines-form""#).unwrap().1;
    let form = form.split_once("</form>").unwrap().0;
    let mut fields = Vec::new();
    let (mut list, mut found) = (None, false);
    for part in form.split('<').skip(1) {
        let (tag, text) = part.split_once('>').unwrap();
        let mut send = |value: Option<String>| {
            if let Some(name) = attribute(tag, "name") {
                fields.push((name, value.unwrap_or_default()));
            }
        };
        match tag.split(' ').next().unwrap() {
            "input" if !tag.contains(r#"type="checkbox""#) || tag.ends_with(" checked") => {
                send(attribute(tag, "value"));
            }
            "button" if text.trim() == button => {
                send(attribute(tag, "value"));
                found = true;
            }
            "select" => list = attribute(tag, "name"),
            "option" if tag.ends_with(" selected") => {
                fields.push((list.clone().unwrap(), text.to_owned()));
            }
            _ => {}
        }
    }
    assert!(found, "no button {button} in {form}");
    let mut body = String::new();
    for (name, value) in fields.iter().filter(|(name, _)| name != "csrf") {
        write!(body, "&{name}=").unwrap();
        for byte in value.bytes() {
            write!(body, "%{byte:02X}").unwrap();
        }
    }
    body.split_off(1)
}

fn codes(page: &str) -> Vec<&str> {
    let cells = page.split("<tr><td>").skip(1);
    cells.map(|cell| cell.split_once('<').unwrap().0).collect()
}

/// Presses a heading twice, then goes on, and reads the first line each time.
fn sorts_and_goes_on(first: &str, heading: &str, lines: [&str; 4], send: impl Fn(&str) -> String) {
    let press = |page: &str, button: &str| {
        let page = send(&pressed(page, button));
        assert_status(&page, 200);
        page
    };
    assert_eq!(codes(first)[0], lines[0]);
    let up = press(first, heading);
    assert!(up.contains(r#"aria-sort="ascending""#), "{up}");
    assert_eq!(codes(&up)[0], lines[0]);
    let down = press(&up, heading);
    assert!(down.contains(r#"aria-sort="descending""#));
    assert_eq!(codes(&down)[0], lines[1]);
    // The order stays on the next page, back on the first, and in the file.
    let next = press(&down, "Next page");
    assert!(next.contains("Page 2 of") && next.contains(r#"aria-sort="descending""#));
    assert_eq!(codes(&next)[0], lines[2]);
    assert_eq!(codes(&press(&next, "Previous page"))[0], lines[1]);
    assert_eq!(codes(&press(&next, "Show"))[0], lines[1]);
    let file = press(&next, "CSV");
    let file = file.split_once("\r\n\r\n").unwrap().1;
    assert!(file.lines().nth(1).unwrap().starts_with(lines[1]), "{file}");
    // Another heading takes the place of the order there was.
    let other = press(&down, lines[3]);
    assert_eq!(other.matches("aria-sort").count(), 1);
    assert_eq!(codes(&other)[0], lines[0]);
}

#[test]
fn a_heading_sorts_when_it_is_pressed_and_the_order_stays() {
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
    assert_status(&import(addr, &sender, "West", &west), 303);
    let path = format!("{STUDIO}/1/rodar");
    let saved = |form: &str| run(addr, &sender, &path, form);
    let lines = ["C0004", "C1200", "C1000", "Lost"];
    sorts_and_goes_on(&saved("q.branch=72"), "Barcode", lines, saved);

    let editor = |form: &str| run(addr, &sender, STUDIO, form);
    let first = blocks(addr, &sender, &items(), "format=html&value=72");
    let lines = ["7004", "8200", "8000", "Withdrawn"];
    sorts_and_goes_on(&first, "Item ID", lines, editor);
}
