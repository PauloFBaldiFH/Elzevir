// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds through the running server: the list of holds to pull
//! (docs/specs/circulation/holds-to-pull.md, items 7 and 8) and cancelling with a reason
//! (docs/specs/circulation/holds.md, items 20 to 22), and on-site checkout at the desk
//! (docs/specs/circulation/checkout.md, items 19 to 22), and in-house use
//! (docs/specs/circulation/check-in.md, items 10 to 13), and transfers between branches
//! and their limits (docs/specs/circulation/transfers.md), and the rotations
//! (docs/specs/circulation/rotation.md), and the messages of vendors
//! (docs/specs/acquisitions/edifact.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod after_post;
mod edi_pages;
/// Books taken to patrons at home (docs/specs/circulation/home-delivery.md).
mod home_delivery_pages;
mod rotation_pages;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

fn start(data: &Path) -> (Server, SocketAddr) {
    let path = data.join("output.log");
    let output = std::fs::File::create(&path).unwrap();
    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_elzevir"))
            .args(["serve", "--data-dir"])
            .arg(data)
            .args(["--listen", "127.0.0.1:0"])
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let output = std::fs::read_to_string(&path).unwrap();
        if let Some(address) = output
            .lines()
            .find_map(|line| line.strip_prefix("elzevir: listening on http://"))
        {
            return (server, address.parse().unwrap());
        }
        assert!(server.0.try_wait().unwrap().is_none(), "{output}");
        assert!(Instant::now() < deadline, "{output}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Sends the request and reads the answer, going on to the page of an operation done.
fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let response = send(address, method, path, headers, body);
    if method != "POST" {
        return response;
    }
    after_post::shown(path, response, |page| {
        send(address, "GET", page, headers, "")
    })
}

/// Sends one request and reads its answer.
fn send(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len(),
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn session_cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    line.split_once(": ")
        .unwrap()
        .1
        .split_once(';')
        .unwrap()
        .0
        .to_owned()
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = session_cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &headers,
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_session"))
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn item(barcode: &str, call_number: &str) -> ItemData {
    ItemData {
        issue_statement: None,
        enumeration: None,
        chronology: None,
        barcode: Some(barcode.to_owned()),
        inventory_number: None,
        home_branch: "B1".to_owned(),
        holding_branch: "B1".to_owned(),
        item_type: "P1".to_owned(),
        call_number: Some(call_number.to_owned()),
        location: None,
        collection: None,
        price: None,
        replacement_price: None,
        copy_number: None,
        status: ItemStatus::default(),
        acquired_on: None,
        notes: ItemNotes::default(),
        origin: elzevir_app::catalog::ItemOrigin::default(),
    }
}

/// "Dom Casmurro" with two Items on the shelf at the branch `B1`.
fn shelve(store: &ElzevirStore) {
    let WriteOutput::Catalog(CatalogOutput::Record { instance, .. }) = submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    for (barcode, call_number) in [("0002", "869.3 A474d"), ("0001", "869.3 A474d ex.2")] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance,
                item: item(barcode, call_number),
            }))),
        );
    }
}

/// Two staff accounts, a branch, Ana Silva, a record with two Items on the shelf and Ana's
/// hold on it, placed on 2026-11-20. Returns Ana's id.
fn library(data: &Path) -> i64 {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("cir", Permission::OperateDesk),
        ("cat", Permission::Cataloguing),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out([Permission::StaffInterface, permission].into()),
            }),
        );
    }
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(ana)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: central,
            category,
            enrolled: date(2026, 1, 31),
            // Never past, whatever the day the test runs on.
            expires: Some(date(2099, 12, 31)),
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    shelve(&store);
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("reservesallowed".to_owned(), Some("5".to_owned())),
                // Items on the shelf may be held, as at the oracle's MAIN (holds.md, 4.8).
                ("onshelfholds".to_owned(), Some("1".to_owned())),
            ],
        })),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: ana,
            barcode: "0001".to_owned(),
            level: HoldLevel::Record,
            pickup: central,
            from: None,
            until: None,
            note: None,
            at: "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            send: None,
            by_patron: false,
        })),
    );
    store.shutdown().unwrap();
    ana.0
}

