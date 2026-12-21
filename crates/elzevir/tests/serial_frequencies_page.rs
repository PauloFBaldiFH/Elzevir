// SPDX-License-Identifier: GPL-3.0-or-later
//! The serial frequencies page through the running server
//! (docs/specs/serials/frequencies-and-patterns.md, items 1 to 5, 13, 14, 16, 17 and 19).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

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

/// A staff member who manages the serial settings, and an administrator who does not.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("serials", Permission::SerialSettings),
        ("admin", Permission::OpacAppearance),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission].into(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(created, WriteOutput::StaffCreated(_)));
    }
    store.shutdown().unwrap();
}

fn csrf(page: &str) -> String {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

fn cookie(response: &str, name: &str) -> String {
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

fn assert_status(response: &str, expected: u16) {
    assert!(
        response.starts_with(&format!("HTTP/1.0 {expected} ")),
        "{response}"
    );
}

/// Signs in and returns the `Cookie:` header line of the session.
fn sign_in(address: SocketAddr, login: &str) -> String {
    let page = request(address, "GET", "/equipe/login", "", "");
    let login_cookie = cookie(&page, "elzevir_login_csrf");
    let headers =
        format!("Cookie: {login_cookie}\r\nContent-Type: application/x-www-form-urlencoded\r\n");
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
    format!("Cookie: {}\r\n", cookie(&signed, "elzevir_session"))
}

fn encoded(fields: &[(&str, &str)]) -> String {
    let mut body = String::new();
    for (name, value) in fields {
        if !body.is_empty() {
            body.push('&');
        }
        body.push_str(name);
        body.push('=');
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() {
                body.push(char::from(byte));
            } else {
                write!(body, "%{byte:02X}").unwrap();
            }
        }
    }
    body
}

fn post(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let headers = format!("{session}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, &encoded(fields))
}

const LIST: &str = "/equipe/periodicos/frequencias";

/// The location a redirect answers.
fn location(response: &str) -> &str {
    response
        .lines()
        .find_map(|line| {
            line.split_once(": ")
                .filter(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value)
        })
        .unwrap()
}

/// The text between `<tbody>` and `</tbody>` of the list.
fn rows(page: &str) -> &str {
    page.split_once("<tbody>")
        .unwrap()
        .1
        .split_once("</tbody>")
        .unwrap()
        .0
}

#[test]
fn only_staff_with_the_serial_permission_open_the_frequencies() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let admin = sign_in(address, "admin");
    assert_status(&request(address, "GET", LIST, "", ""), 303);
    assert_status(&request(address, "GET", LIST, &admin, ""), 403);
    assert_status(
        &request(address, "GET", &format!("{LIST}/nova"), &admin, ""),
        403,
    );
    let admin_token = csrf(&request(
        address,
        "GET",
        "/equipe/admin/aparencia",
        &admin,
        "",
    ));
    let fields = [
        ("csrf", admin_token.as_str()),
        ("rule", "irregular"),
        ("name", "X"),
    ];
    assert_status(&post(address, &admin, LIST, &fields), 403);
    let page = request(address, "GET", LIST, &serials, "");
    assert_status(&page, 200);
    // The Administration hub page leads here for this staff member only.
    let bar = |session: &str| request(address, "GET", "/equipe/admin", session, "");
    assert!(bar(&serials).contains("href=\"/equipe/periodicos/frequencias\""));
    assert!(!bar(&admin).contains("/equipe/periodicos/frequencias"));
}

#[test]
fn the_factory_frequencies_are_listed_in_kohas_order_with_their_rules() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let page = request(address, "GET", LIST, &serials, "");
    let rows = rows(&page);
    assert_eq!(rows.matches("<tr").count(), 13);
    let order = [
        "2 per day",
        "1 per day",
        "3 per week",
        "1 per week",
        "1 every 2 weeks",
        "1 every 3 weeks",
        "1 per month",
        "1 every 2 months",
        "1 every 3 months",
        "2 per year",
        "1 per year",
        "1 every 2 years",
        "Irregular",
    ];
    let shown: Vec<&str> = rows
        .split("</a>")
        .filter_map(|piece| piece.rsplit_once('>').map(|(_, name)| name))
        .take(13)
        .collect();
    assert_eq!(shown, order);
    assert!(rows.contains("2 issues per day"));
    assert!(rows.contains("1 issue every 3 months"));
    assert!(rows.contains("1 issue every 6 months"));
    assert!(rows.contains("No predictable dates"));
    // The first row cannot move up and the last cannot move down.
    assert_eq!(
        rows.matches("value=\"up\" class=\"icon-btn serial-move\" disabled")
            .count(),
        1
    );
    assert_eq!(
        rows.matches("value=\"down\" class=\"icon-btn serial-move\" disabled")
            .count(),
        1
    );
}

