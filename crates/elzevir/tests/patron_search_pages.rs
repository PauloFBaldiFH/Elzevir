// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff patron search through the running server: the true total, the pages and the
//! way to the 51st patron (docs/specs/circulation/patrons.md, item 10; task W1-20).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::staff::{Permission, hash_password, with_split_out};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// The server, stopped when the test ends.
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

fn after<'a>(text: &'a str, start: &str, end: char) -> &'a str {
    text.split_once(start).unwrap().1.split_once(end).unwrap().0
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let cookie = format!(
        "elzevir_login_csrf={}",
        after(&page, "elzevir_login_csrf=", ';')
    );
    let csrf = after(&page, "name=\"csrf\" value=\"", '"');
    let signed = request(
        address,
        "POST",
        "/equipe/login",
        &format!("Cookie: {cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n"),
        &format!("login={login}&password=synthetic-password&csrf={csrf}"),
    );
    assert!(signed.starts_with("HTTP/1.0 303 "), "{signed}");
    format!(
        "Cookie: elzevir_session={}\r\n",
        after(&signed, "elzevir_session=", ';')
    )
}

/// Two accounts, circulation and cataloguing only, and 121 fictional patrons named Costa,
/// one of them anonymized, so a search for "costa" finds 120. Patron 7 has card `X7`, and
/// a patron named Silva has "X7" in her name.
fn library(data: &Path) {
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
        store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: with_split_out([Permission::StaffInterface, permission].into()),
            }))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
    let connection = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO branches (name) VALUES ('Biblioteca Central');
             INSERT INTO patron_categories (name, enrolment_months) VALUES ('Estudante', 12);
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 121)
             INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
             SELECT 'X' || i, 'Costa', printf('Leitor %03d', i), 1, 1, '2026-01-31', '2027-01-31'
             FROM n;
             UPDATE patrons SET anonymized_at = '2026-06-01' WHERE cardnumber = 'X121';
             INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id,
                                  enrolled, expires)
             VALUES ('S1', 'Silva', 'Ana X7', 1, 1, '2026-01-31', '2027-01-31');",
        )
        .unwrap();
}

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap()
}

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
}

#[test]
fn a_search_says_the_true_total_and_reaches_every_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let get = |path: &str| request(address, "GET", path, &cir, "");

    let first = get("/equipe/leitores?q=costa");
    assert_eq!(status(&first), "200", "{first}");
    assert!(
        first.contains("Patrons 1 to 50 of 120. Refine the search or go to the next page."),
        "{first}"
    );
    assert_eq!(first.matches("class=\"patron-line\"").count(), 50);
    assert!(first.contains(">Costa, Leitor 050<"), "{first}");
    assert!(!first.contains("Leitor 051<"));
    let nav = first.split("class=\"patron-pages\"").nth(1).unwrap();
    assert!(nav.contains("pagina=2\" rel=\"next\""), "{nav}");
    assert!(!first.contains("rel=\"prev\""));

    // The 51st is on the second page, which links both ways.
    let second = get("/equipe/leitores?q=costa&pagina=2");
    assert!(second.contains("Patrons 51 to 100 of 120."), "{second}");
    assert!(second.contains(">Costa, Leitor 051<"), "{second}");
    assert!(second.contains("href=\"/equipe/leitores?q=costa\" rel=\"prev\""));
    assert!(second.contains("pagina=3\" rel=\"next\""));

    let last = get("/equipe/leitores?q=costa&pagina=3");
    assert!(last.contains("Patrons 101 to 120 of 120."), "{last}");
    assert_eq!(last.matches("class=\"patron-line\"").count(), 20);
    assert!(!last.contains("rel=\"next\""));
    // The anonymized patron is neither shown nor counted.
    assert!(!last.contains("Leitor 121"));

    // A page past the end, or an unreadable one, shows a page that exists.
    let past = get("/equipe/leitores?q=costa&pagina=9");
    assert_eq!(status(&past), "303");
    assert_eq!(location(&past), "/equipe/leitores?q=costa&pagina=3");
    assert!(get("/equipe/leitores?q=costa&pagina=x").contains("Patrons 1 to 50 of 120."));

    // A search that fits one page says its count and has no pages.
    let few = get("/equipe/leitores?q=leitor+05");
    assert!(few.contains("10 patrons found"), "{few}");
    assert!(!few.contains("class=\"patron-pages\""));
}

#[test]
fn a_card_number_wins_opens_the_record_and_the_wall_holds() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    // "X7" is one patron's card and part of Ana's name: the card wins and opens its record.
    let card = request(address, "GET", "/equipe/leitores?q=X7", &cir, "");
    assert_eq!(status(&card), "303", "{card}");
    assert!(location(&card).starts_with("/equipe/leitores/"));
    // The anonymized patron's card finds nobody.
    let gone = request(address, "GET", "/equipe/leitores?q=X121", &cir, "");
    assert!(gone.contains("No patron found."), "{gone}");
    // An empty search shows the form only.
    let empty = request(address, "GET", "/equipe/leitores?q=+", &cir, "");
    assert_eq!(status(&empty), "200");
    assert!(!empty.contains("class=\"patron-line\""));
    assert!(!empty.contains("No patron found."));
    // Without the circulation or patron permission, the list is refused.
    let cat = sign_in(address, "cat");
    let refused = request(
        address,
        "GET",
        "/equipe/leitores?q=costa&pagina=2",
        &cat,
        "",
    );
    assert_eq!(status(&refused), "403", "{refused}");
    assert!(!refused.contains("Costa"));
}