#[test]
fn the_list_shows_the_items_to_pull_to_the_circulation_staff() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let path = "/equipe/circulacao/separar?de=2026-11-18&ate=2026-11-20&biblioteca=";
    assert_status(&request(address, "GET", path, &cat, ""), 403);
    assert!(
        request(address, "GET", "/equipe/modulo/circulacao", &cir, "")
            .contains("/equipe/circulacao/separar")
    );

    let page = request(address, "GET", path, &cir, "");
    assert_status(&page, 200);
    assert!(
        page.contains("<h2 class=\"pull-title\">Dom Casmurro</h2>"),
        "{page}"
    );
    assert!(page.contains(&format!(
        "<a href=\"/equipe/leitores/{ana}\">Silva, Ana</a>"
    )));
    assert!(page.contains("1 title, 1 Item to pull"), "{page}");
    assert!(page.contains("1 patron waiting, 2 on the shelf"), "{page}");
    assert!(
        page.contains(
            "Holds placed from 2026-11-18 to 2026-11-20, on the shelves of every branch."
        )
    );
    // The Items follow the shelf: call number order.
    let first = page.find("869.3 A474d</td>").unwrap();
    let second = page.find("869.3 A474d ex.2</td>").unwrap();
    assert!(first < second);
    // A list that fits has no pages and no range.
    assert!(
        !page.contains("pagina=") && !page.contains("Titles 1 to"),
        "{page}"
    );
    assert!(page.contains("<option value=\"\">Every branch</option>"));

    // The default days end today, long after the hold was placed.
    let today = request(address, "GET", "/equipe/circulacao/separar", &cir, "");
    assert_status(&today, 200);
    assert!(today.contains("No Item on the shelves fills a hold placed in these days."));
    // The Circulation hub page counts the list as it opens: empty today, so no line
    // (interface §22 item 19).
    let hub = request(address, "GET", "/equipe/modulo/circulacao", &cir, "");
    assert_status(&hub, 200);
    assert!(!hub.contains("with holds to pull"), "{hub}");
    let swapped = request(
        address,
        "GET",
        "/equipe/circulacao/separar?de=2026-11-21&ate=2026-11-20",
        &cir,
        "",
    );
    assert!(swapped.contains("The first day comes after the last day."));
    assert!(!swapped.contains("pull-rows"));
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/circulacao/separar?de=20/11/2026",
            &cir,
            "",
        ),
        400,
    );
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/circulacao/separar?biblioteca=999",
            &cir,
            "",
        ),
        404,
    );
    drop(server);
}

/// The server designates by itself a hold placed before the library chose it, says why on the
/// page, and writes nothing more while nothing changes.
#[test]
fn where_one_branch_pulls_the_others_do_not_list_the_hold() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (77, 'Anexo');
         UPDATE items SET holding_branch = 77, home_branch = 77 WHERE barcode = '0001';
         UPDATE circulation_settings SET pull_by = 'one_branch';",
    )
    .unwrap();
    let designated = || -> i64 {
        db.query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'circ.designate_holds'",
            [],
            |row| row.get(0),
        )
        .unwrap()
    };
    let (_server, address) = start(data.path());
    let deadline = Instant::now() + Duration::from_secs(30);
    while designated() == 0 {
        assert!(Instant::now() < deadline, "nothing was designated");
        std::thread::sleep(Duration::from_millis(100));
    }
    let cir = sign_in(address, "cir");
    let list = "/equipe/circulacao/separar?de=2026-11-18&ate=2026-11-20";
    let page = request(address, "GET", list, &cir, "");
    assert!(
        page.contains("Central pulls: the patron picks it up there."),
        "{page}"
    );
    assert!(page.contains("1 patron waiting, 1 on the shelf"), "{page}");
    let elsewhere = request(address, "GET", &format!("{list}&biblioteca=77"), &cir, "");
    assert!(
        elsewhere.contains("No Item on the shelves fills a hold"),
        "{elsewhere}"
    );
    // Not on the shelf of Central: it goes on to Anexo, and the Item has a page of its own.
    assert!(
        page.contains("<button type=\"submit\">Not found</button>"),
        "{page}"
    );
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let to = after(&page, "action=\"/equipe/circulacao/separar/").to_owned();
    let hold = after(&page, "name=\"hold\" value=\"").to_owned();
    let said = request(
        address,
        "POST",
        &format!("/equipe/circulacao/separar/{to}"),
        &form,
        &format!(
            "csrf={}&hold={hold}&de=2026-11-18&ate=2026-11-20",
            csrf(&page)
        ),
    );
    assert_status(&said, 303);
    let path = "/equipe/circulacao/nao-encontrados";
    let missing = request(address, "GET", path, &cir, "");
    assert_status(&missing, 200);
    assert!(missing.contains(", by cir"), "{missing}");
    let item = after(&missing, "name=\"item\" value=\"").to_owned();
    let found = |token: &str| {
        request(
            address,
            "POST",
            path,
            &form,
            &format!("csrf={token}&item={item}"),
        )
    };
    assert_status(&found("x"), 403);
    assert_status(&found(csrf(&missing)), 303);
    assert_status(&found(csrf(&missing)), 422);
    // Two more looks of the server, at least.
    std::thread::sleep(Duration::from_secs(7));
    let settled = designated();
    std::thread::sleep(Duration::from_secs(7));
    assert_eq!(designated(), settled);
}

