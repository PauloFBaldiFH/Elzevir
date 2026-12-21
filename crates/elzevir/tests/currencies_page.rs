// SPDX-License-Identifier: GPL-3.0-or-later
//! The currencies page through the running server (docs/specs/acquisitions/budgets.md,
//! items 1 to 6).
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

/// A buyer with the currencies permission and a cataloguer without it.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("buyer", Permission::Currencies),
        ("cat", Permission::Cataloguing),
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

const PAGE: &str = "/equipe/aquisicao/moedas";

fn save(address: SocketAddr, session: &str, token: &str, fields: &[(&str, &str)]) -> String {
    let mut all = vec![("csrf", token)];
    all.extend_from_slice(fields);
    post(address, session, PAGE, &all)
}

/// Saves the edit form of USD with `rate` and `state`.
fn edit_usd(address: SocketAddr, session: &str, token: &str, rate: &str, state: &str) -> String {
    let fields = [
        ("editing", "USD"),
        ("code", "USD"),
        ("symbol", "US$"),
        ("rate", rate),
        ("state", state),
    ];
    save(address, session, token, &fields)
}

#[test]
fn the_buyer_keeps_the_currencies() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");

    let page = request(address, "GET", PAGE, &buyer, "");
    assert_status(&page, 200);
    assert!(page.contains("class=\"currency-empty\""), "{page}");
    assert!(
        page.contains("<option value=\"BRL\">BRL – Brazilian Real</option>"),
        "{page}"
    );
    assert!(!page.contains("value=\"XAU\""), "metals are not offered");
    let token = csrf(&page);

    // The first currency must be the library's own.
    let offered = save(
        address,
        &buyer,
        &token,
        &[
            ("code", "USD"),
            ("symbol", "US$"),
            ("rate", "5.43"),
            ("state", "offered"),
        ],
    );
    assert_status(&offered, 422);
    assert!(offered.contains("codes-refused"), "{offered}");
    assert!(
        offered.contains("value=\"US$\""),
        "the form keeps what was typed"
    );
    let real = save(
        address,
        &buyer,
        &token,
        &[
            ("code", "BRL"),
            ("symbol", "R$"),
            ("place", "before"),
            ("space", "1"),
            ("rate", ""),
            ("state", "active"),
        ],
    );
    assert_status(&real, 200);
    assert!(real.contains("R$ 10.00"), "{real}");
    let dollar = save(
        address,
        &buyer,
        &token,
        &[
            ("code", "USD"),
            ("symbol", "US$"),
            ("rate", "5,43"),
            ("state", "offered"),
        ],
    );
    assert_status(&dollar, 200);
    assert!(dollar.contains(">5.43<"), "{dollar}");
    assert!(
        !dollar.contains("<option value=\"USD\">"),
        "a code in use is not offered again"
    );

    // A bad rate keeps the form; making USD active hands over the flag.
    let bad = edit_usd(address, &buyer, &token, "5.123456", "offered");
    assert_status(&bad, 422);
    let edit = request(address, "GET", &format!("{PAGE}?editar=USD"), &buyer, "");
    assert!(edit.contains("name=\"editing\" value=\"USD\""), "{edit}");
    let took = edit_usd(address, &buyer, &token, "5.43", "active");
    assert_status(&took, 200);
    assert!(
        took.contains("USD is now the library") && took.contains("BRL is offered"),
        "{took}"
    );

    // The active currency cannot be deleted; the other can.
    let active = post(
        address,
        &buyer,
        &format!("{PAGE}/apagar"),
        &[("csrf", &token), ("code", "USD")],
    );
    assert_status(&active, 422);
    let deleted = post(
        address,
        &buyer,
        &format!("{PAGE}/apagar"),
        &[("csrf", &token), ("code", "BRL")],
    );
    assert_status(&deleted, 200);
    assert!(deleted.contains("BRL deleted."), "{deleted}");
}

#[test]
fn forged_forms_and_other_permissions_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let cat = sign_in(address, "cat");
    let token = csrf(&request(address, "GET", PAGE, &buyer, ""));

    // A state the page never sends, a forged token and another permission are refused.
    let unknown = save(
        address,
        &buyer,
        &token,
        &[
            ("code", "EUR"),
            ("symbol", "€"),
            ("rate", "6"),
            ("state", "paused"),
        ],
    );
    assert_status(&unknown, 400);
    let forged = post(
        address,
        &buyer,
        PAGE,
        &[("csrf", "forged"), ("code", "EUR")],
    );
    assert_status(&forged, 403);
    assert_status(&request(address, "GET", PAGE, &cat, ""), 403);
    let cat_post = post(
        address,
        &cat,
        &format!("{PAGE}/apagar"),
        &[("csrf", "x"), ("code", "USD")],
    );
    assert_status(&cat_post, 403);
    assert_status(&request(address, "GET", PAGE, "", ""), 303);

    // Only the buyer's Administration hub page offers the page.
    let bar = |session: &str| request(address, "GET", "/equipe/admin", session, "");
    assert!(bar(&buyer).contains(PAGE));
    assert!(!bar(&cat).contains(PAGE));
}
