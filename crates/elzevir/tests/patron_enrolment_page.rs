// SPDX-License-Identifier: GPL-3.0-or-later
//! Renewing the enrolment and replacing the card on the patron's record, through the running
//! server (docs/specs/circulation/patrons.md, items 27 to 31).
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

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_domain::patron::{Enrolment, PatronId};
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

fn open(data: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A desk account with both permissions, one with circulation only, a branch, a category of
/// 12 months and Ana, whose enrolment ended on 31 January 2026. Returns Ana's id.
fn library(data: &Path) -> i64 {
    let store = open(data);
    for (login, permissions) in [
        (
            "mesa",
            vec![Permission::OperateDesk, Permission::EditPatrons],
        ),
        ("cir", vec![Permission::OperateDesk]),
    ] {
        let mut set: std::collections::BTreeSet<Permission> = permissions.into_iter().collect();
        set.insert(Permission::StaffInterface);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out(set),
            }),
        );
    }
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    for cardnumber in ["000123", "000200"] {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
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
                branch,
                category,
                enrolled: date(2025, 1, 31),
                expires: Some(date(2026, 1, 31)),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        );
    }
    store.shutdown().unwrap();
    1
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
    assert_status(&signed, 303);
    format!("Cookie: {}\r\n", session_cookie(&signed, "elzevir_session"))
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn post(address: SocketAddr, cookie: &str, path: &str, body: &str) -> String {
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, body)
}

#[test]
fn the_desk_renews_the_enrolment_and_replaces_the_card_on_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let ana = library(dir.path());
    let (server, address) = start(dir.path());
    let cookie = sign_in(address, "mesa");
    let record = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}"),
        &cookie,
        "",
    );
    assert_status(&record, 200);
    // The situation says it, with the renewal as its action (patrons.md, item 45).
    assert!(record.contains("enrolment ended on"), "{record}");
    assert!(
        record.contains(
            "form=\"patron-situation-actions\" formaction=\"/equipe/leitores/1/matricula\""
        )
    );
    let token = csrf(&record).to_owned();
    // The record's one form posts the checkout box too.
    let body = format!("csrf={token}&barcode=&desk=1&new_cardnumber=");
    let renewed = post(
        address,
        &cookie,
        &format!("/equipe/leitores/{ana}/matricula"),
        &body,
    );
    assert_status(&renewed, 200);
    let today = jiff::Zoned::now().date();
    let until = today.checked_add(jiff::Span::new().months(12)).unwrap();
    assert!(
        renewed.contains(&format!(
            "Enrolment renewed until {}",
            until.strftime("%m/%d/%Y")
        )) || renewed.contains(&format!(
            "Enrolment renewed until {}",
            until.strftime("%Y-%m-%d")
        )),
        "{renewed}"
    );
    assert!(!renewed.contains("enrolment ended on"));
    // An empty field takes the next number; a number in use is refused on the record.
    let replaced = post(
        address,
        &cookie,
        &format!("/equipe/leitores/{ana}/carteirinha"),
        &body,
    );
    assert_status(&replaced, 200);
    assert!(replaced.contains("New card number: 201."), "{replaced}");
    let held_body = format!("csrf={token}&desk=1&new_cardnumber=000200");
    let refused = post(
        address,
        &cookie,
        &format!("/equipe/leitores/{ana}/carteirinha"),
        &held_body,
    );
    assert_status(&refused, 422);
    assert!(refused.contains("Another patron already has this card number."));
    // Without the patrons permission, or the token, nothing changes.
    let desk_only = sign_in(address, "cir");
    let page = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}"),
        &desk_only,
        "",
    );
    assert!(!page.contains("/matricula"));
    let other = format!("csrf={}&desk=1", csrf(&page));
    assert_status(
        &post(
            address,
            &desk_only,
            &format!("/equipe/leitores/{ana}/matricula"),
            &other,
        ),
        403,
    );
    assert_status(
        &post(
            address,
            &cookie,
            &format!("/equipe/leitores/{ana}/carteirinha"),
            "csrf=x&desk=1",
        ),
        403,
    );
    drop(server);
    let store = open(dir.path());
    let patron = store.patron(PatronId(ana)).unwrap().unwrap();
    assert_eq!(patron.fields.cardnumber, "201");
    assert_eq!(patron.fields.expires, Some(until));
}

