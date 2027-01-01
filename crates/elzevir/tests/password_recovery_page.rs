// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron choosing a new password from a link sent by e-mail, through the running server
//! and a mail server on this machine (docs/specs/opac/patron-account.md, items 28 to 34).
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
use elzevir_app::staff::hash_password;
use elzevir_domain::patron::{Cpf, Enrolment};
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

/// A branch, a category, Ana (card 000123, her own address) and two patrons who share one.
fn library(data: &Path) {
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
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    for (cardnumber, email) in [
        ("000123", "ana@example.org"),
        ("000124", "familia@example.org"),
        ("000125", "familia@example.org"),
    ] {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: (cardnumber == "000123").then(|| Cpf::parse("529.982.247-25").unwrap()),
                date_of_birth: None,
                email: Some(email.to_owned()),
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
        );
    }
    store.shutdown().unwrap();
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

fn configure(data: &Path, mail_port: u16) {
    configure_with(data, mail_port, "password_reset = true\n");
}

/// The address and the mail server, with what else `[opac]` says.
fn configure_with(data: &Path, mail_port: u16, more: &str) {
    std::fs::write(
        data.join("elzevir.toml"),
        format!(
            "[opac]\n{more}address = \"https://opac.example.org/\"\n\
             [notices.email]\nfrom = \"biblioteca@example.org\"\nhost = \"127.0.0.1\"\n\
             port = {mail_port}\nsecurity = \"none\"\n"
        ),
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

fn cookie(response: &str, name: &str) -> String {
    let line = response
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with(&format!("set-cookie: {name}="))
        })
        .unwrap();
    let value = line.split_once(": ").unwrap().1.split_once(';').unwrap().0;
    format!("Cookie: {value}\r\n")
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";

/// The form's `Cookie:` line and token.
fn form(address: SocketAddr, path: &str) -> (String, String) {
    let page = request(address, "GET", path, "", "");
    assert_status(&page, 200);
    (cookie(&page, "elzevir_patron_csrf"), csrf(&page).to_owned())
}

/// Asks for a link for `who`, from a fresh form.
fn ask(address: SocketAddr, who: &str) -> String {
    let (cookie, token) = form(address, "/conta/senha");
    let answer = request(
        address,
        "POST",
        "/conta/senha",
        &format!("{cookie}{FORM}"),
        &format!("csrf={token}&who={who}"),
    );
    assert_status(&answer, 200);
    answer
}

/// The key of the link in a mail, whatever its transfer encoding of plain text.
fn key_in(message: &str) -> String {
    let text = message.replace("=\r\n", "").replace("=3D", "=");
    let link = text
        .split_once("https://opac.example.org/conta/senha/nova?chave=")
        .unwrap()
        .1;
    link.chars().take_while(char::is_ascii_hexdigit).collect()
}

fn count(data: &Path, query: &str) -> i64 {
    Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(query, [], |row| row.get(0))
        .unwrap()
}

fn choose(address: SocketAddr, key: &str, password: &str, again: &str) -> String {
    let (cookie, token) = form(address, &format!("/conta/senha/nova?chave={key}"));
    request(
        address,
        "POST",
        "/conta/senha/nova",
        &format!("{cookie}{FORM}"),
        &format!("csrf={token}&chave={key}&senha={password}&repetir={again}"),
    )
}

#[test]
fn off_by_default_there_is_no_link_and_no_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let sign_in = request(address, "GET", "/conta/entrar", "", "");
    assert!(!sign_in.contains("href=\"/conta/senha\""), "{sign_in}");
    for path in ["/conta/senha", "/conta/senha/nova?chave=abc"] {
        assert_status(&request(address, "GET", path, "", ""), 404);
    }
}

