// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of purchase suggestion reasons through the running server
//! (docs/specs/acquisitions/suggestions.md, items 13 and 23).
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

/// A buyer with the purchase suggestions permission and a cataloguer without it.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("buyer", Permission::PurchaseSuggestions),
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

const PAGE: &str = "/equipe/aquisicao/motivos";

#[test]
fn the_buyer_keeps_both_reason_lists_and_others_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let buyer = sign_in(address, "buyer");
    let cat = sign_in(address, "cat");

    let page = request(address, "GET", PAGE, &buyer, "");
    assert_status(&page, 200);
    assert!(page.contains("name=\"list\" value=\"reader\""), "{page}");
    assert!(page.contains("name=\"list\" value=\"staff\""), "{page}");
    let token = csrf(&page);

    let added = post(
        address,
        &buyer,
        PAGE,
        &[
            ("csrf", &token),
            ("list", "reader"),
            ("name", " Para pesquisa "),
        ],
    );
    assert_status(&added, 200);
    assert!(added.contains("value=\"Para pesquisa\""), "{added}");
    // The same name in the same list is refused, ignoring case; in the other list it is
    // another reason.
    let duplicate = post(
        address,
        &buyer,
        PAGE,
        &[
            ("csrf", &token),
            ("list", "reader"),
            ("name", "PARA PESQUISA"),
        ],
    );
    assert_status(&duplicate, 422);
    let staff = post(
        address,
        &buyer,
        PAGE,
        &[
            ("csrf", &token),
            ("list", "staff"),
            ("name", "Para pesquisa"),
        ],
    );
    assert_status(&staff, 200);
    assert_eq!(
        staff.matches("value=\"Para pesquisa\"").count(),
        2,
        "{staff}"
    );

    // A list the page never sends, a forged token and another permission are refused.
    let unknown = post(
        address,
        &buyer,
        PAGE,
        &[("csrf", &token), ("list", "orders"), ("name", "X")],
    );
    assert_status(&unknown, 400);
    let forged = post(
        address,
        &buyer,
        PAGE,
        &[("csrf", "forged"), ("list", "reader"), ("name", "X")],
    );
    assert_status(&forged, 403);
    assert_status(&request(address, "GET", PAGE, &cat, ""), 403);
    assert_status(&request(address, "GET", PAGE, "", ""), 303);

    // Only the buyer's Administration hub page offers the page.
    let bar = |session: &str| request(address, "GET", "/equipe/admin", session, "");
    assert!(bar(&buyer).contains(PAGE));
    assert!(!bar(&cat).contains(PAGE));
}