/// The record's three zones in order, the expired enrolment as a line of the situation with
/// its "Why?", the renewal offered only to who manages patrons, and `Enter` in the barcode
/// box still lending (docs/specs/circulation/patrons.md, items 45 and 46).
#[test]
fn the_record_reads_in_three_zones_with_the_situation_first() {
    let dir = tempfile::tempdir().unwrap();
    let ana = library(dir.path());
    let (server, address) = start(dir.path());
    let page = |login: &str| {
        let cookie = sign_in(address, login);
        let record = request(
            address,
            "GET",
            &format!("/equipe/leitores/{ana}"),
            &cookie,
            "",
        );
        assert_status(&record, 200);
        (cookie, record)
    };
    let (cookie, record) = page("mesa");
    let at = |needle: &str| {
        record
            .find(needle)
            .unwrap_or_else(|| panic!("{needle}: {record}"))
    };
    assert!(at("patron-zone-who") < at("patron-situation"));
    assert!(at("patron-situation") < at("patron-zone-operate"));
    assert!(at("patron-zone-operate") < at("checkout-barcode"));
    assert!(at("checkout-barcode") < at("patron-zone-all"));
    // The rare and irreversible actions come after the data columns.
    assert!(at("patron-columns") < at("/mesclar"));
    assert!(record.contains("Stops checkouts"), "{record}");
    assert!(record.contains("enrolment ended on 2026-01-31"), "{record}");
    assert!(record.contains("<summary>Why?</summary>"));
    assert!(record.contains("Next: renew the enrolment"));
    // The first button of the record's form that has no form of its own is "Check out", so
    // `Enter` in the barcode box lends.
    let (_, wall) = record.split_once("class=\"wall\"").unwrap();
    let first = wall
        .split("<button type=\"submit\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('>').map(|(attributes, _)| attributes))
        .find(|button| !button.contains(" form=\""))
        .unwrap();
    assert!(first.contains("value=\"lend\""), "{first}");
    // Circulation alone: the line stays, without the renewal.
    let (_, desk) = page("cir");
    assert!(desk.contains("enrolment ended on"), "{desk}");
    assert!(!desk.contains("/matricula"), "{desk}");
    // Renewed, the patron is in good standing.
    let token = csrf(&record).to_owned();
    let renewed = post(
        address,
        &cookie,
        &format!("/equipe/leitores/{ana}/matricula"),
        &format!("csrf={token}&desk=1"),
    );
    assert_status(&renewed, 200);
    assert!(
        renewed.contains("In good standing: nothing stops lending"),
        "{renewed}"
    );
    drop(server);
}

/// The sections of the third zone: only those with something to show or do, each at its own
/// address, and an action answers with its own section open (interface §24.2, item 8).
#[test]
fn a_section_of_the_record_opens_by_its_address_and_after_its_action() {
    let dir = tempfile::tempdir().unwrap();
    let ana = library(dir.path());
    let (server, address) = start(dir.path());
    // This browser keeps the record in the compact view.
    let cookie = sign_in(address, "mesa").replace("\r\n", "; elzevir_zoom_patron=compact\r\n");
    let get = |query: &str| {
        let record = request(
            address,
            "GET",
            &format!("/equipe/leitores/{ana}{query}"),
            &cookie,
            "",
        );
        assert_status(&record, 200);
        record
    };
    // The section open, which the strip marks and the only panel without `hidden` shows.
    let open = |record: &str| {
        let (before, _) = record.split_once("\" aria-current=\"true\">").unwrap();
        let marked = before
            .rsplit_once("data-section-to=\"")
            .unwrap()
            .1
            .to_owned();
        let shown: Vec<&str> = record
            .split("<div class=\"patron-panel z-full\" data-section=\"")
            .skip(1)
            .filter_map(|panel| panel.split_once('>'))
            .filter_map(|(tag, _)| tag.strip_suffix('"'))
            .collect();
        assert_eq!(shown, [marked.as_str()], "{record}");
        marked
    };

    let record = get("");
    assert_eq!(open(&record), "cadastro");
    assert!(record.contains("data-zoom=\"compact\""), "{record}");
    // No alerts or routing lists: their section is not there, empty. The account is, even
    // with no debts, because a charge or a credit is posted from it (account.md, W2-11).
    assert!(!record.contains("data-section=\"avisos\""), "{record}");
    assert!(!record.contains("?secao=avisos\""), "{record}");
    assert_eq!(open(&get("?secao=conta")), "conta");
    // A section asked for opens in the full view, the only one that shows it.
    let history = get("?secao=historico");
    assert_eq!(open(&history), "historico");
    assert!(history.contains("data-zoom=\"full\""), "{history}");
    assert!(history.contains("did not agree to keep a reading history"));
    // One the record lacks, or no section at all, leaves the record as it opens alone.
    for other in ["?secao=avisos", "?secao=outra", "?secao="] {
        let record = get(other);
        assert_eq!(open(&record), "cadastro");
        assert!(record.contains("data-zoom=\"compact\""), "{record}");
    }

    // The holds form answers with the holds open, its refusal at the top.
    let token = csrf(&history).to_owned();
    let refused = post(
        address,
        &cookie,
        &format!("/equipe/leitores/{ana}/reservas"),
        &format!("csrf={token}&desk=1&op=place&barcode=unknown&level=record&pickup=1"),
    );
    assert_status(&refused, 422);
    assert_eq!(open(&refused), "reservas");
    drop(server);
}