#[test]
fn an_item_not_on_the_shelf_is_lost_and_ends_only_the_hold_that_asked_for_it_alone() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let database = data.path().join("elzevir.db");
    let sql = |text: &str| {
        let db = rusqlite::Connection::open(&database).unwrap();
        db.busy_timeout(Duration::from_secs(10)).unwrap();
        db.execute_batch(text).unwrap();
    };
    let list = "/equipe/circulacao/separar?de=2026-11-18&ate=2026-11-20";
    {
        // The library did not choose it: the list offers nothing.
        let (_server, address) = start(data.path());
        let cir = sign_in(address, "cir");
        let page = request(address, "GET", list, &cir, "");
        assert!(!page.contains("Not on the shelf"), "{page}");
    }
    sql(
        "UPDATE circulation_settings SET can_mark_holds_to_pull_as_lost = 'allow_and_notify',
                                         update_item_when_lost_from_hold_list = 4;
         UPDATE patrons SET email = 'ana@example.org';
         INSERT INTO notice_texts (kind, subject, body)
         VALUES ('HOLD_CANCELLATION', 'Hold', '{title}: {reason}');",
    );
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let page = request(address, "GET", list, &cir, "");
    let post = |page: &str, action: &str| {
        let hold = after(page, "name=\"hold\" value=\"");
        let body = format!(
            "csrf={}&hold={hold}&de=2026-11-18&ate=2026-11-20&biblioteca=",
            csrf(page)
        );
        send(address, "POST", action, &form, &body)
    };
    let action = |page: &str| {
        after(page, "class=\"pull-lost\"><summary>Not on the shelf</summary>\n<form method=\"post\" action=\"")
            .to_owned()
    };

    // The hold takes any Item: it goes on, for the other one.
    assert!(page.contains("The hold stays in the queue, for another item of the title."));
    let first = action(&page);
    let done = post(&page, &first);
    assert_status(&done, 303);
    assert!(done.contains(&format!("location: {list}")), "{done}");
    let page = request(address, "GET", list, &cir, "");
    assert!(
        page.contains("Item marked as lost. The hold stays in the queue"),
        "{page}"
    );
    assert!(page.contains("1 patron waiting, 1 on the shelf"), "{page}");
    // Sent again from a page read before: the Item is lost already.
    let again = post(&page, &first);
    assert_status(&again, 422);
    assert!(
        again.contains("is no longer as the list showed it"),
        "{again}"
    );

    // The hold asks for the other Item alone: it ends, and Ana is told.
    sql("UPDATE holds SET item_id = (SELECT id FROM items WHERE lost = 0)");
    let page = request(address, "GET", list, &cir, "");
    assert!(
        page.contains("because it asks for this item only"),
        "{page}"
    );
    let done = post(&page, &action(&page));
    assert_status(&done, 303);
    let page = request(address, "GET", list, &cir, "");
    assert!(
        page.contains("was cancelled. The patron is told by e-mail."),
        "{page}"
    );
    assert!(
        page.contains("No Item on the shelves fills a hold"),
        "{page}"
    );
    let db = rusqlite::Connection::open(&database).unwrap();
    let left: (i64, i64, i64, String) = db
        .query_row(
            "SELECT (SELECT count(*) FROM holds), (SELECT count(*) FROM items WHERE lost = 4),
                    (SELECT count(*) FROM notices WHERE patron_id = ?1 AND kind = 'HOLD_CANCELLATION'),
                    (SELECT reason FROM notice_cancelled_holds)",
            [ana],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        left,
        (0, 2, 1, "The item was not found on the shelf.".to_owned())
    );
    drop(server);
}

