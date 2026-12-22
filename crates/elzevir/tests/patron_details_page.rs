// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking on the OPAC to change their details and the staff answering, through
//! the running server (docs/specs/opac/patron-account.md, items 47 to 53).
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

/// Two staff accounts (patrons, circulation only), a branch, a category and Ana, who has an
/// OPAC password. Returns Ana's id.
fn library(data: &Path, config: &str) -> i64 {
    std::fs::write(data.join("elzevir.toml"), config).unwrap();
    let store = open(data);
    for (login, permission) in [
        ("lei", Permission::EditPatrons),
        ("cir", Permission::OperateDesk),
    ] {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                // The patrons account holds every part of the patrons permission, as the
                // split gave it (staff-profiles.md, item 43b).
                permissions: if permission == Permission::EditPatrons {
                    with_split_out([Permission::StaffInterface, permission].into())
                } else {
                    [Permission::StaffInterface, permission].into()
                },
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
            email: Some("ana@example.org".to_owned()),
            phone: Some("44 3555-0000".to_owned()),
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
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: ana,
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    );
    store.shutdown().unwrap();
    ana.0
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

fn cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    let pair = line.split_once(": ").unwrap().1.split_once(';').unwrap().0;
    format!("Cookie: {pair}\r\n")
}

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("location").then_some(value)
        })
        .unwrap()
}

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

fn post(address: SocketAddr, path: &str, cookie: &str, body: &str) -> String {
    request(address, "POST", path, &format!("{cookie}{FORM}"), body)
}

/// Signs a staff member in; the `Cookie:` line of the session.
fn staff(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let signed = post(
        address,
        "/equipe/login",
        &cookie(&page, "elzevir_login_csrf"),
        &format!(
            "login={login}&password=synthetic-password&csrf={}",
            csrf(&page)
        ),
    );
    assert_status(&signed, 303);
    cookie(&signed, "elzevir_session")
}

/// Signs Ana in on the OPAC; the `Cookie:` line of the session.
fn patron(address: SocketAddr) -> String {
    let page = request(address, "GET", "/conta/entrar", "", "");
    let signed = post(
        address,
        "/conta/entrar",
        &cookie(&page, "elzevir_patron_csrf"),
        &format!("csrf={}&card=000123&password=leitura-segura", csrf(&page)),
    );
    assert_status(&signed, 303);
    cookie(&signed, "elzevir_patron")
}

/// The form with every field as on the record, except the ones given.
fn details(token: &str, changed: &[(&str, &str)]) -> String {
    let mut fields = vec![
        ("surname", "Silva"),
        ("first_name", "Ana"),
        ("date_of_birth", ""),
        ("email", "ana%40example.org"),
        ("phone", "44+3555-0000"),
        ("address", ""),
    ];
    for (name, value) in changed {
        fields.retain(|(field, _)| field != name);
        fields.push((name, value));
    }
    let typed: Vec<String> = fields
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    format!("csrf={token}&{}", typed.join("&"))
}

/// The Patrons hub page counts the request, with no name, for those who review it only
/// (interface §22 items 14 and 19).
fn assert_hub_counts_one_request(address: SocketAddr, lei: &str, cir: &str) {
    let hub = request(address, "GET", "/equipe/modulo/leitores", lei, "");
    assert!(
        hub.contains("<a href=\"/equipe/leitores/alteracoes\">1 request to change details</a>"),
        "{hub}"
    );
    // The header's search hint has a "Silva" of its own: look at the page's body.
    let main = hub.split_once("<main").unwrap().1;
    assert!(
        !main.contains("Silva") && !main.contains("ana@example.org"),
        "{main}"
    );
    let other = request(address, "GET", "/equipe/modulo/leitores", cir, "");
    assert!(!other.contains("request to change details"), "{other}");
}

