// SPDX-License-Identifier: GPL-3.0-or-later
//! A person creating their own patron account through the running server
//! (docs/specs/opac/patron-account.md, items 35 to 40).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::patron::Enrolment;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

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
    let deadline = Instant::now() + Duration::from_secs(10);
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

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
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

/// Two branches, the categories `Adulto` and `Visitante`, and Ana, card 000123.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut branches = Vec::new();
    for name in ["Central", "Bairro"] {
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        branches.push(branch);
    }
    let mut categories = Vec::new();
    for name in ["Adulto", "Visitante"] {
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: name.to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        categories.push(category);
    }
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Silva".to_owned(),
            first_name: Some("Ana".to_owned()),
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: *branches.first().unwrap(),
            category: *categories.first().unwrap(),
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    );
    store.shutdown().unwrap();
}

fn configure(data: &Path, category: &str) {
    std::fs::write(
        data.join("elzevir.toml"),
        format!("[opac]\nself_registration = true\nself_registration_category = \"{category}\"\n"),
    )
    .unwrap();
}

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

fn csrf(page: &str) -> &str {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn cookie(response: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with("set-cookie: elzevir_patron_csrf=")
        })
        .unwrap();
    let value = line.split_once(": ").unwrap().1.split_once(';').unwrap().0;
    format!("Cookie: {value}\r\n")
}

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// Sends the form of `path` with `fields` after its token.
fn send(address: SocketAddr, path: &str, fields: &str) -> String {
    let page = request(address, "GET", path, "", "");
    assert_status(&page, 200);
    request(
        address,
        "POST",
        path,
        &format!("{}{FORM}", cookie(&page)),
        &format!("csrf={}&{fields}", csrf(&page)),
    )
}

/// The first `<option>` value of the branch list.
fn first_branch(page: &str) -> &str {
    page.split_once("<option value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
}

fn person(branch: &str, surname: &str, passwords: (&str, &str)) -> String {
    format!(
        "surname={surname}&first_name=Bia&date_of_birth=2001-02-03&email=bia%40example.org\
         &phone=&address=&branch={branch}&senha={}&repetir={}&site=",
        passwords.0, passwords.1
    )
}

#[test]
fn off_by_default_there_is_no_link_and_no_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let sign_in = request(address, "GET", "/conta/entrar", "", "");
    assert!(!sign_in.contains("/conta/cadastro"), "{sign_in}");
    assert_status(&request(address, "GET", "/conta/cadastro", "", ""), 404);
}

#[test]
fn a_person_creates_an_account_and_signs_in_with_the_card_number() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    configure(data.path(), "Visitante");
    let (_server, address) = start(data.path());
    let sign_in = request(address, "GET", "/conta/entrar", "", "");
    assert!(sign_in.contains("href=\"/conta/cadastro\""), "{sign_in}");
    let form = request(address, "GET", "/conta/cadastro", "", "");
    assert!(form.contains(">Bairro</option>") && form.contains(">Central</option>"));
    let branch = first_branch(&form).to_owned();
    let good = ("leitura-segura", "leitura-segura");

    // Refusals save nothing (items 36 and 37).
    let page = request(address, "GET", "/conta/cadastro", "", "");
    let forged = request(
        address,
        "POST",
        "/conta/cadastro",
        &format!("{}{FORM}", cookie(&page)),
        &format!("csrf=wrong&{}", person(&branch, "Souza", good)),
    );
    assert_status(&forged, 403);
    let robot = send(
        address,
        "/conta/cadastro",
        &format!("{}x", person(&branch, "Souza", good)),
    );
    assert_status(&robot, 400);
    let mismatch = send(
        address,
        "/conta/cadastro",
        &person(&branch, "Souza", ("leitura-segura", "leitura-outra")),
    );
    assert_status(&mismatch, 422);
    assert!(mismatch.contains("value=\"Souza\""), "values kept");
    assert!(
        !mismatch.contains("leitura-segura"),
        "passwords not shown again"
    );
    assert_status(
        &send(
            address,
            "/conta/cadastro",
            &person(&branch, "Souza", ("curta", "curta")),
        ),
        422,
    );
    assert_status(
        &send(address, "/conta/cadastro", &person("99999", "Souza", good)),
        422,
    );
    assert_status(
        &send(address, "/conta/cadastro", &person(&branch, "", good)),
        422,
    );
    let count = |sql: &str| -> i64 {
        Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(count("SELECT count(*) FROM patrons"), 1);

    // The new patron waits in `Visitante` with the next card number (items 38 and 39).
    let done = send(address, "/conta/cadastro", &person(&branch, "Souza", good));
    assert_status(&done, 200);
    assert!(done.contains("124"), "{done}");
    assert_eq!(
        count(
            "SELECT count(*) FROM patrons p JOIN patron_categories c ON c.id = p.category_id
             WHERE p.cardnumber = '124' AND c.name = 'Visitante'"
        ),
        1
    );
    let signed = send(address, "/conta/entrar", "card=124&password=leitura-segura");
    assert_status(&signed, 303);
    // The same name and date of birth again is a possible duplicate.
    assert_status(
        &send(address, "/conta/cadastro", &person(&branch, "SOUZA", good)),
        409,
    );
    assert_eq!(count("SELECT count(*) FROM patrons"), 2);
}

#[test]
fn a_category_that_does_not_exist_stops_the_server() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    configure(data.path(), "Ninguem");
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["serve", "--data-dir"])
        .arg(data.path())
        .args(["--listen", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("self_registration_category"), "{text}");
}