/// 119 more titles with a hold of `patron` each, beside "Dom Casmurro": the call numbers run
/// against the titles, so the two orders differ.
fn shelve_many(data: &Path, patron: i64) {
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute_batch(&format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 119)
             INSERT INTO instances (id, work_id, title)
             SELECT 1000 + i, (SELECT min(id) FROM works), printf('Volume %03d', i) FROM n;
             INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id,
                                call_number)
             SELECT id, printf('V%d', id), b.branch, b.branch, b.policy,
                    printf('900 %04d', 2000 - id)
             FROM instances,
                  (SELECT home_branch AS branch, policy_id AS policy FROM items LIMIT 1) b
             WHERE id > 1000;
             INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on,
                                created_at)
             SELECT {patron}, id, (SELECT home_branch FROM items LIMIT 1), 1, '2026-11-20',
                    '2026-11-20T10:00:00-03:00[America/Sao_Paulo]'
             FROM instances WHERE id > 1000;"
        ))
        .unwrap();
}

/// The titles of a page of the list, in its order.
fn titles(page: &str) -> Vec<&str> {
    page.split("<h2 class=\"pull-title\">")
        .skip(1)
        .map(|rest| rest.split_once("</h2>").unwrap().0)
        .collect()
}

#[test]
fn a_long_list_comes_in_pages_with_its_total_and_whole_for_the_paper() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    shelve_many(data.path(), ana);
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |more: &str| {
        let path = format!("/equipe/circulacao/separar?de=2026-11-18&ate=2026-11-20{more}");
        let page = request(address, "GET", &path, &cir, "");
        assert_status(&page, 200);
        page
    };

    // The total is of the whole list, and each page follows the shelves.
    let first = get("");
    assert!(first.contains("120 titles, 120 Items to pull"), "{first}");
    assert!(first.contains("Titles 1 to 50 of 120."), "{first}");
    assert_eq!(titles(&first).len(), 50);
    assert_eq!(titles(&first)[..2], ["Dom Casmurro", "Volume 119"]);
    assert!(!first.contains("rel=\"prev\""));
    let next = "/equipe/circulacao/separar?de=2026-11-18&#38;ate=2026-11-20&#38;pagina=2";
    assert!(
        first.contains(&format!("<a href=\"{next}\" rel=\"next\">")),
        "{first}"
    );
    let second = get("&pagina=2");
    assert!(second.contains("Titles 51 to 100 of 120."));
    assert_eq!(titles(&second)[0], "Volume 070");
    let last = get("&pagina=3");
    assert!(last.contains("Titles 101 to 120 of 120."));
    assert_eq!(titles(&last).last(), Some(&"Volume 001"));
    assert!(!last.contains("rel=\"next\""));
    // Past the end is the last page: titles pulled meanwhile shorten the list.
    assert_eq!(titles(&get("&pagina=9")), titles(&last));

    // By title, the order stays in the filter form and in the pages.
    let by_title = get("&ordem=titulo&pagina=3");
    assert_eq!(titles(&by_title).last(), Some(&"Volume 119"));
    assert!(by_title.contains("<input type=\"hidden\" name=\"ordem\" value=\"titulo\">"));
    assert!(by_title.contains("ordem=titulo&#38;pagina=2\" rel=\"prev\""));

    // The whole list, for the paper, has every title once, in the same order.
    let whole = get("&pagina=todas");
    let pages = [titles(&first), titles(&second), titles(&last)].concat();
    assert_eq!(titles(&whole), pages);
    assert!(!whole.contains("rel=\"next\"") && !whole.contains(" of 120."));
    assert!(whole.contains("Show it in pages"));
    drop(server);
}

/// The value after the first `marker` on the page, up to the closing quote.
fn after<'a>(page: &'a str, marker: &str) -> &'a str {
    page.split_once(marker)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