#[test]
fn a_frequency_is_created_renamed_moved_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let form = request(address, "GET", &format!("{LIST}/nova"), &serials, "");
    assert_status(&form, 200);
    assert!(form.contains("value=\"every\" checked"));
    let token = csrf(&form);
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "0"),
        ("name", "Quinzenal sintético"),
        ("rule", "every"),
        ("every", "15"),
        ("per_unit", ""),
        ("unit", "day"),
    ];
    let saved = post(address, &serials, LIST, &fields);
    assert_status(&saved, 303);
    assert_eq!(
        location(&saved),
        "/equipe/periodicos/frequencias?feito=salvo"
    );
    let page = request(address, "GET", location(&saved), &serials, "");
    assert!(page.contains("Frequency saved."));
    assert!(page.contains("1 issue every 15 days"));
    assert_eq!(rows(&page).matches("<tr").count(), 14);
    // The new row is last; a stale form is refused and shows what was typed.
    let id = 14;
    let url = format!("{LIST}/{id}");
    let edit = request(address, "GET", &url, &serials, "");
    assert!(edit.contains("value=\"Quinzenal sintético\""));
    let stale = [
        ("csrf", token.as_str()),
        ("row_version", "0"),
        ("name", "Outro nome"),
        ("rule", "per-unit"),
        ("per_unit", "2"),
        ("every", ""),
        ("unit", "week"),
    ];
    let refused = post(address, &serials, &url, &stale);
    assert_status(&refused, 422);
    assert!(refused.contains("Someone changed this row meanwhile."));
    assert!(refused.contains("value=\"Outro nome\""));
    let fresh = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Outro nome"),
        ("rule", "per-unit"),
        ("per_unit", "2"),
        ("every", ""),
        ("unit", "week"),
    ];
    assert_status(&post(address, &serials, &url, &fresh), 303);
    let page = request(address, "GET", LIST, &serials, "");
    assert!(page.contains(">Outro nome</a>"));
    assert!(page.contains("2 issues per week"));
    // Up one place: it is now before "Irregular".
    let moved = post(
        address,
        &serials,
        &format!("{url}/acao"),
        &[("csrf", &token), ("action", "up")],
    );
    assert_status(&moved, 303);
    let page = request(address, "GET", LIST, &serials, "");
    assert!(page.find(">Outro nome</a>").unwrap() < page.find(">Irregular</a>").unwrap());
    let retired = post(
        address,
        &serials,
        &format!("{url}/acao"),
        &[("csrf", &token), ("action", "retire")],
    );
    let page = request(address, "GET", location(&retired), &serials, "");
    assert!(page.contains("Frequency retired."));
    assert!(page.contains("class=\"serial-retired\""));
    assert!(page.contains(">Bring back</button>"));
    let deleted = post(
        address,
        &serials,
        &format!("{url}/apagar"),
        &[("csrf", &token)],
    );
    let page = request(address, "GET", location(&deleted), &serials, "");
    assert!(page.contains("Frequency deleted."));
    assert!(!page.contains("Outro nome"));
    assert_status(&request(address, "GET", &url, &serials, ""), 404);
    // A forged token changes nothing.
    assert_status(
        &post(
            address,
            &serials,
            &format!("{LIST}/1/acao"),
            &[("csrf", "forged"), ("action", "retire")],
        ),
        403,
    );
}

#[test]
fn bad_rules_and_taken_names_are_refused_next_to_the_form() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let token = csrf(&request(address, "GET", LIST, &serials, ""));
    for (per_unit, every, rule, message) in [
        ("1", "", "per-unit", "Issues per unit must be 2 to 99"),
        ("", "100", "every", "Issues per unit must be 2 to 99"),
    ] {
        let fields = [
            ("csrf", token.as_str()),
            ("name", "Sintética"),
            ("rule", rule),
            ("per_unit", per_unit),
            ("every", every),
            ("unit", "month"),
        ];
        let refused = post(address, &serials, LIST, &fields);
        assert_status(&refused, 422);
        assert!(refused.contains(message), "{refused}");
        assert!(refused.contains("value=\"Sintética\""));
    }
    let fields = [
        ("csrf", token.as_str()),
        ("name", "Semanal"),
        ("rule", "irregular"),
        ("unit", "month"),
    ];
    assert_status(&post(address, &serials, LIST, &fields), 303);
    let fields = [
        ("csrf", token.as_str()),
        ("name", "SEMANAL"),
        ("rule", "irregular"),
        ("unit", "month"),
    ];
    let refused = post(address, &serials, LIST, &fields);
    assert_status(&refused, 422);
    assert!(refused.contains("Another row already has this name."));
    // A new row needs a name; a factory row keeps its standard one when the field is empty.
    let fields = [
        ("csrf", token.as_str()),
        ("name", " "),
        ("rule", "irregular"),
        ("unit", "month"),
    ];
    let refused = post(address, &serials, LIST, &fields);
    assert!(refused.contains("A name needs 1 to 100 characters."));
    let factory = request(address, "GET", &format!("{LIST}/7"), &serials, "");
    assert!(factory.contains("placeholder=\"1 per month\""));
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", ""),
        ("rule", "every"),
        ("every", "1"),
        ("unit", "month"),
    ];
    assert_status(&post(address, &serials, &format!("{LIST}/7"), &fields), 303);
    assert!(request(address, "GET", LIST, &serials, "").contains(">1 per month</a>"));
}
