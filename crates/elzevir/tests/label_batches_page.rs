// SPDX-License-Identifier: GPL-3.0-or-later
//! The Batches tab and the batch screen through the running server
//! (docs/specs/catalog/labels.md, items 54, 57 and 58).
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

/// A cataloguer without the Labels and cards permission, a staff member with only that
/// permission, and one at the desk with neither.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("cataloguer", Permission::Cataloguing),
        ("labels", Permission::LabelsAndCards),
        ("desk", Permission::Circulation),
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

fn location(response: &str) -> String {
    response
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(": ")?;
            name.eq_ignore_ascii_case("location")
                .then(|| value.to_owned())
        })
        .unwrap()
}

const LIST: &str = "/equipe/etiquetas/lotes";

/// The links of the tabs on a labels and cards page.
fn tab_links(page: &str) -> Vec<&str> {
    let tabs = page
        .split_once("<nav class=\"contents-tabs\"")
        .unwrap()
        .1
        .split_once("</nav>")
        .unwrap()
        .0;
    tabs.split("<a href=\"")
        .skip(1)
        .map(|link| link.split_once('"').unwrap().0)
        .collect()
}

#[test]
fn batches_need_cataloguing_and_the_other_tabs_keep_their_permission() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cataloguer = sign_in(address, "cataloguer");
    let home = request(address, "GET", "/equipe/etiquetas", &cataloguer, "");
    assert_status(&home, 303);
    assert_eq!(location(&home), LIST);
    let list = request(address, "GET", LIST, &cataloguer, "");
    assert_status(&list, 200);
    assert_eq!(
        tab_links(&list),
        [LIST],
        "cataloguing alone sees only Batches"
    );
    assert!(list.contains("The library has no label batch yet."));
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/etiquetas/desenhos",
            &cataloguer,
            "",
        ),
        403,
    );

    let labels = sign_in(address, "labels");
    let home = request(address, "GET", "/equipe/etiquetas", &labels, "");
    assert_eq!(location(&home), "/equipe/etiquetas/desenhos");
    let designs = request(address, "GET", "/equipe/etiquetas/desenhos", &labels, "");
    assert!(!tab_links(&designs).contains(&LIST));
    assert_status(&request(address, "GET", LIST, &labels, ""), 403);

    let desk = sign_in(address, "desk");
    assert_status(&request(address, "GET", LIST, &desk, ""), 403);
    assert_status(
        &request(address, "GET", "/equipe/etiquetas", &desk, ""),
        403,
    );
}

#[test]
fn a_batch_is_created_described_and_found_on_its_pages() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let new = request(address, "GET", &format!("{LIST}/novo"), &session, "");
    assert_status(&new, 200);
    let token = csrf(&new);

    let long = "x".repeat(501);
    let refused = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", &long)],
    );
    assert_status(&refused, 200);
    assert!(refused.contains("at most 500 characters"), "{refused}");
    assert_status(
        &post(
            address,
            &session,
            &format!("{LIST}/novo"),
            &[("csrf", "wrong"), ("description", "")],
        ),
        403,
    );

    let created = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", " Doação fictícia ")],
    );
    assert_status(&created, 303);
    let batch = location(&created);
    assert_eq!(batch, format!("{LIST}/1"));
    let page = request(address, "GET", &batch, &session, "");
    assert_status(&page, 200);
    assert!(page.contains("Batch 1"));
    assert!(page.contains("value=\"Doação fictícia\""), "trimmed");
    assert!(page.contains("by cataloguer."));
    assert!(page.contains("This batch has no entries yet."));

    let saved = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "describe"),
            ("description", "Estante 3"),
        ],
    );
    assert_eq!(location(&saved), format!("{batch}?salvo=1"));
    let second = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", "")],
    );
    assert_eq!(location(&second), format!("{LIST}/2"));

    let list = request(address, "GET", LIST, &session, "");
    let first = list.find(&format!("href=\"{LIST}/2\"")).unwrap();
    assert!(
        first < list.find(&format!("href=\"{LIST}/1\"")).unwrap(),
        "newest first"
    );
    assert!(list.contains("Estante 3"));
    assert!(list.contains("0 entries"));
    let found = request(
        address,
        "GET",
        &format!("{LIST}?filtro=estante"),
        &session,
        "",
    );
    assert!(found.contains(&format!("href=\"{LIST}/1\"")));
    assert!(!found.contains(&format!("href=\"{LIST}/2\"")));
    let none = request(address, "GET", &format!("{LIST}?filtro=nada"), &session, "");
    assert!(none.contains("No batch matches."));
}

#[test]
fn a_batch_is_deleted_on_the_second_click_and_its_number_is_not_given_again() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/novo"),
        &session,
        "",
    ));
    for _ in 0..2 {
        let created = post(
            address,
            &session,
            &format!("{LIST}/novo"),
            &[("csrf", &token), ("description", "")],
        );
        assert_status(&created, 303);
    }
    let batch = format!("{LIST}/1");
    let asked = post(
        address,
        &session,
        &batch,
        &[("csrf", &token), ("action", "delete"), ("description", "")],
    );
    assert_status(&asked, 200);
    assert!(asked.contains("value=\"delete-confirmed\""));
    let deleted = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "delete-confirmed"),
            ("description", ""),
        ],
    );
    assert_eq!(location(&deleted), format!("{LIST}?apagado=1"));
    let list = request(address, "GET", &location(&deleted), &session, "");
    assert!(list.contains("Batch 1 was deleted."));
    assert_status(&request(address, "GET", &batch, &session, ""), 404);
    let again = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "delete-confirmed"),
            ("description", ""),
        ],
    );
    assert_status(&again, 404);
    let third = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", "")],
    );
    assert_eq!(
        location(&third),
        format!("{LIST}/3"),
        "a number is not given again"
    );
}