#[test]
fn the_desk_cancels_a_hold_with_a_reason_of_the_library() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let reasons = "/equipe/circulacao/motivos";
    assert_status(&request(address, "GET", reasons, &cat, ""), 403);
    let empty = request(address, "GET", reasons, &cir, "");
    assert_status(&empty, 200);
    let token = csrf(&empty).to_owned();
    let post = |path: &str, body: &str| {
        request(
            address,
            "POST",
            path,
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let added = post(reasons, "name=Exemplar+danificado");
    assert!(added.contains("value=\"Exemplar danificado\""), "{added}");
    assert_status(&post(reasons, "name=exemplar+DANIFICADO"), 422);
    let reason = after(&added, "name=\"id\" value=\"").to_owned();

    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(page.contains(&format!(
        "<option value=\"{reason}\">Exemplar danificado</option>"
    )));
    let hold = after(&page, "value=\"cancel:").to_owned();
    let cancelled = post(
        &format!("{record}/reservas"),
        &format!("op=cancel:{hold}&reason={reason}"),
    );
    assert!(cancelled.contains("Hold cancelled."), "{cancelled}");
    drop(server);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let kept: String = db
        .query_row("SELECT cancellation_reason FROM ended_holds", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, "Exemplar danificado");
}

/// docs/specs/circulation/holds.md, item 25: the patron's ended holds, with the circulation
/// permission, logged as an opening of the record.
#[test]
fn the_patron_record_shows_the_ended_holds() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.execute("UPDATE patrons SET reading_history = 1", [])
            .unwrap();
    }
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let cat = sign_in(address, "cat");
    let record = format!("/equipe/leitores/{ana}");
    let history = format!("{record}/reservas/historico");
    let none = request(address, "GET", &history, &cir, "");
    assert_status(&none, 200);
    assert!(
        none.contains("No ended holds kept for this patron."),
        "{none}"
    );
    assert_status(&request(address, "GET", &history, &cat, ""), 403);
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/leitores/999999/reservas/historico",
            &cir,
            "",
        ),
        404,
    );

    let page = request(address, "GET", &record, &cir, "");
    assert!(page.contains(&format!("href=\"{history}\"")), "{page}");
    let hold = after(&page, "value=\"cancel:").to_owned();
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let cancelled = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &form,
        &format!("csrf={}&op=cancel:{hold}", csrf(&page)),
    );
    assert!(cancelled.contains("Hold cancelled."), "{cancelled}");
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let views = || -> i64 {
        db.query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.view'",
            [],
            |row| row.get(0),
        )
        .unwrap()
    };
    let before = views();
    let ended = request(address, "GET", &history, &cir, "");
    assert!(ended.contains("<td>Cancelled</td>"), "{ended}");
    assert!(!ended.contains("No ended holds"), "{ended}");
    assert_eq!(views(), before + 1);
    drop(server);
}

/// docs/specs/circulation/checkout.md, items 19 to 22: the on-site box shows only when
/// `elzevir.toml` turns it on, and the loan it makes is due at 23:59 and marked on site.
#[test]
fn the_desk_lends_on_site_when_the_library_turns_it_on() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    {
        let store = ElzevirStore::open(
            &data.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let values = [
            ("maxissueqty", "5"),
            ("maxonsiteissueqty", "5"),
            ("issuelength", "14"),
        ]
        .iter()
        .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
        .collect();
        submit(
            &store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values,
            })),
        );
        store.shutdown().unwrap();
    }
    let record = format!("/equipe/leitores/{ana}");
    let checkout = |address: SocketAddr, barcode: &str| {
        let cir = sign_in(address, "cir");
        let page = request(address, "GET", &record, &cir, "");
        // The record lends at the session's active branch, which it carries.
        let desk = after(page.split_once("name=\"desk\"").unwrap().1, "value=\"").to_owned();
        let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
        let lent = request(
            address,
            "POST",
            &format!("{record}/circulacao"),
            &form,
            &format!(
                "csrf={}&op=lend&barcode={barcode}&desk={desk}&on_site=1",
                csrf(&page)
            ),
        );
        (page, lent)
    };
    // Whether the loan is on site, and whether it is due at 23:59 of its own day.
    let on_site = |barcode: &str| -> (i64, bool) {
        let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
        db.query_row(
            "SELECT loans.on_site, substr(loans.due, 1, 16) = \
             substr(loans.issued_at, 1, 10) || 'T23:59' FROM loans JOIN items ON items.id = loans.item_id \
             WHERE items.barcode = ?1",
            [barcode],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
    };

    let (server, address) = start(data.path());
    let (page, lent) = checkout(address, "0002");
    assert!(!page.contains("name=\"on_site\""), "{page}");
    assert!(!lent.contains("On site: due today"), "{lent}");
    drop(server);
    assert_eq!(on_site("0002"), (0, false));

    std::fs::write(
        data.path().join("elzevir.toml"),
        "[circulation]\non_site_checkouts = true\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let (page, lent) = checkout(address, "0001");
    assert!(page.contains("name=\"on_site\" value=\"1\""), "{page}");
    assert!(lent.contains("On site: due today, not renewed"), "{lent}");
    drop(server);
    assert_eq!(on_site("0001"), (1, true));
}

/// docs/specs/circulation/check-in.md, items 10 to 13: with `record_local_use` on, a
/// check-in of an Item not on loan is an in-house use the circulation report counts.
#[test]
fn a_checkin_without_a_loan_is_an_in_house_use_in_the_report() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[circulation]\nrecord_local_use = true\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let desk_page = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    assert_status(&desk_page, 200);
    let desks = desk_page.split_once("name=\"desk\"").unwrap().1;
    let desk = after(desks, "value=\"");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let used = request(
        address,
        "POST",
        "/equipe/circulacao/devolucao",
        &form,
        &format!("csrf={}&barcode=0002&desk={desk}", csrf(&desk_page)),
    );
    assert!(used.contains("Recorded as in-house use."), "{used}");
    let report = request(
        address,
        "GET",
        "/equipe/relatorios?relatorio=circulacao&de=2000-01-01&ate=2100-12-31",
        &cir,
        "",
    );
    let cells: String = report.split_whitespace().collect();
    assert!(
        cells.contains("<thscope=\"col\">In-houseuses</th>"),
        "{report}"
    );
    assert!(
        cells.contains("<td>Central</td><td>Nocategory</td><td>0</td><td>0</td><td>1</td>"),
        "{report}"
    );
    drop(server);
}

