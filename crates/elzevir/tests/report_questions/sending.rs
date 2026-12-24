// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a report lists, sent to the tools that work on many
//! (docs/specs/operations/reports.md, "From a result to a tool").

use std::net::SocketAddr;

use serde_json::json;

use super::super::report_favorites::sharing_accounts;
use super::super::{assert_status, csrf, request, sign_in, start};
use super::pressed::{attribute, pressed};
use super::{STUDIO, keep, send, shelve};

const LIST: &str = "/equipe/relatorios/estudio/lista";

/// Presses a button of the lines of a report.
fn press(addr: SocketAddr, who: &str, page: &str, button: &str) -> String {
    let form = format!("csrf={}&{}", csrf(page), pressed(page, button));
    post(addr, who, &form)
}

/// What the form of a page sends besides the button.
fn without_button(page: &str, button: &str) -> String {
    let form = pressed(page, button);
    let fields =
        (form.split('&')).filter(|field| !field.starts_with("to=") && !field.starts_with("cell="));
    fields.collect::<Vec<_>>().join("&")
}

fn post(addr: SocketAddr, who: &str, form: &str) -> String {
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(addr, "POST", LIST, &headers, form)
}

/// The values of a field in the forms of the page, one form after the other.
fn sent(page: &str, field: &str) -> Vec<Vec<String>> {
    let section = page
        .split_once(r#"aria-labelledby="report-sent""#)
        .unwrap()
        .1;
    (section.split("<form ").skip(1))
        .map(|form| {
            (form
                .split("</form>")
                .next()
                .unwrap()
                .split("<input")
                .skip(1))
            .filter(|tag| attribute(tag, "name").as_deref() == Some(field))
            .map(|tag| attribute(tag, "value").unwrap())
            .collect()
        })
        .collect()
}

fn permit(db: &rusqlite::Connection, permission: &str) {
    db.execute(
        "INSERT INTO staff_permissions (staff_id, permission)
         SELECT id, ?1 FROM staff_accounts WHERE login = 'sender'",
        [permission],
    )
    .unwrap();
}

#[test]
fn a_whole_result_reaches_the_batch_and_the_labels_in_its_order() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 2300);
    // One without a barcode goes too.
    db.execute("UPDATE items SET barcode = NULL WHERE id = 7005", [])
        .unwrap();
    permit(&db, "cataloguing");
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let all = json!({
        "version": 2, "entity": "item", "questions": [{"name": "dear"}],
        "filter": {"where": {"field": "price", "is": {"at_least": {"question": "dear"}}}},
        "show": {"rows": {"columns": [{"field": "barcode"}], "order": [{"by": "id", "descending": true}]}}
    });
    assert_status(&keep(addr, &sender, "All of them", &all), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "q.dear=1");
    assert!(page.contains("Send the whole result to a tool"), "{page}");

    let batch = press(addr, &sender, &page, "item-batch");
    assert_status(&batch, 200);
    assert!(batch.contains("cache-control: no-store"));
    assert!(
        batch.contains("2300 Items of the report are ready to go."),
        "{batch}"
    );
    assert!(batch.contains("so they are in 3 parts") && !batch.contains("are not here"));
    let lists = sent(&batch, "list");
    let numbers: Vec<Vec<i64>> = (lists.iter())
        .map(|part| part[0].lines().map(|line| line.parse().unwrap()).collect())
        .collect();
    assert_eq!(
        numbers.iter().map(Vec::len).collect::<Vec<_>>(),
        [1000, 1000, 300]
    );
    assert_eq!(numbers.concat(), (7001..=9300).rev().collect::<Vec<_>>());

    // The tool reads what the page sends, in its order.
    let part = "--part\r\nContent-Disposition: form-data; name=";
    let body = format!(
        "{part}\"csrf\"\r\n\r\n{}\r\n{part}\"kind\"\r\n\r\n{}\r\n\
         {part}\"list\"\r\n\r\n{}\r\n--part--\r\n",
        csrf(&batch),
        sent(&batch, "kind")[2][0],
        lists[2][0].replace('\n', "\r\n"),
    );
    let headers = format!("{sender}Content-Type: multipart/form-data; boundary=part\r\n");
    let tool = request(
        addr,
        "POST",
        "/equipe/acervo/exemplares/lote/leitura",
        &headers,
        &body,
    );
    assert_status(&tool, 200);
    assert!(tool.contains(">C0300<") && tool.contains(">C0001<") && !tool.contains(">C0301<"));
    assert!(tool.find(">C0300<").unwrap() < tool.find(">C0001<").unwrap());

    // The order of the page is the one that goes.
    let sorted = send(
        addr,
        &sender,
        &format!("{STUDIO}/1/rodar"),
        "q.dear=1&sort=1",
    );
    let labels = press(addr, &sender, &sorted, "item-labels");
    let items = sent(&labels, "item");
    assert_eq!(items.iter().map(Vec::len).sum::<usize>(), 2300);
    assert_eq!(items[0][..3], ["7005", "7001", "7002"]);
    let asked = format!(
        "/equipe/etiquetas/lotes/adicionar?item={}",
        items[0].join("&item=")
    );
    let chooser = request(addr, "GET", &asked, &sender, "");
    assert_status(&chooser, 200);
    assert_eq!(chooser.matches(r#"name="item""#).count(), 1000);
}

#[test]
fn what_is_listed_first_and_the_rows_of_a_number_go_too() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 80);
    permit(&db, "cataloguing");
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let first = json!({
        "version": 2, "entity": "item", "limit": 60,
        "show": {"rows": {"columns": [{"field": "barcode"}, {"field": "price"}], "totals": [2]}}
    });
    assert_status(&keep(addr, &sender, "First", &first), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    let numbers = |page: &str| {
        sent(page, "list")
            .concat()
            .iter()
            .flat_map(|list| list.lines())
            .map(|line| line.parse().unwrap())
            .collect::<Vec<i64>>()
    };
    let batch = press(addr, &sender, &page, "item-batch");
    assert_eq!(numbers(&batch), (7001..=7060).collect::<Vec<_>>());
    assert!(
        !batch.contains("so they are in") && batch.contains("Open with Items 1 to 60"),
        "{batch}"
    );

    let by_branch = json!({
        "version": 2, "entity": "item",
        "show": {"summary": {
            "groups": [{"field": "home_branch.id"}], "measures": [{"of": {"count": "id"}}]
        }}
    });
    assert_status(&keep(addr, &sender, "By branch", &by_branch), 303);
    let summary = send(addr, &sender, &format!("{STUDIO}/2/rodar"), "");
    // A summary is no list of Items, and its numbers open one.
    assert!(!summary.contains(r#"name="to""#));
    let west = press(addr, &sender, &summary, "1.1");
    let batch = press(addr, &sender, &west, "item-batch");
    let mut found = numbers(&batch);
    found.sort_unstable();
    assert_eq!(found, (1..=20).map(|i| 7000 + 4 * i).collect::<Vec<_>>());
    let carried = without_button(&summary, "1.1");
    let forged = format!("{carried}&to=item-batch");
    let forged = post(addr, &sender, &format!("csrf={}&{forged}", csrf(&summary)));
    assert_status(&forged, 400);
}

#[test]
fn a_tool_is_offered_to_an_account_that_can_use_it() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 3);
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let all = json!({
        "version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "barcode"}]}}
    });
    assert_status(&keep(addr, &sender, "All", &all), 303);
    let ran = |who: &str| send(addr, who, &format!("{STUDIO}/1/rodar"), "");
    assert!(!ran(&sender).contains(r#"name="to""#));
    permit(&db, "delete_items");
    // A session has the permissions of when it began.
    let sender = sign_in(addr, "sender");
    let page = ran(&sender);
    assert!(
        page.contains(r#"value="item-batch""#) && !page.contains(r#"value="item-labels""#),
        "{page}"
    );
    let form = without_button(&page, "item-batch");
    let named = |tool: &str| {
        let form = format!("csrf={}&{form}&to={tool}", csrf(&page));
        post(addr, &sender, &form)
    };
    assert_status(&named("item-batch"), 200);
    assert_status(&named("nothing"), 400);
    // Named without its permission, it says which one is missing.
    let refused = named("item-labels");
    assert_status(&refused, 403);
    assert!(
        refused.contains("needs a permission this account does not have: Cataloging."),
        "{refused}"
    );
    assert_status(
        &post(addr, &sender, &format!("csrf=no&{form}&to=item-batch")),
        403,
    );
}