/// The library's choice decides over the file, once the server has the address and the mail
/// server (item 28).
#[test]
fn the_choice_turns_recovery_on_and_off_over_the_file() {
    use elzevir_app::circulation_settings::{
        Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    };
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (mail_port, _mail) = mail_server();
    let offered = |more: &str, chosen: Option<bool>| {
        configure_with(data.path(), mail_port, more);
        if let Some(on) = chosen {
            let store = ElzevirStore::open(
                &data.path().join("elzevir.db"),
                &StoreConfig::default(),
                ElzevirHandler,
            )
            .unwrap();
            let values = vec![(Choice(ChoiceKey::PasswordReset), ChoiceValue::Boolean(on))];
            submit(
                &store,
                WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
                    values,
                }),
            );
            store.shutdown().unwrap();
        }
        let (_server, address) = start(data.path());
        let page = request(address, "GET", "/conta/senha", "", "");
        let sign_in = request(address, "GET", "/conta/entrar", "", "");
        let on = page.starts_with("HTTP/1.0 200 ");
        assert_eq!(sign_in.contains("href=\"/conta/senha\""), on, "{sign_in}");
        on
    };
    assert!(!offered("", None));
    assert!(offered("", Some(true)));
    assert!(!offered("password_reset = true\n", Some(false)));
}

/// Twenty patrons ask for a link and the mail server takes each connection and says nothing.
#[test]
fn a_mail_server_that_says_nothing_delays_neither_the_pages_nor_the_end() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE more(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM more WHERE n < 20)
             INSERT INTO patrons (cardnumber, surname, email, branch_id, category_id, enrolled,
                                  expires)
             SELECT '0009' || (10 + n), 'Silva', 'leitor' || n || '@example.org', branch_id,
                    category_id, enrolled, expires
             FROM more, (SELECT * FROM patrons WHERE cardnumber = '000123');",
        )
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    configure(data.path(), listener.local_addr().unwrap().port());
    #[cfg_attr(not(unix), expect(unused_mut, reason = "only stopped by hand on Unix"))]
    let (mut server, address) = start(data.path());
    let begun = Instant::now();
    for card in 1..=20 {
        ask(address, &format!("0009{}", 10 + card));
    }
    let (_visit, _) = listener.accept().unwrap();
    assert_status(&request(address, "GET", "/", "", ""), 200);
    assert!(
        begun.elapsed() < Duration::from_secs(8),
        "{:?}",
        begun.elapsed()
    );

    #[cfg(unix)]
    {
        let pid = rustix::process::Pid::from_child(&server.0);
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).unwrap();
        let asked = Instant::now();
        let ended = loop {
            if let Some(ended) = server.0.try_wait().unwrap() {
                break ended;
            }
            assert!(asked.elapsed() < Duration::from_secs(8), "it did not end");
            std::thread::sleep(Duration::from_millis(20));
        };
        assert!(ended.success(), "{ended}");
    }
    #[cfg(not(unix))]
    drop(server);
}

#[test]
fn the_answer_does_not_wait_for_the_mail_server() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    // It takes the connection and says nothing.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    configure(data.path(), listener.local_addr().unwrap().port());
    let (_server, address) = start(data.path());
    let (cookie, token) = form(address, "/conta/senha");
    let answered = |who: &str| {
        let started = Instant::now();
        let answer = request(
            address,
            "POST",
            "/conta/senha",
            &format!("{cookie}{FORM}"),
            &format!("csrf={token}&who={who}"),
        );
        assert_status(&answer, 200);
        started.elapsed()
    };
    answered("999999");
    assert!(answered("000123") < Duration::from_secs(2));
    let (_visit, _) = listener.accept().unwrap();
}

#[test]
fn an_address_that_asks_for_many_links_waits() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (mail_port, mail) = mail_server();
    configure(data.path(), mail_port);
    let (_server, address) = start(data.path());
    let first = ask(address, "000000");
    for card in 1..20 {
        ask(address, &format!("99{card:04}"));
    }
    let ana = ask(address, "000123");
    assert_eq!(body(&first), body(&ana), "and is not told");
    assert!(mail.recv_timeout(Duration::from_millis(500)).is_err());
}