#[test]
fn a_patron_asks_and_the_staff_approve() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path(), "");
    let (_server, address) = start(data.path());
    assert_eq!(
        location(&request(address, "GET", "/conta/dados", "", "")),
        "/conta/entrar"
    );
    let patron = patron(address);
    let account = request(address, "GET", "/conta", &patron, "");
    assert!(account.contains("href=\"/conta/dados\""), "{account}");
    let page = request(address, "GET", "/conta/dados", &patron, "");
    assert_status(&page, 200);
    assert!(page.contains("value=\"ana@example.org\""), "{page}");
    let token = csrf(&page).to_owned();

    assert_status(&post(address, "/conta/dados", &patron, "csrf=x"), 403);
    let same = post(address, "/conta/dados", &patron, &details(&token, &[]));
    assert_eq!(location(&same), "/conta/dados?aviso=igual");
    let bad = post(
        address,
        "/conta/dados",
        &patron,
        &details(&token, &[("email", "ana-at-home")]),
    );
    assert_status(&bad, 422);
    assert!(
        bad.contains("value=\"ana-at-home\""),
        "the text typed stays"
    );
    let sent = post(
        address,
        "/conta/dados",
        &patron,
        &details(&token, &[("address", "Rua+Nova%2C+1"), ("phone", "")]),
    );
    assert_eq!(location(&sent), "/conta/dados?aviso=enviado");
    let page = request(address, "GET", "/conta/dados?aviso=enviado", &patron, "");
    assert!(
        page.contains("These changes wait for the library:"),
        "{page}"
    );
    assert!(page.contains("Rua Nova, 1") && page.contains("(cleared)"));

    // The staff see the request and approve it.
    let cir = staff(address, "cir");
    assert_status(
        &request(address, "GET", "/equipe/leitores/alteracoes", &cir, ""),
        403,
    );
    let lei = staff(address, "lei");
    let patrons = request(address, "GET", "/equipe/leitores", &lei, "");
    assert!(
        patrons.contains("One patron asked to change their details."),
        "{patrons}"
    );
    let list = request(address, "GET", "/equipe/leitores/alteracoes", &lei, "");
    assert_status(&list, 200);
    assert!(
        list.contains("Ana Silva") && list.contains("44 3555-0000"),
        "{list}"
    );
    assert_hub_counts_one_request(address, &lei, &cir);
    let answer = format!("/equipe/leitores/{ana}/alteracoes");
    let token = csrf(&list).to_owned();
    assert_status(&post(address, &answer, &lei, "csrf=x&acao=aprovar"), 403);
    let approved = post(
        address,
        &answer,
        &lei,
        &format!("csrf={token}&acao=aprovar"),
    );
    assert_eq!(
        location(&approved),
        "/equipe/leitores/alteracoes?feito=aprovado"
    );
    let again = post(
        address,
        &answer,
        &lei,
        &format!("csrf={token}&acao=aprovar"),
    );
    assert_status(&again, 422);
    assert!(
        again.contains("This patron has no request waiting."),
        "{again}"
    );
    // With the request answered, the line goes: a zero is not shown.
    let hub = request(address, "GET", "/equipe/modulo/leitores", &lei, "");
    assert!(!hub.contains("request to change details"), "{hub}");

    let store = open(data.path());
    let fields = store.patron(PatronId(ana)).unwrap().unwrap().fields;
    assert_eq!(fields.address.as_deref(), Some("Rua Nova, 1"));
    assert_eq!(fields.phone, None);
    assert_eq!(fields.email.as_deref(), Some("ana@example.org"));
}

#[test]
fn the_staff_deny_and_the_library_may_approve_at_once() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path(), "");
    let (server, address) = start(data.path());
    let patron_cookie = patron(address);
    let token = csrf(&request(address, "GET", "/conta/dados", &patron_cookie, "")).to_owned();
    post(
        address,
        "/conta/dados",
        &patron_cookie,
        &details(&token, &[("first_name", "Aninha")]),
    );
    let lei = staff(address, "lei");
    let list = request(address, "GET", "/equipe/leitores/alteracoes", &lei, "");
    let denied = post(
        address,
        &format!("/equipe/leitores/{ana}/alteracoes"),
        &lei,
        &format!("csrf={}&acao=recusar", csrf(&list)),
    );
    assert_eq!(
        location(&denied),
        "/equipe/leitores/alteracoes?feito=recusado"
    );
    let list = request(address, "GET", "/equipe/leitores/alteracoes", &lei, "");
    assert!(
        list.contains("No patron asked to change their details."),
        "{list}"
    );
    drop(server);

    std::fs::write(
        data.path().join("elzevir.toml"),
        "[opac]\napprove_details = true\n",
    )
    .unwrap();
    let (server, address) = start(data.path());
    let patron_cookie = patron(address);
    let token = csrf(&request(address, "GET", "/conta/dados", &patron_cookie, "")).to_owned();
    let saved = post(
        address,
        "/conta/dados",
        &patron_cookie,
        &details(&token, &[("first_name", "Aninha")]),
    );
    assert_eq!(location(&saved), "/conta/dados?aviso=salvo");
    drop(server);
    let store = open(data.path());
    let fields = store.patron(PatronId(ana)).unwrap().unwrap().fields;
    assert_eq!(fields.first_name.as_deref(), Some("Aninha"));
}

#[test]
fn the_library_may_turn_it_off() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "[opac]\npatron_details = false\n");
    let (_server, address) = start(data.path());
    let patron = patron(address);
    assert!(!request(address, "GET", "/conta", &patron, "").contains("/conta/dados"));
    assert_status(&request(address, "GET", "/conta/dados", &patron, ""), 404);
}
