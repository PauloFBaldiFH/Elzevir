// SPDX-License-Identifier: GPL-3.0-or-later
//! The holds waiting for pickup as a work list, through the running server
//! (docs/specs/circulation/holds.md, items 26 to 40 and 52 to 60; tasks W1-16, W2-22 and
//! W2-21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

mod after_post;

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::ToSpan;
use jiff::civil::{Date, date};

mod hold_queue;
mod hold_slip;
mod waiting_holds_actions;
mod waiting_holds_collect;
mod waiting_holds_expiry;

/// Patrons with a waiting hold: one due today, one at the other branch, one past its
/// pickup day, and the rest waiting, more than one page in all.
const PATRONS: i64 = 62;

/// The library's time zone, which `elzevir.toml` names.
const ZONE: &str = "America/Sao_Paulo";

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

fn after<'a>(page: &'a str, marker: &str) -> &'a str {
    page.split_once(marker)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn today() -> Date {
    jiff::Timestamp::now()
        .to_zoned(jiff::tz::TimeZone::get(ZONE).unwrap())
        .date()
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").map_or("", |parts| parts.1)
}

fn named_codes(store: &ElzevirStore) {
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::Branch, "B2", "Norte"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        );
    }
}

/// "Dom Casmurro" with the Item `0001`; returns the Instance's id.
fn record(store: &ElzevirStore) -> i64 {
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
    add_item(store, instance, "0001", "B1");
    instance.0
}

/// An Item of `home`, now at Central.
fn add_item(
    store: &ElzevirStore,
    instance: elzevir_domain::catalog::InstanceId,
    barcode: &str,
    home: &str,
) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                issue_statement: None,
                enumeration: None,
                chronology: None,
                barcode: Some(barcode.to_owned()),
                inventory_number: None,
                home_branch: home.to_owned(),
                holding_branch: "B1".to_owned(),
                item_type: "P1".to_owned(),
                call_number: None,
                location: None,
                collection: None,
                price: None,
                replacement_price: None,
                copy_number: None,
                status: ItemStatus::default(),
                acquired_on: None,
                notes: ItemNotes::default(),
                origin: elzevir_app::catalog::ItemOrigin::default(),
            },
        }))),
    );
}

/// Fictional patrons `Leitor 01` to `Leitor 62`; returns their ids in order.
fn patrons(store: &ElzevirStore, branch: elzevir_domain::catalog::BranchId) -> Vec<i64> {
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    (1..=PATRONS)
        .map(|n| {
            let WriteOutput::Patrons(PatronOutput::Added(id)) = submit(
                store,
                WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                    cardnumber: format!("W{n:04}"),
                    surname: format!("Leitor {n:02}"),
                    first_name: Some("Fictício".to_owned()),
                    preferred_name: None,
                    second_email: None,
                    external_id: None,
                    cpf: None,
                    date_of_birth: None,
                    email: None,
                    phone: None,
                    mobile_number: None,
                    address: None,
                    branch,
                    category,
                    enrolled: date(2026, 1, 31),
                    expires: None,
                    staff_note: None,
                    reading_history: ReadingHistory::NotKept,
                    extra: Vec::new(),
                }))),
            ) else {
                panic!("no patron");
            };
            id.0
        })
        .collect()
}

/// The staff, two branches, the patrons and one waiting hold each, set aside as the
/// check-in leaves them (holds.md, item 12). Today is closed at Central. Returns the
/// patrons' ids.
fn library(data: &Path) -> Vec<i64> {
    std::fs::write(
        data.join("elzevir.toml"),
        format!("[library]\ntime_zone = \"{ZONE}\"\n"),
    )
    .unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("res", vec![Permission::OperateDesk, Permission::Holds]),
        ("cir", vec![Permission::OperateDesk]),
        ("regras", vec![Permission::CirculationPolicy]),
        (
            "fila",
            vec![
                Permission::OperateDesk,
                Permission::Holds,
                Permission::ReorderHolds,
            ],
        ),
        (
            "compra",
            vec![
                Permission::OperateDesk,
                Permission::Holds,
                Permission::PurchaseSuggestions,
            ],
        ),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface]
                    .into_iter()
                    .chain(permissions)
                    .collect(),
            }),
        );
    }
    named_codes(&store);
    let branches = store.codes().unwrap().branches;
    let mut branches = branches.iter().map(|branch| branch.id);
    let (central, norte) = (branches.next().unwrap(), branches.next().unwrap());
    let instance = record(&store);
    let ids = patrons(&store, central);
    store.shutdown().unwrap();

    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let item: i64 = db
        .query_row("SELECT id FROM items WHERE barcode = '0001'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let today = today();
    for (n, patron) in ids.iter().enumerate() {
        let (pickup, last_day, item) = match n {
            0 => (central, today, Some(item)),
            1 => (norte, today + 3.days(), None),
            2 => (central, today - 2.days(), None),
            _ => (central, today + 5.days(), None),
        };
        db.execute(
            "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority,
                                placed_on, created_at, found, waiting_since, expires_on)
             VALUES (?1, ?2, ?3, ?4, 0, '2026-12-01', '2026-12-01T10:00:00-03:00', 'W',
                     ?5, ?6)",
            rusqlite::params![
                patron,
                instance,
                item,
                pickup.0,
                (last_day - 7.days()).to_string(),
                last_day.to_string()
            ],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO calendar_dates (branch_id, day, open, title) VALUES (?1, ?2, 0, 'Fechado')",
        rusqlite::params![central.0, today.to_string()],
    )
    .unwrap();
    ids
}

