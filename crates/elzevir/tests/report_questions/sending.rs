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
fn a_result_over_the_limit_of_a_page_says_how_many_are_not_there() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 50_010);
    permit(&db, "cataloguing");
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let all = json!({
        "version": 2, "entity": "item", "show": {"rows": {"columns": [{"field": "barcode"}]}}
    });
    assert_status(&keep(addr, &sender, "All of them", &all), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    let batch = press(addr, &sender, &page, "item-batch");
    assert_status(&batch, 200);
    let left = "The report has 50010 Items, and 10 of them are not here.";
    assert!(batch.contains(left), "{batch}");
    let parts = sent(&batch, "list");
    assert_eq!(parts.len(), 50);
    let numbers = parts.iter().map(|part| part[0].lines().count());
    assert_eq!(numbers.sum::<usize>(), 50_000);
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

fn enrol(db: &rusqlite::Connection, patrons: i64) {
    db.execute_batch(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (71, 'Adult', 12);
         INSERT INTO report_branch_grants (staff_id, branch_id)
            SELECT id, 71 FROM staff_accounts WHERE login = 'sender';
         INSERT INTO staff_permissions (staff_id, permission)
            SELECT id, 'staff_accounts' FROM staff_accounts WHERE login = 'other';",
    )
    .unwrap();
    db.execute(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
         SELECT 5000 + i, 'P' || i, 'Fictional ' || i, 'Ada', 71, 71, '2024-01-01', '2030-01-01'
         FROM n",
        [patrons],
    )
    .unwrap();
}

#[test]
fn patrons_reach_the_batch_and_the_cards_and_the_history_says_so() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    enrol(&db, 1200);
    for permission in ["see_patrons", "edit_patrons"] {
        permit(&db, permission);
    }
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    // No personal column: that they are a list of patrons is enough for the History.
    let all = json!({
        "version": 2, "entity": "patron",
        "show": {"rows": {"columns": [{"field": "expires_on"}], "order": [{"by": "id", "descending": true}]}}
    });
    assert_status(&keep(addr, &sender, "Readers", &all), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    assert!(
        page.contains("Every patron of the report goes") && !page.contains(r#"value="item-batch""#),
        "{page}"
    );

    // As many as a batch of patrons takes at a time go together.
    let batch = press(addr, &sender, &page, "patron-batch");
    assert_status(&batch, 200);
    assert!(
        batch.contains("1200 patrons of the report are ready to go."),
        "{batch}"
    );
    assert!(!batch.contains("Fictional") && batch.contains("Open with patrons 1 to 1200"));
    let numbers = sent(&batch, "patrons").concat().concat();
    let expected: Vec<_> = (5001..=6200).rev().map(|id: i64| id.to_string()).collect();
    assert_eq!(numbers, expected.join(" "));
    let to_batch = |fields: &str| {
        let form = format!(
            "csrf={}&way=patrons&patrons={}{fields}",
            csrf(&batch),
            numbers.replace(' ', "+")
        );
        let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
        request(addr, "POST", "/equipe/leitores/lotes/novo", &headers, &form)
    };
    // The tool opens with them chosen, and asks what to change.
    let form = to_batch("");
    assert_status(&form, 200);
    assert!(
        form.contains(r#"value="patrons" checked autofocus> 1200 patrons sent by another page"#),
        "{form}"
    );
    assert!(!form.contains("role=\"alert\""));
    db.execute("DELETE FROM patrons WHERE id = 5007", [])
        .unwrap();
    let preview = to_batch("&what=expires&expires=2031-01-01");
    assert_status(&preview, 200);
    assert!(preview.contains("Change 1199 patrons"), "{preview}");
    assert!(preview.contains("1 patron was anonymized or deleted since, and is left out"));
    let done = to_batch("&what=expires&expires=2031-01-01&seen=1199");
    assert_status(&done, 303);
    let sql = "SELECT count(*) FROM patrons WHERE expires = '2031-01-01'";
    let changed: i64 = db.query_row(sql, [], |row| row.get(0)).unwrap();
    assert_eq!(changed, 1199);

    let cards = press(addr, &sender, &page, "patron-cards");
    let parts = sent(&cards, "leitor");
    assert_eq!(parts.iter().map(Vec::len).collect::<Vec<_>>(), [1000, 199]);
    let asked = format!(
        "/equipe/etiquetas/lotes/carteirinhas/adicionar?leitor={}",
        parts[0].join("&leitor=")
    );
    let chooser = request(addr, "GET", &asked, &sender, "");
    assert_status(&chooser, 200);
    assert_eq!(chooser.matches(r#"name="leitor""#).count(), 1000);

    let kept = super::patrons::logged(&db);
    assert!(
        kept[1].contains(r#""patron_fields":["id"],"sent_to":"patron-batch""#),
        "{kept:?}"
    );
    let manager = sign_in(addr, "other");
    let sql = "SELECT id FROM staff_accounts WHERE login = 'sender'";
    let id: i64 = db.query_row(sql, [], |row| row.get(0)).unwrap();
    let path = format!("/equipe/admin/perfis/contas/{id}/historico");
    let trail = request(addr, "GET", &path, &manager, "");
    for tool in ["Change patrons in batch", "Add to a card batch"] {
        let line = format!("to “{tool}” with patron data: ");
        assert_eq!(trail.matches(&line).count(), 1, "{tool}: {trail}");
    }
}

#[test]
fn a_tool_of_patrons_asks_for_its_permission_and_holds_have_none() {
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    enrol(&db, 2);
    permit(&db, "see_patrons");
    permit(&db, "holds");
    db.execute(
        "INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
         SELECT 5001, instance_id, 71, 1, '2026-12-01',
                '2026-12-01T10:00:00-03:00[America/Sao_Paulo]' FROM items",
        [],
    )
    .unwrap();
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let list = |entity: &str| json!({"version": 2, "entity": entity, "show": {"rows": {"columns": [{"field": "id"}]}}});
    assert_status(&keep(addr, &sender, "Readers", &list("patron")), 303);
    assert_status(&keep(addr, &sender, "Holds", &list("hold")), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    assert!(
        page.contains(r#"value="patron-cards""#) && !page.contains(r#"value="patron-batch""#),
        "{page}"
    );
    let form = without_button(&page, "patron-cards");
    let forged = format!("csrf={}&{form}&to=patron-batch", csrf(&page));
    let refused = post(addr, &sender, &forged);
    assert_status(&refused, 403);
    assert!(
        refused.contains("needs a permission this account does not have"),
        "{refused}"
    );
    let holds = send(addr, &sender, &format!("{STUDIO}/2/rodar"), "");
    assert!(
        holds.contains("no tool yet that changes many holds at once")
            && !holds.contains(r#"name="to""#),
        "{holds}"
    );
}

#[test]
fn records_reach_the_batch_that_changes_them() {
    const CHOSEN: &str = "/equipe/acervo/registros/lote/escolhidos";
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5200)
         INSERT INTO works (id, title) SELECT 90000 + i, 'Extra ' || i FROM n;
         INSERT INTO instances (id, work_id, title)
            SELECT id, id, title FROM works WHERE id > 90000;
         INSERT INTO instances (id, work_id, title) VALUES (99999, 90001, 'Second of the first');",
    )
    .unwrap();
    permit(&db, "cataloguing");
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let list = |entity: &str| {
        json!({
            "version": 2, "entity": entity,
            "filter": {"where": {"field": "title", "is": {"starts_with": {"text": "Extra"}}}},
            "show": {"rows": {"columns": [{"field": "title"}], "order": [{"by": "id"}]}}
        })
    };
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let open = |page: &str, name: &str, numbers: &str, more: &str| {
        let numbers = numbers.replace(' ', "+");
        let form = format!("csrf={}&{name}={numbers}{more}", csrf(page));
        request(addr, "POST", CHOSEN, &headers, &form)
    };

    assert_status(&keep(addr, &sender, "Titles", &list("instance")), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    let batch = press(addr, &sender, &page, "record-batch");
    assert!(
        batch.contains("5200 records of the report are ready to go."),
        "{batch}"
    );
    let parts = sent(&batch, "instances").concat();
    let sizes: Vec<_> = parts.iter().map(|part| part.split(' ').count()).collect();
    assert_eq!(sizes, [5000, 200]);
    // Only those listed: the second Instance of the first Work was not in the report.
    let form = open(
        &batch,
        "instances",
        &parts[0],
        "&what=instance.extent&how=add",
    );
    assert_status(&form, 200);
    assert!(
        form.contains("<strong>5000 Works</strong>, <strong>5000 Instances</strong>"),
        "{form}"
    );
    assert!(form.contains(&format!(r#"method="post" action="{CHOSEN}""#)));
    let which = attribute(
        form.split("record-batch-values").nth(1).unwrap(),
        "data-which",
    )
    .unwrap();
    assert!(which.starts_with("instances=90001") && !which.contains("99999"));

    // The steps after it carry them in the form, and the preview counts the same.
    let asked = json!({
        "which": which.replace("&amp;", "&"), "what": "instance.title", "how": "replace",
        "find": "Extra 1", "with": "Changed", "whole": true
    });
    let json = format!(
        "{sender}Content-Type: application/json\r\nX-Elzevir-Csrf: {}\r\n",
        csrf(&batch)
    );
    let preview = request(
        addr,
        "POST",
        "/equipe/acervo/registros/lote/previa",
        &json,
        &asked.to_string(),
    );
    assert_status(&preview, 200);
    assert!(preview.contains("Change 1 record"), "{preview}");

    // A list of Works offers no property of the Instance, because no Instance was chosen.
    assert_status(&keep(addr, &sender, "Works", &list("work")), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/2/rodar"), "");
    let batch = press(addr, &sender, &page, "record-batch");
    let works = sent(&batch, "works").concat();
    let form = open(&batch, "works", &works[1], "");
    assert!(form.contains("<strong>200 Works</strong>"), "{form}");
    assert!(form.contains(r#"value="work.subject""#) && !form.contains(r#"value="instance."#));
    let forged = request(addr, "POST", CHOSEN, &headers, "csrf=no&works=90001");
    assert_status(&forged, 403);
}

#[test]
fn instances_reach_a_library_list_in_the_order_of_the_report() {
    const CHOSEN: &str = "/equipe/listas/titulos";
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 5001)
         INSERT INTO works (id, title) SELECT 90000 + i, 'Extra ' || i FROM n;
         INSERT INTO instances (id, work_id, title)
            SELECT id, id, title FROM works WHERE id > 90000;",
    )
    .unwrap();
    permit(&db, "public_lists");
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let list = |entity: &str| {
        json!({
            "version": 2, "entity": entity,
            "filter": {"where": {"field": "title", "is": {"starts_with": {"text": "Extra"}}}},
            "show": {"rows": {
                "columns": [{"field": "title"}],
                "order": [{"by": "id", "descending": true}]
            }}
        })
    };
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let choose = |page: &str, numbers: &str, more: &str| {
        let numbers = numbers.replace(' ', "+");
        let form = format!("csrf={}&instances={numbers}{more}", csrf(page));
        request(addr, "POST", CHOSEN, &headers, &form)
    };
    let held = |list: i64| -> Vec<i64> {
        db.prepare("SELECT instance_id FROM record_list_entries WHERE list_id = ?1 ORDER BY rowid")
            .unwrap()
            .query_map([list], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };

    assert_status(&keep(addr, &sender, "Titles", &list("instance")), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    let lists = press(addr, &sender, &page, "library-list");
    let parts = sent(&lists, "instances").concat();
    let sizes: Vec<_> = parts.iter().map(|part| part.split(' ').count()).collect();
    assert_eq!(sizes, [5000, 1]);

    // Nothing is written until a list is chosen.
    let form = choose(&lists, &parts[0], "");
    assert_status(&form, 200);
    assert!(form.contains("<strong>5000 titles</strong>"), "{form}");
    assert!(!form.contains(r#"<select name="list""#), "{form}");
    let nameless = choose(&lists, &parts[0], "&list=new&name=+");
    assert_status(&nameless, 422);
    assert!(nameless.contains("The list needs a name."), "{nameless}");
    let lists_now = |db: &rusqlite::Connection| -> i64 {
        db.query_row("SELECT count(*) FROM record_lists", [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(lists_now(&db), 0);
    let new = choose(&lists, &parts[0], "&list=new&name=Everything");
    assert_status(&new, 303);
    assert!(new.contains("/equipe/listas/1?salvo=1"), "{new}");
    let entries = held(1);
    assert_eq!(entries.len(), 5000);
    assert_eq!(entries[..3], [95001, 95000, 94999]);

    // A full list takes no more, and none of them; one already there is not a second title.
    let full = choose(&lists, &parts[1], "&list=1");
    assert_status(&full, 422);
    assert!(
        full.contains("A list holds at most 5,000 titles.")
            && full.contains(r#"<option value="1" selected>Everything"#),
        "{full}"
    );
    assert_status(&choose(&lists, "95001", "&list=1"), 303);
    assert_eq!(held(1), entries);
    assert_status(&choose(&lists, "95001 77", "&list=new&name=Gone"), 422);
    assert_eq!(lists_now(&db), 1);

    for wrong in ["&list=x", "&list=new&instances=1"] {
        assert!(!choose(&lists, "95001", wrong).starts_with("HTTP/1.1 303"));
    }
    assert_status(&choose(&lists, "", ""), 400);
    let forged = request(addr, "POST", CHOSEN, &headers, "csrf=no&instances=95001");
    assert_status(&forged, 403);

    // A Work is not a title of a list.
    assert_status(&keep(addr, &sender, "Works", &list("work")), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/2/rodar"), "");
    assert!(!page.contains(r#"value="library-list""#), "{page}");
}

/// Records whose titles begin with "Extra", for a report that deletes them.
fn weeded(db: &rusqlite::Connection) {
    // The Hub 80 has the Work 81 alone, with two Instances. The Work 82 has two, one of
    // another title. The Instance 900 has the Item.
    db.execute_batch(
        "INSERT INTO hubs (id, title) VALUES (80, 'Hub');
         INSERT INTO works (id, title, hub_id) VALUES (81, 'Extra both', 80);
         INSERT INTO works (id, title) VALUES (82, 'Extra one'), (83, 'Extra bought');
         INSERT INTO instances (id, work_id, title) VALUES
            (811, 81, 'Extra first'), (812, 81, 'Extra second'),
            (821, 82, 'Extra third'), (822, 82, 'Kept'), (831, 83, 'Extra changed');
         INSERT INTO instances (id, work_id, title)
            SELECT 900, work_id, 'Extra shelved' FROM instances LIMIT 1;
         UPDATE items SET instance_id = 900;",
    )
    .unwrap();
}

/// The text as a form sends it.
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                char::from(byte).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

fn ids(db: &rusqlite::Connection, sql: &str) -> Vec<i64> {
    db.prepare(sql)
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn records_are_deleted_after_a_preview_and_the_rest_says_why_it_stayed() {
    const CHOSEN: &str = "/equipe/acervo/registros/exclusao";
    const CONFIRM: &str = "/equipe/acervo/registros/exclusao/confirmar";
    let data = sharing_accounts();
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    shelve(&db, 1);
    weeded(&db);
    permit(&db, "delete_records");
    let (_server, addr) = start(data.path());
    let sender = sign_in(addr, "sender");
    let headers = format!("{sender}Content-Type: application/x-www-form-urlencoded\r\n");
    let ids = |sql: &str| ids(&db, sql);
    let definition = json!({
        "version": 2, "entity": "instance",
        "filter": {"where": {"field": "title", "is": {"starts_with": {"text": "Extra"}}}},
        "show": {"rows": {"columns": [{"field": "title"}], "order": [{"by": "id"}]}}
    });
    assert_status(&keep(addr, &sender, "Weeding", &definition), 303);
    let page = send(addr, &sender, &format!("{STUDIO}/1/rodar"), "");
    let ready = press(addr, &sender, &page, "record-deletion");
    let parts = sent(&ready, "instances").concat();
    assert_eq!(parts, ["811 812 821 831 900"]);

    // The preview deletes nothing, and keeps the one with an Item, for want of a permission.
    let token = csrf(&ready);
    let form = format!("csrf={token}&instances={}", parts[0].replace(' ', "+"));
    let preview = request(addr, "POST", CHOSEN, &headers, &form);
    assert_status(&preview, 200);
    for said in [
        "Delete 4 records",
        "<li>4 Instances</li>",
        "1 record stays",
        "<strong>Extra shelved</strong>: It has Items",
        "If a Work is left without Instances, what happens to it?",
    ] {
        assert!(preview.contains(said), "{said}: {preview}");
    }
    let titled = "SELECT id FROM instances WHERE title LIKE 'Extra%' ORDER BY id";
    assert_eq!(ids(titled), [811, 812, 821, 831, 900]);
    let records = preview
        .split("<input")
        .find(|tag| attribute(tag, "name").as_deref() == Some("records"))
        .and_then(|tag| attribute(tag, "value"))
        .unwrap();
    let confirm = |records: &str, more: &str| {
        let form = format!("csrf={token}&records={}{more}", encoded(records));
        request(addr, "POST", CONFIRM, &headers, &form)
    };

    // Without an answer about the Works nothing goes, nor with Items that may not go.
    assert_status(&confirm(&records, ""), 400);
    let items = records.replace(r#""with_items":false"#, r#""with_items":true"#);
    assert_status(&confirm(&items, "&emptied=Stay"), 403);
    assert_eq!(ids(titled).len(), 5);

    // One changed since: it stays. The last Instance takes the Work and the Hub along.
    db.execute(
        "UPDATE instances SET row_version = row_version + 1 WHERE id = 831",
        [],
    )
    .unwrap();
    let done = confirm(&records, "&emptied=Hub");
    assert_status(&done, 200);
    for said in [
        "3 records sent to the bin",
        "<p>1 Hub</p><p>1 Work</p><p>3 Instances</p>",
        "1 record stayed",
        "<strong>Extra changed</strong>: It changed since the preview.",
    ] {
        assert!(done.contains(said), "{said}: {done}");
    }
    assert_eq!(ids(titled), [831, 900]);
    assert_eq!(
        ids("SELECT id FROM works WHERE id IN (81, 82, 83)"),
        [82, 83]
    );
    assert!(ids("SELECT id FROM hubs WHERE id = 80").is_empty());

    // Sent again, those that went are not there, and nothing else goes.
    let again = request(addr, "POST", CHOSEN, &headers, &form);
    assert!(
        again.contains("3 records of the report are no longer in the catalog.")
            && again.contains("Delete 1 record"),
        "{again}"
    );
    let forged = request(addr, "POST", CHOSEN, &headers, "csrf=no&instances=831");
    assert_status(&forged, 403);
    let other = sign_in(addr, "other");
    let headers = format!("{other}Content-Type: application/x-www-form-urlencoded\r\n");
    let refused = request(addr, "POST", CONFIRM, &headers, "csrf=no&records=[]");
    assert_status(&refused, 403);
}