/// docs/specs/circulation/transfers.md, items 1, 4, 6, 8 and 9: Ana's hold holds the Item
/// back until the desk sends it anyway; the other branch sees it coming and cancels it.
#[test]
fn the_desk_sends_an_item_to_another_branch_and_it_shows_there() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B2".to_owned(),
            name: "Norte".to_owned(),
        }])),
    );
    let codes = store.codes().unwrap();
    let id = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id.0;
    let (central, north) = (id("Central"), id("Norte"));
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let (cir, cat) = (sign_in(address, "cir"), sign_in(address, "cat"));
    let path = "/equipe/circulacao/transferencias";
    assert_status(&request(address, "GET", path, &cat, ""), 403);
    assert!(request(address, "GET", "/equipe/circulacao/devolucao", &cir, "").contains(path));
    let page = request(
        address,
        "GET",
        &format!("{path}?biblioteca={central}"),
        &cir,
        "",
    );
    assert_status(&page, 200);
    assert!(page.contains("Nothing on its way here."), "{page}");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: String| request(address, "POST", path, &form, &body);
    let token = csrf(&page).to_owned();
    let held = post(format!(
        "csrf={token}&desk={central}&to={north}&barcode=0002&op=send"
    ));
    assert_status(&held, 200);
    assert!(
        held.contains("A hold picked up at Central wants this item; it was not sent."),
        "{held}"
    );
    assert!(held.contains("value=\"send-anyway\""), "{held}");
    let sent = post(format!(
        "csrf={token}&desk={central}&to={north}&barcode=0002&op=send-anyway"
    ));
    assert!(sent.contains("0002 is on its way to Norte."), "{sent}");
    assert!(!sent.contains("value=\"send-anyway\""), "{sent}");
    let there = request(
        address,
        "GET",
        &format!("{path}?biblioteca={north}"),
        &cir,
        "",
    );
    let cells: String = there.split_whitespace().collect();
    assert!(cells.contains("<td>Central</td><td>0002</td>"), "{there}");
    assert!(there.contains("Sent by hand"), "{there}");
    let cancel = after(&there, "value=\"cancel:");
    let body = format!("csrf={token}&desk={north}&op=cancel:{cancel}");
    let cancelled = post(body.clone());
    assert!(
        cancelled.contains("The transfer was cancelled"),
        "{cancelled}"
    );
    assert!(
        cancelled.contains("Nothing on its way here."),
        "{cancelled}"
    );
    let again = post(body);
    assert_status(&again, 422);
    assert!(
        again.contains("That transfer is no longer open."),
        "{again}"
    );
    let same = post(format!(
        "csrf={token}&desk={central}&to={central}&barcode=0001&op=send"
    ));
    assert_status(&same, 422);
    assert!(
        same.contains("The item is already at that branch."),
        "{same}"
    );
    assert_status(&post(format!("csrf=x&desk={central}&op=send")), 403);
    drop(server);
}