/// The total the list states.
fn list_total(page: &str) -> u64 {
    let after = page.split_once("In all: ").unwrap().1;
    after.split_once('.').unwrap().0.parse().unwrap()
}

/// The second page continues the waiting group and ends with the past ones; a page past
/// the end goes to the last one.
fn assert_second_page(address: SocketAddr, res: &str) -> String {
    let path = "/equipe/circulacao/aguardando";
    let second = request(address, "GET", &format!("{path}?pagina=2"), res, "");
    for text in [
        "Holds 51 to 62 of 62.",
        "<h2 id=\"waiting-waiting\">Waiting (60)</h2>",
        "<h2 id=\"waiting-past\">Past the pickup day, to collect (1)</h2>",
        "Leitor 03, Fictício",
        "rel=\"prev\"",
    ] {
        assert!(second.contains(text), "{text} not in\n{second}");
    }
    assert_eq!(second.matches("<tr><td>").count(), 12);
    let past = request(address, "GET", &format!("{path}?pagina=9"), res, "");
    assert_status(&past, 303);
    assert!(
        past.contains(&format!("location: {path}?pagina=2")),
        "{past}"
    );
    second
}

#[test]
fn the_home_count_opens_the_list_of_holds_waiting_for_pickup() {
    let data = tempfile::tempdir().unwrap();
    let ids = library(data.path());
    let (server, address) = start(data.path());
    let res = sign_in(address, "res");
    let path = "/equipe/circulacao/aguardando";

    // The home count is read at the session's active branch, the first (interface §22
    // item 14): the 61 holds to be picked up at Central, not the one at Norte. It links to
    // the list at Central, and the Circulation hub page has it.
    let central: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT min(id) FROM branches", [], |row| row.get(0))
        .unwrap();
    let at_central = format!("{path}?biblioteca={central}");
    let home = request(address, "GET", "/equipe", &res, "");
    assert!(home.contains("<a class=\"module-link\" href=\"/equipe/modulo/circulacao\">"));
    assert!(request(address, "GET", "/equipe/modulo/circulacao", &res, "").contains(path));
    assert_counted_at(address, &res, &at_central, 61);

    // The whole list has the hold at Norte too.
    let first = request(address, "GET", path, &res, "");
    assert_status(&first, 200);
    assert_eq!(list_total(&first), 62);
    for text in [
        "Last day today: 1. Waiting: 60. Past the pickup day: 1. Patron asked to cancel: 0. In all: 62.",
        "Holds 1 to 50 of 62.",
        "<h2 id=\"waiting-due-today\">Last day today (1)</h2>",
        "<h2 id=\"waiting-waiting\">Waiting (60)</h2>",
        "Leitor 01, Fictício",
        "<td>0001</td>",
        "<td>Norte</td>",
        "pagina=2\" rel=\"next\"",
    ] {
        assert!(first.contains(text), "{text} not in\n{first}");
    }
    assert!(!first.contains("waiting-past"), "{first}");
    assert_eq!(first.matches("<tr><td>").count(), 50);
    let due_today = first.find("Leitor 01,").unwrap();
    let other_branch = first.find("Leitor 02,").unwrap();
    assert!(due_today < other_branch);

    let second = assert_second_page(address, &res);

    // A branch other than the desk's: each branch keeps its own holds.
    let norte = first
        .split(">Norte</option>")
        .next()
        .unwrap()
        .rsplit("<option value=\"")
        .next()
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    let only = request(
        address,
        "GET",
        &format!("{path}?biblioteca={norte}"),
        &res,
        "",
    );
    assert!(only.contains("In all: 1."), "{only}");
    assert!(only.contains("Leitor 02,") && !only.contains("Leitor 01,"));
    assert_status(
        &request(address, "GET", &format!("{path}?biblioteca=999"), &res, ""),
        404,
    );

    // The row links to the record, where the hold is cancelled; a hold cancelled after
    // the home counted it is not on the list.
    let third = ids.get(2).unwrap();
    assert!(second.contains(&format!(
        "href=\"/equipe/leitores/{third}?secao=reservas#holds-title\""
    )));
    let record = format!("/equipe/leitores/{third}");
    let page = request(address, "GET", &record, &res, "");
    assert!(page.contains("id=\"holds-title\""), "{page}");
    let hold = after(&page, "value=\"cancel:").to_owned();
    let form = format!("{res}Content-Type: application/x-www-form-urlencoded\r\n");
    let cancelled = request(
        address,
        "POST",
        &format!("{record}/reservas"),
        &form,
        &format!("csrf={}&op=cancel:{hold}", csrf(&page)),
    );
    assert!(cancelled.contains("Hold cancelled."), "{cancelled}");
    let after_cancel = request(address, "GET", path, &res, "");
    assert!(
        after_cancel.contains("Past the pickup day: 0. Patron asked to cancel: 0. In all: 61."),
        "{after_cancel}"
    );
    assert_counted_at(address, &res, &at_central, 60);
    drop(server);
    assert_logged(data.path(), &ids);
}

