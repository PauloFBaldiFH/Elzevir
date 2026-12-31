// SPDX-License-Identifier: GPL-3.0-or-later
//! Merging a duplicate record into the patron's record, through the running server
//! (docs/specs/circulation/patrons.md, items 32 to 36).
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
/// 12 months and Ana twice, with cards 000123 and 000200. Returns the first one's id.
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
fn the_desk_merges_a_duplicate_into_the_record() {
    let dir = tempfile::tempdir().unwrap();
    let ana = library(dir.path());
    // The category has no guarantors, so this one of the duplicate has nowhere to go.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO patron_guarantors (guarantee_id, name, relationship)
             VALUES (2, 'Bia Modelo', '')",
            [],
        )
        .unwrap();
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
    assert!(record.contains("formaction=\"/equipe/leitores/1/mesclar\""));
    let token = csrf(&record).to_owned();
    let path = format!("/equipe/leitores/{ana}/mesclar");
    // The record's one form posts the checkout box too; without the box nothing happens.
    let unticked = post(
        address,
        &cookie,
        &path,
        &format!("csrf={token}&barcode=&desk=1&merged_cardnumber=000200"),
    );
    assert_status(&unticked, 422);
    assert!(unticked.contains("Tick the box"), "{unticked}");
    let ticked = format!("csrf={token}&barcode=&desk=1&merged_cardnumber=000200&merge_confirm=1");
    let merged = post(address, &cookie, &path, &ticked);
    assert_status(&merged, 200);
    assert!(
        merged.contains("The record with card 000200 was merged into this one and deleted."),
        "{merged}"
    );
    assert!(
        merged.contains("these guarantors of the other record: Bia Modelo."),
        "{merged}"
    );
    // The number is now a former one of this record.
    let again = post(address, &cookie, &path, &ticked);
    assert_status(&again, 422);
    assert!(again.contains("This is the card number of this record."));
    let unknown = post(
        address,
        &cookie,
        &path,
        &format!("csrf={token}&desk=1&merged_cardnumber=999&merge_confirm=1"),
    );
    assert_status(&unknown, 422);
    assert!(unknown.contains("No patron has or had this card number."));
    // Without the patrons permission, or the token, nothing changes.
    let desk_only = sign_in(address, "cir");
    let page = request(
        address,
        "GET",
        &format!("/equipe/leitores/{ana}"),
        &desk_only,
        "",
    );
    assert!(!page.contains("/mesclar"));
    let other = format!(
        "csrf={}&desk=1&merged_cardnumber=000123&merge_confirm=1",
        csrf(&page)
    );
    assert_status(&post(address, &desk_only, &path, &other), 403);
    assert_status(
        &post(
            address,
            &cookie,
            &path,
            "csrf=x&desk=1&merged_cardnumber=000123&merge_confirm=1",
        ),
        403,
    );
    drop(server);
    let store = open(dir.path());
    assert!(store.patron(PatronId(ana)).unwrap().is_some());
    assert_eq!(store.patron(PatronId(ana + 1)).unwrap(), None);
}

#[test]
fn registering_patrons_does_not_merge_anonymize_or_export_them() {
    // staff-profiles.md, item 43b.
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let store = open(data.path());
    submit(
        &store,
        WriteCommand::Staff(StaffCommand::Create {
            login: "registro".to_owned(),
            password_hash: hash_password("synthetic-password").unwrap(),
            permissions: [
                Permission::StaffInterface,
                Permission::OperateDesk,
                Permission::SeePatrons,
                Permission::EditPatrons,
            ]
            .into(),
        }),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let record = format!("/equipe/leitores/{ana}");
    let form = format!("{record}/editar");
    let actions = [
        (&record, "mesclar"),
        (&form, "anonimizar"),
        (&form, "exportar"),
    ];
    let whole = sign_in(address, "mesa");
    let narrow = sign_in(address, "registro");
    for (page, action) in actions {
        let target = format!("{record}/{action}\"");
        let shown = request(address, "GET", page, &whole, "");
        assert!(shown.contains(&target), "{action}: {shown}");
        let hidden = request(address, "GET", page, &narrow, "");
        assert_status(&hidden, 200);
        assert!(!hidden.contains(&target), "{action}: {hidden}");
        // A form made by hand is refused, whatever it carries.
        let body = format!(
            "csrf={}&merged_cardnumber=000200&merge_confirm=1&confirm=1",
            csrf(&hidden)
        );
        let refused = post(address, &narrow, &format!("{record}/{action}"), &body);
        assert_status(&refused, 403);
    }
    drop(server);
    // Neither record changed.
    let after = open(data.path());
    for (id, cardnumber) in [(ana, "000123"), (ana + 1, "000200")] {
        let patron = after.patron(PatronId(id)).unwrap().unwrap();
        assert_eq!(patron.fields.cardnumber, cardnumber);
        assert_eq!(patron.fields.surname, "Silva");
    }
}