/// docs/specs/circulation/transfers.md, item 10: only who may change the settings sees the
/// limits; an unticked pair becomes a limit, and the desk then refuses that transfer.
#[test]
fn the_limits_page_keeps_items_of_a_policy_between_branches() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = ElzevirStore::open(
        &data.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B2".to_owned(),
            name: "Norte".to_owned(),
        }])),
    );
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "adm".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::CirculationBackOffice,
                Permission::CirculationPolicy,
            ]
            .into(),
        }),
    );
    let codes = store.codes().unwrap();
    let id = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id.0;
    let (central, north) = (id("Central"), id("Norte"));
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let (cir, adm) = (sign_in(address, "cir"), sign_in(address, "adm"));
    let path = "/equipe/circulacao/limites";
    assert_status(&request(address, "GET", path, &cir, ""), 403);
    let page = request(address, "GET", path, &adm, "");
    assert_status(&page, 200);
    let policy = after(&page, "name=\"policy\" value=\"").to_owned();
    // Everything is allowed at first: both pairs are ticked.
    for pair in [format!("{central}-{north}"), format!("{north}-{central}")] {
        assert!(
            page.contains(&format!("value=\"{pair}\" checked")),
            "{pair}\n{page}"
        );
    }
    let form = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    // Only north to central stays ticked: central to north becomes a limit.
    let saved = request(
        address,
        "POST",
        path,
        &form,
        &format!("csrf={token}&policy={policy}&allowed={north}-{central}"),
    );
    assert!(saved.contains("Transfer limits saved."), "{saved}");
    assert!(
        saved.contains(&format!("value=\"{central}-{north}\" aria-label")),
        "{saved}"
    );
    let refused = request(
        address,
        "POST",
        "/equipe/circulacao/transferencias",
        &form,
        &format!("csrf={token}&desk={central}&to={north}&barcode=0001&op=send-anyway"),
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("A transfer limit keeps items of this policy"),
        "{refused}"
    );
    the_order_of_the_network(data.path(), address, (&cir, &adm), (central, north));
    the_groups_of_the_network(address, (&cir, &adm), (central, north));
    assert_status(
        &request(address, "POST", path, &form, "csrf=x&policy=1&nonsense=1"),
        400,
    );
    drop(server);
}

/// The page of the order of the branches: who opens it, what it says while it decides
/// nothing, and what it keeps.
fn the_order_of_the_network(
    data: &Path,
    address: SocketAddr,
    (cir, adm): (&str, &str),
    (central, north): (i64, i64),
) {
    let path = "/equipe/circulacao/ordem-de-separacao";
    assert_status(&request(address, "GET", path, cir, ""), 403);
    let page = request(address, "GET", path, adm, "");
    assert_status(&page, 200);
    assert!(
        page.contains("Today every branch with a copy pulls"),
        "{page}"
    );
    let place = |branch: i64, place: u8| format!("name=\"place-{branch}\" value=\"{place}\"");
    assert!(page.contains(&place(central, 1)) && page.contains(&place(north, 2)));
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute("UPDATE circulation_settings SET pull_by = 'one_branch'", [])
        .unwrap();
    let form = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let send = |body: &str| request(address, "POST", path, &form, body);
    let saved = send(&format!("csrf={token}&place-{central}=2&place-{north}=1"));
    assert!(saved.contains("Order saved."), "{saved}");
    assert!(!saved.contains("decides nothing"), "{saved}");
    assert!(saved.contains(&place(central, 2)) && saved.contains(&place(north, 1)));
    let refused = send(&format!("csrf={token}&place-{central}=1&place-99999=2"));
    assert_status(&refused, 422);
    assert!(refused.contains(&place(north, 1)), "{refused}");
    assert_status(&send(&format!("csrf=x&place-{central}=1")), 403);
    assert_status(&send(&format!("csrf={token}&place-{central}=first")), 400);
}