#[test]
fn a_patron_chooses_a_new_password_from_the_mailed_link() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    // The password Ana does not remember, which somebody else may know.
    Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE patrons SET password_hash = ?1 WHERE cardnumber = '000123'",
            [hash_password("leitura-antiga").unwrap()],
        )
        .unwrap();
    let (mail_port, mail) = mail_server();
    configure(data.path(), mail_port);
    let (_server, address) = start(data.path());
    let sign_in = request(address, "GET", "/conta/entrar", "", "");
    assert!(sign_in.contains("href=\"/conta/senha\""), "{sign_in}");
    let (token_cookie, token) = form(address, "/conta/entrar");
    let entered = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("{token_cookie}{FORM}"),
        &format!("csrf={token}&card=000123&password=leitura-antiga"),
    );
    let old = cookie(&entered, "elzevir_patron");
    assert_status(&request(address, "GET", "/conta", &old, ""), 200);

    // The same answer for nobody, for an address two patrons share and for Ana (item 29).
    let quiet = Duration::from_millis(300);
    let nobody = ask(address, "999999");
    let shared = ask(address, "familia%40example.org");
    assert!(mail.recv_timeout(quiet).is_err(), "nothing for those");
    let ana = ask(address, "000123");
    assert_eq!(body(&nobody), body(&ana));
    assert_eq!(body(&shared), body(&ana));
    let message = mail.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(message.contains("ana@example.org"), "{message}");
    let key = key_in(&message);
    assert_eq!(key.len(), 64, "{message}");
    // Within 15 minutes, another request sends nothing (item 30).
    ask(address, "ANA%40example.org");
    assert!(mail.recv_timeout(quiet).is_err());
    let (cookie, _) = form(address, "/conta/senha");
    let forged = request(
        address,
        "POST",
        "/conta/senha",
        &format!("{cookie}{FORM}"),
        "csrf=wrong&who=000123",
    );
    assert_status(&forged, 403);

    // A wrong key, a mismatch and a guessable password (items 32 and 33).
    assert_status(
        &request(address, "GET", "/conta/senha/nova?chave=abc", "", ""),
        410,
    );
    assert_status(
        &choose(address, &key, "leitura-nova-1", "leitura-nova-2"),
        422,
    );
    assert_status(&choose(address, &key, "52998224725", "52998224725"), 422);
    let done = choose(address, &key, "leitura-nova-1", "leitura-nova-1");
    assert_status(&done, 200);
    assert!(done.contains("href=\"/conta/entrar\""), "{done}");
    // What the old password had opened ended (item 63).
    assert_status(&request(address, "GET", "/conta", &old, ""), 303);

    // Ana is told that the password changed, once and only now (account-messages.md, item 4).
    let told = "SELECT count(*) FROM notices WHERE kind = 'PASSWORD_CHANGE'";
    assert_eq!(count(data.path(), told), 1);
    assert_eq!(count(data.path(), "SELECT count(*) FROM notices"), 1);

    // The new password signs in; the key works no more.
    let (cookie, token) = form(address, "/conta/entrar");
    let signed = request(
        address,
        "POST",
        "/conta/entrar",
        &format!("{cookie}{FORM}"),
        &format!("csrf={token}&card=000123&password=leitura-nova-1"),
    );
    assert_status(&signed, 303);
    assert_status(
        &request(
            address,
            "GET",
            &format!("/conta/senha/nova?chave={key}"),
            "",
            "",
        ),
        410,
    );
    let audit = Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .prepare(
            "SELECT command FROM audit_log WHERE kind IN \
             ('patrons.start_password_recovery', 'patrons.recover_password')",
        )
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(audit.len(), 2, "{audit:?}");
    assert!(
        audit
            .iter()
            .all(|line| !line.contains(&key) && !line.contains("argon2"))
    );
}

#[test]
fn a_mail_that_does_not_go_takes_the_link_back() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    // Nothing listens on this port once the listener is gone.
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    configure(data.path(), closed);
    let (_server, address) = start(data.path());
    ask(address, "000123");
    // The mail goes, and the link comes back, after the answer; the log may lag both.
    let deadline = Instant::now() + Duration::from_secs(20);
    let taken_back =
        "SELECT count(*) FROM audit_log WHERE kind = 'patrons.withdraw_password_recovery'";
    while count(data.path(), taken_back) == 0 {
        assert!(Instant::now() < deadline, "the link was not taken back");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(count(data.path(), taken_back), 1);
    assert_eq!(
        count(data.path(), "SELECT count(*) FROM patron_password_recovery"),
        0
    );
    while !logged(data.path(), "patrons.recovery_mail_failed") {
        assert!(Instant::now() < deadline, "no log line");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn logged(data: &Path, event: &str) -> bool {
    std::fs::read_dir(data.join("logs"))
        .unwrap()
        .flatten()
        .any(|file| std::fs::read_to_string(file.path()).is_ok_and(|text| text.contains(event)))
}
