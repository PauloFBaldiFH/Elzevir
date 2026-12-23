// SPDX-License-Identifier: GPL-3.0-or-later
//! A reader suggesting purchases on the OPAC through the running server
//! (docs/specs/acquisitions/suggestions.md, items 4 to 11).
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

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, InstanceChange, InstanceUpdate, WorkChange,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::staff::hash_password;
use elzevir_domain::catalog::InstanceId;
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

/// A branch, two categories ("Estudante" and "Visitante"), Ana (a student, card 000123)
/// and Bia (a visitor, card 000456), both with an OPAC password, and three fictional
/// records: 1 "A fictional novel", 2 "A fictional atlas" and 3 "A hidden almanac",
/// hidden from the OPAC.
fn library(data: &Path, config: &str) {
    std::fs::write(data.join("elzevir.toml"), config).unwrap();
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Biblioteca Central".to_owned(),
        }),
    ) else {
        panic!("no branch");
    };
    for (category_name, card, first_name) in [
        ("Estudante", "000123", "Ana"),
        ("Visitante", "000456", "Bia"),
    ] {
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: category_name.to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: card.to_owned(),
                surname: "Souza".to_owned(),
                first_name: Some(first_name.to_owned()),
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
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::SetPassword {
                patron,
                password_hash: Some(hash_password("leitura-segura").unwrap()),
            }),
        );
    }
    for title in ["A fictional novel", "A fictional atlas", "A hidden almanac"] {
        let record = new_record(vec![WorkChange::Title(title.into())], vec![]).unwrap();
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(record))),
        );
    }
    let hidden = InstanceId(3);
    let version = store.instance(hidden).unwrap().unwrap().version;
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance: hidden,
            row_version: version,
            changes: vec![InstanceChange::OpacHidden(true)],
        }))),
    );
    store.shutdown().unwrap();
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

/// Waits until the index answers `query` with a hit, since the server indexes after it
/// starts listening.
fn indexed(address: SocketAddr, query: &str) {
    let deadline = Instant::now() + Duration::from_mins(1);
    while !get(address, &format!("/search?q={query}"), "").contains("href=\"/record/") {
        assert!(Instant::now() < deadline, "{query} was never indexed");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The ids of the delete buttons of the reader's list, in the order shown.
fn deletable(list: &str) -> Vec<String> {
    list.split("action=\"/conta/sugestoes/")
        .skip(1)
        .filter_map(|rest| rest.split_once("/remover\"").map(|(id, _)| id.to_owned()))
        .collect()
}

const CONFIG: &str = "[suggestions]\nrequired = [\"publisher\"]\nhidden = [\"note\"]\n\
                      max_open = 2\nexcluded_categories = [\"Visitante\"]\n";

/// A suggestion from record 2, then a third one refused by `max_open`.
fn from_a_record_and_up_to_the_limit(address: SocketAddr, ana: &str, token: &str) {
    // From a record: the form comes filled and the duplicate check is skipped.
    let record = get(address, "/record/2", "");
    assert!(
        record.contains("href=\"/conta/sugestoes/nova?registro=2\""),
        "{record}"
    );
    let filled = get(address, "/conta/sugestoes/nova?registro=2", ana);
    assert!(filled.contains("value=\"A fictional atlas\""), "{filled}");
    assert_status(&get(address, "/conta/sugestoes/nova?registro=3", ana), 404);
    assert_status(
        &get(address, "/conta/sugestoes/nova?registro=abc", ana),
        404,
    );
    let from_record = post(
        address,
        "/conta/sugestoes/nova",
        ana,
        &format!("csrf={token}&title=A+fictional+atlas&publisher=Outra&registro=2"),
    );
    assert_eq!(location(&from_record), "/conta/sugestoes?aviso=enviada");

    // Two pending suggestions are the limit.
    let third = post(
        address,
        "/conta/sugestoes/nova",
        ana,
        &format!("csrf={token}&title=Third&publisher=Terceira&confirmar=1"),
    );
    assert_status(&third, 422);
    assert!(
        third.contains("number of open suggestions allowed (2)"),
        "{third}"
    );
}

#[test]
fn a_reader_suggests_is_warned_of_a_duplicate_and_deletes() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), CONFIG);
    let (_server, address) = start(data.path());
    assert_eq!(
        location(&get(address, "/conta/sugestoes", "")),
        "/conta/entrar"
    );
    let ana = reader(address, "000123");
    let account = get(address, "/conta", &ana);
    assert!(account.contains("href=\"/conta/sugestoes\""), "{account}");
    let list = get(address, "/conta/sugestoes", &ana);
    assert_status(&list, 200);
    assert!(list.contains("You have not suggested any title yet."));
    let form = get(address, "/conta/sugestoes/nova", &ana);
    assert_status(&form, 200);
    assert!(
        !form.contains("name=\"note\""),
        "the hidden field is left out"
    );
    let token = csrf(&form).to_owned();

    assert_status(
        &post(address, "/conta/sugestoes/nova", &ana, "csrf=x&title=Novel"),
        403,
    );
    let missing = post(
        address,
        "/conta/sugestoes/nova",
        &ana,
        &format!("csrf={token}&title=A+Fictional+Novel"),
    );
    assert_status(&missing, 422);
    assert!(missing.contains("Fill in the field"), "{missing}");
    assert!(
        missing.contains("value=\"A Fictional Novel\""),
        "the title stays"
    );

    // The catalog has the title: the reader is told, and may suggest it anyway.
    indexed(address, "fictional+novel");
    let body =
        format!("csrf={token}&title=A+Fictional+Novel&publisher=Editora+Ficticia&note=forged+note");
    let warned = post(address, "/conta/sugestoes/nova", &ana, &body);
    assert_status(&warned, 200);
    assert!(
        warned.contains("The library already has this title.") && warned.contains("/record/1"),
        "{warned}"
    );
    let sent = post(
        address,
        "/conta/sugestoes/nova",
        &ana,
        &format!("{body}&confirmar=1"),
    );
    assert_eq!(location(&sent), "/conta/sugestoes?aviso=enviada");

    from_a_record_and_up_to_the_limit(address, &ana, &token);

    let list = get(address, "/conta/sugestoes?aviso=enviada", &ana);
    assert!(list.contains("Your suggestion was sent."), "{list}");
    assert!(
        list.contains("A Fictional Novel") && list.contains("A fictional atlas"),
        "{list}"
    );
    assert!(
        !list.contains("forged note"),
        "a hidden field is never kept"
    );
    let ids = deletable(&list);
    assert_eq!(ids.len(), 2, "{list}");
    let token = csrf(&list).to_owned();
    let first = &ids[0];
    assert_status(
        &post(
            address,
            &format!("/conta/sugestoes/{first}/remover"),
            &ana,
            "csrf=x",
        ),
        403,
    );
    assert_status(
        &post(
            address,
            "/conta/sugestoes/999/remover",
            &ana,
            &format!("csrf={token}"),
        ),
        404,
    );
    let deleted = post(
        address,
        &format!("/conta/sugestoes/{first}/remover"),
        &ana,
        &format!("csrf={token}"),
    );
    assert_eq!(location(&deleted), "/conta/sugestoes?aviso=removida");
    let list = get(address, "/conta/sugestoes?aviso=removida", &ana);
    assert!(list.contains("Your suggestion was deleted."));
    assert_eq!(deletable(&list).len(), 1, "{list}");
}