/// The page of the groups of branches: who opens it, and a group that is created, refused,
/// changed and deleted (docs/specs/operations/branch-groups.md, items 2 to 4).
fn the_groups_of_the_network(
    address: SocketAddr,
    (cir, adm): (&str, &str),
    (central, north): (i64, i64),
) {
    let path = "/equipe/admin/grupos-de-unidades";
    assert_status(&request(address, "GET", path, cir, ""), 403);
    let page = request(address, "GET", path, adm, "");
    assert_status(&page, 200);
    assert!(page.contains("There is no group yet"), "{page}");
    let form = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&page).to_owned();
    let send = |body: &str| {
        request(
            address,
            "POST",
            path,
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    let town = format!("nome=Town&reservas=1&unidade={central}&unidade={north}");
    let saved = send(&town);
    assert!(saved.contains("Group saved."), "{saved}");
    assert!(saved.contains("<strong>Town</strong> (holds)"), "{saved}");
    let refused = send(&town);
    assert_status(&refused, 422);
    assert!(refused.contains("already a group called"), "{refused}");
    // What was typed stays, in the open form of the new group.
    assert!(
        refused.contains("<details class=\"registry-new\" open>"),
        "{refused}"
    );
    let group = refused
        .split_once("name=\"grupo\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap()
        .0;
    let changed = send(&format!(
        "grupo={group}&nome=Coast&devolucoes=1&unidade={north}"
    ));
    assert!(
        changed.contains("<strong>Coast</strong> (returns)"),
        "{changed}"
    );
    let deleted = send(&format!("grupo={group}&apagar=1"));
    assert!(deleted.contains("Group deleted."), "{deleted}");
    assert!(deleted.contains("There is no group yet"), "{deleted}");
    assert_status(&send("apagar=1"), 400);
    assert_status(
        &request(address, "POST", path, &form, "csrf=x&nome=Town"),
        403,
    );
}

/// What leaves for another branch together: the list on paper, the arrival that is read, and
/// the end with one missing, as the desk sees them.
#[test]
fn a_shipment_is_formed_received_and_closed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.busy_timeout(Duration::from_secs(10)).unwrap();
    db.execute_batch("INSERT INTO branches (id, name) VALUES (77, 'Anexo');")
        .unwrap();
    let central: i64 = db
        .query_row(
            "SELECT id FROM branches WHERE name = 'Central'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |path: &str| {
        let page = request(address, "GET", path, &cir, "");
        assert_status(&page, 200);
        page
    };
    let path = "/equipe/circulacao/remessas";
    let to_send = format!("{path}?biblioteca={central}");
    let form = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
    let token = csrf(&get(&to_send)).to_owned();
    let post = |path: &str, body: &str| {
        let body = format!("csrf={token}&{body}");
        request(address, "POST", path, &form, &body)
    };
    let transfer = "/equipe/circulacao/transferencias";
    assert!(get(transfer).contains(path));
    for barcode in ["0001", "0002"] {
        let sent = post(
            transfer,
            &format!("desk={central}&to=77&barcode={barcode}&op=send-anyway"),
        );
        assert!(sent.contains("is on its way to Anexo."), "{sent}");
    }

    let page = get(&to_send);
    assert!(page.contains("2 items"), "{page}");
    assert!(page.contains("To Anexo"), "{page}");
    let boxes: Vec<String> = page
        .split("name=\"transfer\" value=\"")
        .skip(1)
        .map(|rest| format!("&transfer={}", rest.split('"').next().unwrap()))
        .collect();
    assert_eq!(boxes.len(), 2);
    let ask = format!("branch={central}&to=77&op=form");
    assert_status(&post(path, &ask), 422);
    let all = format!("{ask}{}", boxes.concat());
    let formed = post(path, &all);
    assert_status(&formed, 303);
    // The other desk had the same page open.
    let again = post(path, &all);
    assert_status(&again, 422);
    assert!(
        again.contains("already left in another shipment"),
        "{again}"
    );

    // The network in one look: two on their way to Anexo.
    let network: String = get(transfer).split_whitespace().collect();
    let cells = format!(
        "<ahref=\"{path}?biblioteca=77\">0</a></td><td><ahref=\"{transfer}?biblioteca=77\">2</a></td>"
    );
    assert!(network.contains(&cells), "{network}");

    let one = formed
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
        .to_owned();
    let paper = get(&one);
    assert!(paper.contains("From Central to Anexo"), "{paper}");
    assert!(paper.contains("0 of 2 read"), "{paper}");
    assert!(paper.contains("Print this page"), "{paper}");
    assert!(paper.contains("Undo the shipment"), "{paper}");
    let arrived = post("/equipe/circulacao/devolucao", "desk=77&barcode=0001");
    assert!(!arrived.starts_with("HTTP/1.1 4"), "{arrived}");
    let half = get(&one);
    assert!(half.contains("1 of 2 read"), "{half}");
    assert!(!half.contains("Undo the shipment"), "{half}");
    let shipment = one.rsplit('/').next().unwrap();
    let body = |op: &str| format!("branch=0&shipment={shipment}&op={op}");
    assert_status(&post(path, &body("undo")), 422);
    assert_status(&post(path, &body("close")), 303);
    let end = get(&one);
    assert!(end.contains("1 item did not arrive"), "{end}");
    assert!(get(&to_send).contains("1 item did not arrive"));
    assert_status(
        &request(address, "GET", &format!("{path}/999"), &cir, ""),
        404,
    );
    let other = sign_in(address, "cat");
    assert_status(&request(address, "GET", path, &other, ""), 403);
}
