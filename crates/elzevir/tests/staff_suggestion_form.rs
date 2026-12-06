// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff suggesting a purchase for a patron or the library, through the running
//! server (docs/specs/acquisitions/suggestions.md, item 12).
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

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::{Permission, hash_password};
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

/// A buyer (circulation and purchase suggestions) and a desk clerk (circulation only), a
/// branch, a category, Ana (card 000123, with an OPAC password) and one fictional record,
/// "A fictional novel". The reader may have one open suggestion. Returns Ana's id.
fn library(data: &Path) -> i64 {
    std::fs::write(data.join("elzevir.toml"), "[suggestions]\nmax_open = 1\n").unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        (
            "buyer",
            vec![Permission::Circulation, Permission::PurchaseSuggestions],
        ),
        ("desk", vec![Permission::Circulation]),
    ] {
        let mut granted = vec![Permission::StaffInterface];
        granted.extend(permissions);
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: granted.into_iter().collect(),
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
            surname: "Souza".to_owned(),
            first_name: Some("Ana".to_owned()),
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
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::SetPassword {
            patron: ana,
            password_hash: Some(hash_password("leitura-segura").unwrap()),
        }),
    );
    let record = new_record(vec![WorkChange::Title("A fictional novel".into())], vec![]).unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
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

fn get(address: SocketAddr, path: &str, cookie: &str) -> String {
    request(address, "GET", path, cookie, "")
}

/// Signs a reader in on the OPAC; the `Cookie:` line of the session.
fn reader(address: SocketAddr, card: &str) -> String {
    let page = get(address, "/conta/entrar", "");
    let signed = post(
        address,
        "/conta/entrar",
        &cookie(&page, "elzevir_patron_csrf"),
        &format!("csrf={}&card={card}&password=leitura-segura", csrf(&page)),
    );
    assert_status(&signed, 303);
    cookie(&signed, "elzevir_patron")
}

/// Signs a staff member in; the `Cookie:` line of the session.
fn staff(address: SocketAddr, login: &str) -> String {
    let page = get(address, "/equipe/login", "");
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

/// Waits until the index answers `query` with a hit, since the server indexes after it
/// starts listening.
fn indexed(address: SocketAddr, query: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !get(address, &format!("/search?q={query}"), "").contains("href=\"/record/") {
        assert!(Instant::now() < deadline, "{query} was never indexed");
        std::thread::sleep(Duration::from_millis(50));
    }
}

const FORM_PATH: &str = "/equipe/aquisicao/sugestoes/nova";

#[test]
fn the_staff_suggest_for_a_patron_and_for_the_library() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    let (_server, address) = start(data.path());
    let desk = staff(address, "desk");
    assert_status(&get(address, FORM_PATH, &desk), 403);
    let record = get(address, &format!("/equipe/leitores/{ana}"), &desk);
    assert!(!record.contains(FORM_PATH), "{record}");

    let buyer = staff(address, "buyer");
    let record = get(address, &format!("/equipe/leitores/{ana}"), &buyer);
    let link = format!("{FORM_PATH}?leitor={ana}");
    assert!(record.contains(&link), "{record}");
    let form = get(address, &link, &buyer);
    assert_status(&form, 200);
    assert!(
        form.contains("name=\"cartao\" value=\"000123\"") && form.contains("Souza, Ana"),
        "{form}"
    );
    assert!(
        form.contains("name=\"series\""),
        "the staff see every field"
    );
    assert_status(
        &get(address, &format!("{FORM_PATH}?leitor=999"), &buyer),
        404,
    );
    let token = csrf(&form).to_owned();

    assert_status(
        &post(address, FORM_PATH, &buyer, "csrf=x&cartao=000123&title=T"),
        403,
    );
    let unknown = post(
        address,
        FORM_PATH,
        &buyer,
        &format!("csrf={token}&cartao=999999&title=Other"),
    );
    assert_status(&unknown, 422);
    assert!(
        unknown.contains("No patron with this card number"),
        "{unknown}"
    );

    indexed(address, "fictional+novel");
    let body = format!("csrf={token}&cartao=000123&title=A+fictional+novel");
    let warned = post(address, FORM_PATH, &buyer, &body);
    assert_status(&warned, 200);
    assert!(
        warned.contains("The catalog already has this title.") && warned.contains("/record/1"),
        "{warned}"
    );
    let saved = post(address, FORM_PATH, &buyer, &format!("{body}&confirmar=1"));
    assert_eq!(location(&saved), format!("{FORM_PATH}?aviso=salva"));
    assert!(get(address, location(&saved), &buyer).contains("Suggestion saved."));
    let again = post(address, FORM_PATH, &buyer, &format!("{body}&confirmar=1"));
    assert_status(&again, 422);
    assert!(
        again.contains("You already made this suggestion."),
        "{again}"
    );

    // The reader's limit of one open suggestion is the OPAC's only.
    let second = post(
        address,
        FORM_PATH,
        &buyer,
        &format!("csrf={token}&cartao=000123&title=Another+title&confirmar=1"),
    );
    assert_eq!(location(&second), format!("{FORM_PATH}?aviso=salva"));
    let library_own = post(
        address,
        FORM_PATH,
        &buyer,
        &format!("csrf={token}&cartao=&title=For+the+library&confirmar=1"),
    );
    assert_eq!(location(&library_own), format!("{FORM_PATH}?aviso=salva"));

    let reader = reader(address, "000123");
    let list = get(address, "/conta/sugestoes", &reader);
    assert!(
        list.contains("A fictional novel") && list.contains("Another title"),
        "{list}"
    );
    assert!(!list.contains("For the library"), "{list}");
}
