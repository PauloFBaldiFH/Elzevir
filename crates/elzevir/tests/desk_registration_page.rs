// SPDX-License-Identifier: GPL-3.0-or-later
//! Registration at the desk through the running server: the first category created in
//! place, the possible duplicate, the record after saving and every refusal keeping what
//! was typed (docs/specs/circulation/patrons.md, items 18a to 18d; task W1-22). The browser
//! journey is `e2e/desk-registration.mjs`.
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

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

fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| line.strip_prefix("location: "))
        .unwrap()
}

/// A new library: one branch, no patron category, a desk account that circulates and one
/// that only registers.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        (
            "adm",
            vec![Permission::EditPatrons, Permission::OperateDesk],
        ),
        ("lei", vec![Permission::EditPatrons]),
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
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B1".to_owned(),
            name: "Central".to_owned(),
        }])),
    );
    store.shutdown().unwrap();
}

/// A fictional person, typed at the desk.
const TYPED: &str = "surname=Fict%C3%ADcia&first_name=Beatriz&date_of_birth=2001-04-05&email=beatriz%40example.org&branch=1&staff_note=Nota+da+mesa";

fn count(data: &Path, sql: &str) -> i64 {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn the_first_category_is_created_in_place_and_the_new_patron_opens_on_the_record() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let page = request(address, "GET", "/equipe/leitores/novo", &adm, "");
    assert_status(&page, 200);
    assert!(page.contains("there is none yet"), "{page}");
    assert!(page.contains("name=\"category_name\""), "{page}");
    let token = csrf(&page).to_owned();
    let form = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |body: &str| {
        request(
            address,
            "POST",
            "/equipe/leitores/novo",
            &form,
            &format!("csrf={token}&{body}"),
        )
    };

    // A refused category keeps everything typed.
    let refused = post(&format!(
        "cardnumber=900101&{TYPED}&category_name=Leitor&category_months=0&op=category"
    ));
    assert_status(&refused, 422);
    for kept in [
        "value=\"900101\"",
        "value=\"Fictícia\"",
        "value=\"2001-04-05\"",
        "Nota da mesa",
        "name=\"category_name\" value=\"Leitor\"",
    ] {
        assert!(refused.contains(kept), "{kept} not in\n{refused}");
    }
    assert_eq!(
        count(data.path(), "SELECT count(*) FROM patron_categories"),
        0
    );

    // Created: chosen, the values kept, the first-category part gone.
    let created = post(&format!(
        "cardnumber=900101&{TYPED}&category_name=Leitor&category_months=12&op=category"
    ));
    assert_status(&created, 200);
    assert!(
        created.contains("Category created and chosen."),
        "{created}"
    );
    assert!(created.contains(" selected>Leitor</option>"), "{created}");
    assert!(created.contains("value=\"900101\"") && created.contains("Nota da mesa"));
    assert!(!created.contains("name=\"category_name\""), "{created}");
    let category = count(data.path(), "SELECT id FROM patron_categories");

    // Saved: the record, which says so, with the checkout field focused.
    let saved = post(&format!(
        "cardnumber=900101&{TYPED}&category={category}&op=save"
    ));
    assert_status(&saved, 303);
    let record = location(&saved).to_owned();
    assert!(record.ends_with("?novo=1"), "{record}");
    let opened = request(address, "GET", &record, &adm, "");
    assert!(opened.contains("Patron registered."), "{opened}");
    assert!(opened.contains(
        "id=\"checkout-barcode\" name=\"barcode\" maxlength=\"64\" autocomplete=\"off\" autofocus"
    ));

    // The same card number again: refused, everything typed kept.
    let card_used = post(&format!(
        "cardnumber=900101&surname=Outra&first_name=Pessoa&branch=1&category={category}&op=save-anyway"
    ));
    assert_status(&card_used, 409);
    assert!(card_used.contains("value=\"Outra\"") && card_used.contains("value=\"Pessoa\""));
    drop(server);
}