/// The home and the Circulation hub page count `count` holds waiting at Central, link to
/// the list at Central, and that list adds up to the count, with no patron on the hub page
/// (interface §22 items 14 and 19).
fn assert_counted_at(address: SocketAddr, account: &str, at_central: &str, count: u64) {
    let home = request(address, "GET", "/equipe", account, "");
    assert!(
        home.contains(&format!(
            "<a class=\"pending-chip\" href=\"{at_central}\">{count} holds on the shelf</a>"
        )),
        "{home}"
    );
    let hub = request(address, "GET", "/equipe/modulo/circulacao", account, "");
    assert_status(&hub, 200);
    assert!(
        hub.contains(&format!(
            "<a href=\"{at_central}\">{count} holds waiting for pickup</a>"
        )),
        "{hub}"
    );
    assert!(hub.contains(">Pending</h2>"), "{hub}");
    assert!(
        !hub.contains("Leitor") && !hub.contains("Fictício"),
        "{hub}"
    );
    let counted = request(address, "GET", at_central, account, "");
    assert_status(&counted, 200);
    assert_eq!(list_total(&counted), count);
}

/// Each opening that showed names is one entry, in the History of each patron shown.
fn assert_logged(data: &Path, ids: &[i64]) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    let mut entries = db
        .prepare(
            "SELECT seq, command FROM audit_log WHERE kind = 'patrons.view_waiting_holds'
             ORDER BY seq",
        )
        .unwrap();
    let entries: Vec<(i64, String)> = entries
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    // Central (the home count's list), first page, second page, Norte, after the
    // cancellation, Central again; not the page past the end nor the unknown branch.
    assert_eq!(entries.len(), 6, "{entries:?}");
    let shown = |seq: i64| -> i64 {
        db.query_row(
            "SELECT count(*) FROM audit_entities WHERE audit_seq = ?1 AND entity_kind = ?2",
            [seq, AuditEntity::Patron.number()],
            |row| row.get(0),
        )
        .unwrap()
    };
    let counts: Vec<i64> = entries.iter().map(|(seq, _)| shown(*seq)).collect();
    assert_eq!(counts, [50, 50, 12, 1, 50, 50]);
    let norte = entries.get(3).unwrap();
    let second = ids.get(1).unwrap();
    assert!(
        norte.1.contains(&format!("\"patrons\":[{second}]")),
        "{entries:?}"
    );
    let first_patron: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2
               AND l.kind = 'patrons.view_waiting_holds'",
            [AuditEntity::Patron.number(), *ids.first().unwrap()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(first_patron, 4);
}

#[test]
fn without_the_holds_permission_the_list_does_not_open() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let path = "/equipe/circulacao/aguardando";
    let browser = format!("{cir}Accept: text/html\r\n");
    let refused = request(address, "GET", path, &browser, "");
    assert_status(&refused, 403);
    assert!(
        body(&refused).contains("The account cir does not have the permission"),
        "{refused}"
    );
    assert!(!refused.contains("Leitor 01"), "{refused}");
    // The home still counts for those who circulate, without the link.
    let home = request(address, "GET", "/equipe", &cir, "");
    assert!(
        home.contains("<small class=\"pending-chip\">61 holds on the shelf</small>"),
        "{home}"
    );
    assert!(!home.contains(&format!("href=\"{path}\"")), "{home}");
    assert!(!request(address, "GET", "/equipe/modulo/circulacao", &cir, "").contains(path));
    // Nor does the hub page show the line: it follows the list's access, and with no other
    // work the section is absent, not empty (§22 item 19).
    let hub = request(address, "GET", "/equipe/modulo/circulacao", &cir, "");
    assert_status(&hub, 200);
    assert!(!hub.contains("waiting for pickup"), "{hub}");
    assert!(!hub.contains(">Pending</h2>"), "{hub}");
    drop(server);
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let logged: i64 = db
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.view_waiting_holds'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(logged, 0);
}
