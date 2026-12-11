// SPDX-License-Identifier: GPL-3.0-or-later
//! The printer adjustments pages through the running server (docs/specs/catalog/labels.md,
//! items 15 to 25).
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

/// A staff member with the labels and cards permission and one at the desk without it.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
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

const LIST: &str = "/equipe/etiquetas/ajustes";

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

/// Posts the adjustment form to `path` with `fields` after the token.
fn send(
    address: SocketAddr,
    session: &str,
    token: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> String {
    let mut all = vec![("csrf", token)];
    all.extend_from_slice(fields);
    post(address, session, path, &all)
}

fn laser<'a>(name: &'a str, across: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("name", name),
        ("tray", "Manual"),
        ("unit", "mm"),
        ("typed_in", "mm"),
        ("offset_across", across),
        ("offset_down", "-0.3"),
        ("creep_across", ""),
        ("creep_down", "0"),
    ]
}

#[test]
fn printer_adjustments_are_added_changed_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");

    let home = request(address, "GET", "/equipe/etiquetas", &labels, "");
    assert_status(&home, 303);
    assert_eq!(location(&home), LIST);
    let empty = request(address, "GET", LIST, &labels, "");
    assert_status(&empty, 200);
    assert!(empty.contains("No printer adjustments yet"), "{empty}");
    let new = request(address, "GET", &format!("{LIST}/nova"), &labels, "");
    assert_status(&new, 200);
    let token = csrf(&new);

    // Added, then shown in its unit; the list sums it up.
    let added = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser(" Laser da sala ", "1,5"),
    );
    assert_status(&added, 303);
    let page = location(&added);
    assert!(page.ends_with("?salvo=1"), "{page}");
    let shown = request(address, "GET", &page, &labels, "");
    assert!(shown.contains("Saved."), "{shown}");
    assert!(shown.contains("value=\"Laser da sala\""), "{shown}");
    assert!(
        shown.contains("name=\"offset_across\" value=\"1.5\""),
        "{shown}"
    );
    assert!(
        shown.contains("name=\"creep_across\" value=\"0\""),
        "{shown}"
    );
    let listed = request(address, "GET", LIST, &labels, "");
    assert!(
        listed.contains("Offset 1.5 → -0.3 ↓ · creep 0 → 0 ↓ (mm)"),
        "{listed}"
    );
    let path = page.trim_end_matches("?salvo=1").to_owned();

    // Changing the unit without script reads the lengths in the unit they were typed in.
    let mut in_cm = laser("Laser da sala", "1.5");
    in_cm[2] = ("unit", "cm");
    in_cm.push(("row_version", "1"));
    let saved = send(address, &labels, &token, &path, &in_cm);
    assert_status(&saved, 303);
    let shown = request(address, "GET", &path, &labels, "");
    assert!(
        shown.contains("name=\"offset_across\" value=\"0.15\""),
        "{shown}"
    );
    assert!(shown.contains("name=\"typed_in\" value=\"cm\""), "{shown}");

    // A stale form is refused.
    let stale = send(address, &labels, &token, &path, &in_cm);
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this"), "{stale}");

    // Retired, then deleted with a second click.
    let retire = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "2"), ("action", "retire")],
    );
    assert_status(&retire, 303);
    let listed = request(address, "GET", LIST, &labels, "");
    assert!(listed.contains("Retired"), "{listed}");
    let ask = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "3"), ("action", "delete")],
    );
    assert_status(&ask, 200);
    assert!(ask.contains("Delete for good?"), "{ask}");
    let deleted = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "3"), ("action", "delete-confirmed")],
    );
    assert_status(&deleted, 303);
    let after = request(address, "GET", &location(&deleted), &labels, "");
    assert!(after.contains("Laser da sala deleted."), "{after}");
    assert_status(&request(address, "GET", &path, &labels, ""), 404);
}

#[test]
fn refusals_keep_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &labels,
        "",
    ));
    let first = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Laser da sala", "1"),
    );
    assert_status(&first, 303);

    // Refusals keep what was typed and mark the field.
    let name_taken = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("LASER DA SALA", "1"),
    );
    assert_status(&name_taken, 422);
    assert!(
        name_taken.contains("Another one already has this name."),
        "{name_taken}"
    );
    let far = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Jato", "51"),
    );
    assert_status(&far, 422);
    assert!(far.contains("up to 50 mm either way"), "{far}");
    assert!(far.contains("value=\"51\""), "{far}");
    let word = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Jato", "um"),
    );
    assert_status(&word, 422);
    assert!(word.contains("Write a number"), "{word}");
}

#[test]
fn forged_forms_and_other_permissions_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let desk = sign_in(address, "desk");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &labels,
        "",
    ));

    let unit = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &[("name", "X"), ("unit", "agate")],
    );
    assert_status(&unit, 400);
    let forged = send(
        address,
        &labels,
        "forged",
        &format!("{LIST}/nova"),
        &laser("X", "0"),
    );
    assert_status(&forged, 403);
    assert_status(&request(address, "GET", LIST, &desk, ""), 403);
    assert_status(
        &request(address, "GET", "/equipe/etiquetas", &desk, ""),
        403,
    );
    let desk_post = send(
        address,
        &desk,
        "x",
        &format!("{LIST}/nova"),
        &laser("X", "0"),
    );
    assert_status(&desk_post, 403);
    assert_status(&request(address, "GET", LIST, "", ""), 303);

    // Only the labels drawer offers the pages.
    let bar = |session: &str| request(address, "GET", "/equipe/barra?escopo=acervo", session, "");
    assert!(bar(&labels).contains("/equipe/etiquetas"));
    assert!(!bar(&desk).contains("/equipe/etiquetas"));
}