#[test]
fn a_possible_duplicate_is_warned_before_saving_and_saved_only_when_asked() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let lei = sign_in(address, "lei");
    let post = |who: &str, body: &str| {
        let form = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
        let page = request(address, "GET", "/equipe/leitores/novo", who, "");
        let token = csrf(&page).to_owned();
        request(
            address,
            "POST",
            "/equipe/leitores/novo",
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    // A category made in another tab: the next post finds it.
    let other_tab = post(&adm, "category_name=Leitor&category_months=12&op=category");
    assert_status(&other_tab, 200);
    let category = count(data.path(), "SELECT id FROM patron_categories");
    let first = post(
        &adm,
        &format!("cardnumber=900201&{TYPED}&category={category}"),
    );
    assert_status(&first, 303);
    let existing = location(&first).trim_end_matches("?novo=1").to_owned();

    // The same person again: nothing saved, the match listed and linked.
    let warned = post(
        &adm,
        &format!("cardnumber=900202&{TYPED}&category={category}&op=save"),
    );
    assert_status(&warned, 409);
    assert!(
        warned.contains("This person may already be registered"),
        "{warned}"
    );
    assert!(
        warned.contains("One patron on file has the same surname"),
        "{warned}"
    );
    assert!(
        warned.contains(&format!("<a href=\"{existing}\">Fictícia, Beatriz</a>")),
        "{warned}"
    );
    assert!(warned.contains("value=\"save-anyway\""), "{warned}");
    assert!(warned.contains("value=\"900202\""), "{warned}");
    assert_eq!(count(data.path(), "SELECT count(*) FROM patrons"), 1);

    // Another date of birth is another person; no given name typed is unknown.
    let other_day = TYPED.replace("2001-04-05", "2001-04-06");
    let born_apart = post(
        &adm,
        &format!("cardnumber=900203&{other_day}&category={category}"),
    );
    assert_status(&born_apart, 303);
    let no_name = post(
        &adm,
        &format!("cardnumber=900204&surname=FICT%C3%8DCIA&branch=1&category={category}"),
    );
    assert_status(&no_name, 409);
    assert!(no_name.contains("2 patrons on file have"), "{no_name}");

    // Save anyway: saved without asking again.
    let anyway = post(
        &adm,
        &format!("cardnumber=900202&{TYPED}&category={category}&op=save-anyway"),
    );
    assert_status(&anyway, 303);
    assert_eq!(count(data.path(), "SELECT count(*) FROM patrons"), 3);

    // An account that registers without circulating: links to the edit form, and saving
    // goes there too (the record stays on the circulation side, item 12).
    let registers = post(
        &lei,
        &format!("cardnumber=900205&{TYPED}&category={category}"),
    );
    assert_status(&registers, 409);
    assert!(
        registers.contains(&format!("<a href=\"{existing}/editar\">")),
        "{registers}"
    );
    let saved = post(
        &lei,
        &format!("cardnumber=900205&{TYPED}&category={category}&op=save-anyway"),
    );
    assert_status(&saved, 303);
    assert!(location(&saved).ends_with("/editar?saved=1"), "{saved}");
    drop(server);
}

#[test]
fn more_than_ten_matches_are_counted_and_the_first_ten_listed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let adm = sign_in(address, "adm");
    let post = |body: &str| {
        let form = format!("{adm}Content-Type: application/x-www-form-urlencoded\r\n");
        let page = request(address, "GET", "/equipe/leitores/novo", &adm, "");
        let token = csrf(&page).to_owned();
        request(
            address,
            "POST",
            "/equipe/leitores/novo",
            &form,
            &format!("csrf={token}&{body}"),
        )
    };
    post("category_name=Leitor&category_months=12&op=category");
    for n in 0..12 {
        let saved = post(&format!(
            "cardnumber=9003{n:02}&surname=Silva&branch=1&category=1&op=save-anyway"
        ));
        assert_status(&saved, 303);
    }
    let warned = post("cardnumber=900399&surname=silva&branch=1&category=1");
    assert_status(&warned, 409);
    assert!(warned.contains("12 patrons on file have"), "{warned}");
    assert!(warned.contains("The first 10 are listed."), "{warned}");
    let listed = warned
        .split("<section class=\"codes-alert codes-refused patron-duplicates\"")
        .nth(1)
        .unwrap()
        .split("</section>")
        .next()
        .unwrap();
    assert_eq!(listed.matches("<li>").count(), 10);
    drop(server);
}
