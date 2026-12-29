// SPDX-License-Identifier: GPL-3.0-or-later
//! A person creating their own patron account through the running server
//! (docs/specs/opac/patron-account.md, items 35 to 40).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration helpers fail the test on error"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, Sender, channel};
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
            preferred_name: None,
            second_email: None,
            external_id: None,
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
    welcome(data.path());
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
    // One welcome, and nothing about the password chosen in the same step
    // (account-messages.md, item 3 and edge case 6).
    assert_eq!(told(data.path()).as_deref(), Some("WELCOME"));
}

/// Saves the library's choices, as Administration does.
fn choose(
    data: &Path,
    choices: &[(
        elzevir_app::circulation_settings::ChoiceKey,
        elzevir_app::circulation_settings::ChoiceValue,
    )],
) {
    use elzevir_app::circulation_settings::{Choice, CirculationSettingsCommand};
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let values = choices
        .iter()
        .map(|(key, value)| (Choice(*key), value.clone()))
        .collect();
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha { values }),
    );
    store.shutdown().unwrap();
}

/// The library's choices decide over the file, which only says where new patrons go; a
/// library that verifies the e-mail and cannot send it offers nothing (items 35 and 41).
#[test]
fn the_choices_open_and_close_registration_over_the_file() {
    use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue};
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let yes = ChoiceValue::Boolean(true);
    let no = ChoiceValue::Boolean(false);
    let named = "[opac]\nself_registration_category = \"Visitante\"\n";
    let on = "[opac]\nself_registration = true\nself_registration_category = \"Visitante\"\n";
    let offered = |file: &str| {
        std::fs::write(data.path().join("elzevir.toml"), file).unwrap();
        let (_server, address) = start(data.path());
        let form = request(address, "GET", "/conta/cadastro", "", "");
        let sign_in = request(address, "GET", "/conta/entrar", "", "");
        let on = form.starts_with("HTTP/1.0 200 ");
        assert_eq!(
            sign_in.contains("href=\"/conta/cadastro\""),
            on,
            "{sign_in}"
        );
        on
    };
    assert!(!offered(named), "off until the library turns it on");
    choose(data.path(), &[(ChoiceKey::SelfRegistration, yes.clone())]);
    assert!(offered(named));
    assert!(!offered(""), "no category to wait in");
    let mark = |waits: i64| {
        Connection::open(data.path().join("elzevir.db"))
            .unwrap()
            .execute(
                "UPDATE patron_categories SET registration_waits = ?1 WHERE name = 'Visitante'",
                [waits],
            )
            .unwrap()
    };
    assert_eq!(mark(1), 1);
    assert!(offered(""), "the category the library marked");
    mark(0);
    assert!(
        !offered("[opac]\nself_registration_category = \"Ninguem\"\n"),
        "a name that is no category, not turned on in the file, stops nothing"
    );
    choose(data.path(), &[(ChoiceKey::SelfRegistrationVerify, yes)]);
    assert!(!offered(named), "nobody enters unverified");
    choose(
        data.path(),
        &[
            (ChoiceKey::SelfRegistrationVerify, no.clone()),
            (ChoiceKey::SelfRegistration, no),
        ],
    );
    assert!(!offered(on), "the choice stands over the file");
}

/// The days a registration may wait are the library's choice, read by the daily run
/// (item 45); zero keeps everyone.
#[test]
fn who_waits_past_the_days_chosen_is_anonymized_by_the_daily_run() {
    use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue};
    let anonymized = |days: u32| {
        let data = tempfile::tempdir().unwrap();
        library(data.path());
        choose(
            data.path(),
            &[(
                ChoiceKey::SelfRegistrationWaitingDays,
                ChoiceValue::WholeNumber(days),
            )],
        );
        std::fs::write(
            data.path().join("elzevir.toml"),
            "[opac]\nself_registration_category = \"Visitante\"\n",
        )
        .unwrap();
        let connection = Connection::open(data.path().join("elzevir.db")).unwrap();
        let moved = connection
            .execute(
                "UPDATE patrons SET enrolled = '2020-01-01', category_id =
                   (SELECT id FROM patron_categories WHERE name = 'Visitante')",
                [],
            )
            .unwrap();
        assert_eq!(moved, 1);
        let (_server, _address) = start(data.path());
        for _ in 0..200 {
            if logged(data.path(), "patrons.retention_applied") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        connection
            .query_row(
                "SELECT count(*) FROM patrons WHERE anonymized_at IS NOT NULL",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
    };
    assert_eq!(anonymized(0), 0);
    assert_eq!(anonymized(30), 1);
}

/// The library renames categories on a screen, so a name of the file that no category has
/// closes the form and does not stop the server (patron-account.md, item 35).
#[test]
fn a_category_that_does_not_exist_closes_the_form_alone() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    configure(data.path(), "Ninguem");
    let (_server, address) = start(data.path());
    assert_status(&request(address, "GET", "/conta/cadastro", "", ""), 404);
    let sign_in = request(address, "GET", "/conta/entrar", "", "");
    assert_status(&sign_in, 200);
    assert!(!sign_in.contains("/conta/cadastro"), "{sign_in}");
}