#[test]
fn an_excluded_category_does_not_see_suggestions() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), CONFIG);
    let (_server, address) = start(data.path());
    let bia = reader(address, "000456");
    let account = get(address, "/conta", &bia);
    assert_status(&account, 200);
    assert!(!account.contains("href=\"/conta/sugestoes\""), "{account}");
    assert_status(&get(address, "/conta/sugestoes", &bia), 404);
    assert_status(&get(address, "/conta/sugestoes/nova", &bia), 404);
    assert_status(
        &post(address, "/conta/sugestoes/nova", &bia, "csrf=x&title=T"),
        404,
    );
}

#[test]
fn a_library_without_suggestions_offers_none() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), "[suggestions]\nenabled = false\n");
    let (_server, address) = start(data.path());
    let ana = reader(address, "000123");
    let account = get(address, "/conta", &ana);
    assert!(!account.contains("/conta/sugestoes"), "{account}");
    assert!(
        !account.contains("name=\"sugestao\""),
        "no suggestion message"
    );
    assert_status(&get(address, "/conta/sugestoes", &ana), 404);
    assert!(!get(address, "/record/1", &ana).contains("/conta/sugestoes/nova"));
}

#[test]
fn an_unknown_excluded_category_stops_the_server() {
    let data = tempfile::tempdir().unwrap();
    library(
        data.path(),
        "[suggestions]\nexcluded_categories = [\"Nobody\"]\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["serve", "--data-dir"])
        .arg(data.path())
        .args(["--listen", "127.0.0.1:0"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(said.contains("Nobody"), "{said}");
}

/// Suggestions, item 24: every reader starts with the suggestion message by e-mail and may
/// turn it off on the account page.
#[test]
fn the_reader_turns_the_suggestion_message_off() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), CONFIG);
    let (_server, address) = start(data.path());
    let ana = reader(address, "000123");
    let account = get(address, "/conta", &ana);
    assert!(
        account.contains("name=\"sugestao\" value=\"1\" checked"),
        "{account}"
    );
    let token = csrf(&account).to_owned();
    let saved = post(address, "/conta/avisos", &ana, &format!("csrf={token}"));
    assert_status(&saved, 303);
    let account = get(address, "/conta", &ana);
    assert!(
        account.contains("name=\"sugestao\" value=\"1\">"),
        "{account}"
    );
    let again = post(
        address,
        "/conta/avisos",
        &ana,
        &format!("csrf={token}&sugestao=1"),
    );
    assert_status(&again, 303);
    assert!(get(address, "/conta", &ana).contains("name=\"sugestao\" value=\"1\" checked"));
}