/// Answers one SMTP conversation; each message it takes goes to `messages`.
fn converse(stream: TcpStream, messages: &Sender<String>) {
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    writer.write_all(b"220 fake\r\n").unwrap();
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let command = line.to_ascii_uppercase();
        let answer: &[u8] = if command.starts_with("DATA") {
            writer.write_all(b"354 go on\r\n").unwrap();
            let mut message = String::new();
            loop {
                let mut data = String::new();
                if reader.read_line(&mut data).unwrap_or(0) == 0 || data == ".\r\n" {
                    break;
                }
                message.push_str(&data);
            }
            drop(messages.send(message));
            b"250 queued\r\n"
        } else if command.starts_with("QUIT") {
            drop(writer.write_all(b"221 bye\r\n"));
            return;
        } else {
            b"250 ok\r\n"
        };
        if writer.write_all(answer).is_err() {
            return;
        }
        line.clear();
    }
}

/// A mail server on this machine: its port and the messages it takes.
fn mail_server() -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (sender, messages) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let sender = sender.clone();
            std::thread::spawn(move || converse(stream, &sender));
        }
    });
    (port, messages)
}

/// The key of the link in a mail, whatever its transfer encoding of plain text.
fn key_in(message: &str) -> String {
    let text = message.replace("=\r\n", "").replace("=3D", "=");
    let link = text
        .split_once("https://opac.example.org/conta/cadastro/confirmar?chave=")
        .unwrap()
        .1;
    link.chars().take_while(char::is_ascii_hexdigit).collect()
}

fn logged(data: &Path, event: &str) -> bool {
    std::fs::read_dir(data.join("logs"))
        .unwrap()
        .flatten()
        .any(|file| std::fs::read_to_string(file.path()).is_ok_and(|text| text.contains(event)))
}

fn configure_verify(data: &Path, mail_port: u16) {
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[opac]\nself_registration = true\nself_registration_category = \"Visitante\"\n\
             self_registration_verify = true\naddress = \"https://opac.example.org\"\n\
             [notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
             port = {mail_port}\nsecurity = \"none\"\n"
        ),
    )
    .unwrap();
}

/// Turns on the welcome, before the server starts (account-messages.md, item 1).
fn welcome(data: &Path) {
    let changed = Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute("UPDATE circulation_settings SET welcome_email = 1", [])
        .unwrap();
    assert_eq!(changed, 1);
}

/// The kinds of the notices queued, or nothing.
fn told(data: &Path) -> Option<String> {
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT group_concat(kind) FROM notices", [], |row| {
            row.get(0)
        })
        .unwrap()
}

fn patrons(data: &Path) -> i64 {
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM patrons", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn with_verification_the_account_waits_for_the_mailed_link() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (mail_port, mail) = mail_server();
    configure_verify(data.path(), mail_port);
    welcome(data.path());
    let (_server, address) = start(data.path());
    let form = request(address, "GET", "/conta/cadastro", "", "");
    let branch = first_branch(&form).to_owned();
    let good = ("leitura-segura", "leitura-segura");
    // The e-mail is required (item 41).
    let without = person(&branch, "Souza", good).replace("bia%40example.org", "");
    assert_status(&send(address, "/conta/cadastro", &without), 422);
    let sent = send(address, "/conta/cadastro", &person(&branch, "Souza", good));
    assert_status(&sent, 200);
    assert!(sent.contains("bia@example.org"), "{sent}");
    assert_eq!(patrons(data.path()), 1, "no patron before the link");
    let message = mail.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(message.contains("bia@example.org"), "{message}");
    let key = key_in(&message);
    assert_eq!(key.len(), 64, "{message}");

    // The link shows a button; the click creates the account (item 43).
    assert_status(
        &request(
            address,
            "GET",
            "/conta/cadastro/confirmar?chave=abc",
            "",
            "",
        ),
        410,
    );
    let path = format!("/conta/cadastro/confirmar?chave={key}");
    let button = request(address, "GET", &path, "", "");
    assert_status(&button, 200);
    assert_eq!(patrons(data.path()), 1, "opening the link creates nothing");
    assert_eq!(told(data.path()), None);
    let done = request(
        address,
        "POST",
        "/conta/cadastro/confirmar",
        &format!("{}{FORM}", cookie(&button)),
        &format!("csrf={}&chave={key}", csrf(&button)),
    );
    assert_status(&done, 200);
    assert!(done.contains("124"), "{done}");
    assert_eq!(told(data.path()).as_deref(), Some("WELCOME"));
    assert_status(
        &send(address, "/conta/entrar", "card=124&password=leitura-segura"),
        303,
    );
    assert_status(&request(address, "GET", &path, "", ""), 410);
}

/// While the library asks for its privacy policy to be accepted, the form has a required box,
/// and the answer becomes the patron's when the account is made, at once or by the mailed
/// link (privacy-policy-consent.md, item 8).
#[test]
fn a_new_patron_accepts_the_policy_of_a_library_that_asks() {
    for verified in [false, true] {
        let data = tempfile::tempdir().unwrap();
        library(data.path());
        let (mail_port, mail) = mail_server();
        if verified {
            configure_verify(data.path(), mail_port);
        } else {
            configure(data.path(), "Visitante");
        }
        let config = data.path().join("elzevir.toml");
        let mut text = std::fs::read_to_string(&config).unwrap();
        text.push_str("[privacy]\npolicy_url = \"https://example.org/privacy\"\n");
        std::fs::write(config, text).unwrap();
        let database = Connection::open(data.path().join("elzevir.db")).unwrap();
        database
            .execute(
                "UPDATE circulation_settings SET policy_consent = 'Permissive'",
                [],
            )
            .unwrap();
        let (_server, address) = start(data.path());
        let form = request(address, "GET", "/conta/cadastro", "", "");
        assert!(
            form.contains("name=\"politica\"")
                && form.contains("href=\"https://example.org/privacy\""),
            "{form}"
        );
        let good = ("leitura-segura", "leitura-segura");
        let bia = person(first_branch(&form), "Souza", good);
        let refused = send(address, "/conta/cadastro", &bia);
        assert_status(&refused, 422);
        assert!(
            refused.contains("you need to accept the library") && patrons(data.path()) == 1,
            "{refused}"
        );
        let sent = send(address, "/conta/cadastro", &format!("politica=1&{bia}"));
        assert_status(&sent, 200);
        if verified {
            let key = key_in(&mail.recv_timeout(Duration::from_secs(5)).unwrap());
            let path = format!("/conta/cadastro/confirmar?chave={key}");
            let button = request(address, "GET", &path, "", "");
            let done = request(
                address,
                "POST",
                "/conta/cadastro/confirmar",
                &format!("{}{FORM}", cookie(&button)),
                &format!("csrf={}&chave={key}", csrf(&button)),
            );
            assert_status(&done, 200);
        }
        let answer: (String, bool, String) = database
            .query_row(
                "SELECT p.cardnumber, a.accepted, a.policy_url
                 FROM patron_policy_answers a JOIN patrons p ON p.id = a.patron_id",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            answer,
            (
                "124".to_owned(),
                true,
                "https://example.org/privacy".to_owned()
            )
        );
    }
}

#[test]
fn a_verifying_mail_that_does_not_go_takes_the_request_back() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    configure_verify(data.path(), closed);
    let (_server, address) = start(data.path());
    let form = request(address, "GET", "/conta/cadastro", "", "");
    let branch = first_branch(&form).to_owned();
    let answer = send(
        address,
        "/conta/cadastro",
        &person(&branch, "Souza", ("leitura-segura", "leitura-segura")),
    );
    assert_status(&answer, 503);
    assert!(answer.contains("value=\"Souza\""), "the form comes back");
    let requests: i64 = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT count(*) FROM patron_registration_requests",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(requests, 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !logged(data.path(), "patrons.registration_mail_failed") {
        assert!(Instant::now() < deadline, "no log line");
        std::thread::sleep(Duration::from_millis(20));
    }
}
