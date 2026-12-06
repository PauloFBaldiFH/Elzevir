// SPDX-License-Identifier: GPL-3.0-or-later
//! The numbering patterns page through the running server
//! (docs/specs/serials/frequencies-and-patterns.md, items 6 to 12, 16, 18 and 19).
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
    let deadline = Instant::now() + Duration::from_secs(10);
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
        ("admin", Permission::Administration),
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

const LIST: &str = "/equipe/periodicos/padroes";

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

fn pattern_fields<'a>(
    token: &'a str,
    version: &'a str,
    name: &'a str,
    formula: &'a str,
) -> Vec<(&'a str, &'a str)> {
    vec![
        ("csrf", token),
        ("row_version", version),
        ("name", name),
        ("description", ""),
        ("formula", formula),
        ("x_label", "Ano"),
        ("x_add", "1"),
        ("x_every", "4"),
        ("x_ceiling", "99999"),
        ("x_reset", "2026"),
        ("x_display", ""),
        ("y_label", "Estação"),
        ("y_add", "1"),
        ("y_every", "1"),
        ("y_ceiling", "3"),
        ("y_reset", "0"),
        ("y_display", "season"),
        ("z_add", ""),
        ("z_every", ""),
        ("z_ceiling", ""),
        ("z_reset", ""),
    ]
}

#[test]
fn only_staff_with_the_serial_permission_open_the_patterns() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let admin = sign_in(address, "admin");
    assert_status(&request(address, "GET", LIST, "", ""), 303);
    assert_status(&request(address, "GET", LIST, &admin, ""), 403);
    assert_status(
        &request(address, "GET", &format!("{LIST}/1"), &admin, ""),
        403,
    );
    let admin_token = csrf(&request(
        address,
        "GET",
        "/equipe/admin/aparencia",
        &admin,
        "",
    ));
    let fields = pattern_fields(&admin_token, "0", "X", "{X}");
    assert_status(&post(address, &admin, LIST, &fields), 403);
    assert_status(&request(address, "GET", LIST, &serials, ""), 200);
    let bar = |session: &str| request(address, "GET", "/equipe/barra", session, "");
    assert!(bar(&serials).contains("href=\"/equipe/periodicos/padroes\""));
    assert!(!bar(&admin).contains("/equipe/periodicos/padroes"));
}

#[test]
fn the_factory_patterns_are_listed_with_their_formulas_and_samples() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let page = request(address, "GET", LIST, &serials, "");
    let rows = rows(&page);
    assert_eq!(rows.matches("<tr").count(), 4);
    for (name, sample) in [
        ("Number", "No. 1"),
        ("Volume, number, issue", "Vol. 1, Number 1, Issue 1"),
        ("Volume, number", "Vol. 1, No. 1"),
        ("Seasonal", "Spring 1"),
    ] {
        assert!(rows.contains(&format!(">{name}</a>")), "{name}");
        assert!(rows.contains(&format!(">{sample}</td>")), "{sample}");
    }
    // No formula in braces reaches the list or the form.
    assert!(!page.contains("{X}"));
    // A factory row's form keeps the name empty, with the standard one shown, and shows
    // the standard number as a text and a number that moves.
    let form = request(address, "GET", &format!("{LIST}/1"), &serials, "");
    assert!(!form.contains("{X}"));
    assert!(form.contains("placeholder=\"Number\""));
    assert!(form.contains("name=\"part_text\" value=\"No. \""));
    assert!(form.contains("name=\"part_slot\" value=\"x\""));
    assert!(form.contains("name=\"x_label\" maxlength=\"100\" value=\"\" placeholder=\"Number\""));
    // 99999 is "never": the field shows empty.
    assert!(form.contains("name=\"x_ceiling\" value=\"\""));
    assert!(form.contains("<li class=\"serial-sample-text\">No. 1</li><li>No. 2</li>"));
}

/// The fields a part posts, in order.
fn part<'a>(kind: &'a str, slot: &'a str, text: &'a str, date: &'a str) -> [(&'a str, &'a str); 4] {
    [
        ("part_kind", kind),
        ("part_slot", slot),
        ("part_text", text),
        ("part_date", date),
    ]
}

#[test]
fn parts_are_added_moved_removed_and_saved() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let form = request(address, "GET", &format!("{LIST}/nova"), &serials, "");
    let token = csrf(&form);
    // A new pattern starts as "No. " and a number from 1.
    assert!(form.contains("name=\"part_text\" value=\"No. \""));
    let mut fields = vec![
        ("csrf", token.as_str()),
        ("row_version", "0"),
        ("name", "Revista mensal"),
    ];
    fields.extend(part("text", "", "v. ", ""));
    fields.extend(part("counter", "x", "", ""));
    fields.extend(part("text", "", ", n. ", ""));
    fields.extend(part("counter", "y", "", ""));
    fields.extend([
        ("x_label", "Volume"),
        ("x_reset", "12"),
        ("x_add", "1"),
        ("x_every", "3"),
        ("x_ceiling", ""),
        ("y_reset", "1"),
        ("y_add", "1"),
        ("y_every", "1"),
        ("y_ceiling", "3"),
    ]);
    // Adding a date part answers the form with the part added and the first issues.
    let mut add = fields.clone();
    add.push(("intent", "add-date"));
    let added = post(address, &serials, LIST, &add);
    assert_status(&added, 200);
    assert!(added.contains("class=\"serial-part serial-part-date\" data-fresh"));
    assert!(added.contains("<option value=\"Year\" selected>"));
    assert!(
        added.contains("<li class=\"serial-sample-text\">v. 12, n. 1"),
        "{added}"
    );
    // A fourth number is refused next to the parts.
    let mut full = fields.clone();
    full.extend(part("counter", "z", "", ""));
    full.extend([("z_reset", "1"), ("z_add", "1"), ("z_every", "1")]);
    full.push(("intent", "add-counter"));
    let refused = post(address, &serials, LIST, &full);
    assert_status(&refused, 422);
    assert!(refused.contains("A pattern has at most three numbers that move."));
    // Moving the first part down swaps it with the number.
    let mut moved = fields.clone();
    moved.push(("intent", "down-0"));
    let moved = post(address, &serials, LIST, &moved);
    assert!(
        moved.contains("<li class=\"serial-sample-text\">12v. , n. 1</li>"),
        "{moved}"
    );
    // Removing the second number frees its slot: its fields go.
    let mut removed = fields.clone();
    removed.push(("intent", "remove-3"));
    let removed = post(address, &serials, LIST, &removed);
    assert!(!removed.contains("name=\"y_reset\""));
    assert!(
        removed.contains("<li class=\"serial-sample-text\">v. 12, n. </li>"),
        "{removed}"
    );
    // Saved, the list shows the first issue and the form the parts again.
    assert_status(&post(address, &serials, LIST, &fields), 303);
    let page = request(address, "GET", LIST, &serials, "");
    assert!(page.contains(">v. 12, n. 1</td>"), "{page}");
    let edit = request(address, "GET", &format!("{LIST}/5"), &serials, "");
    assert!(edit.contains("name=\"part_text\" value=\", n. \""));
    assert!(edit.contains(
        "<li class=\"serial-sample-text\">v. 12, n. 1</li><li>v. 12, n. 2</li><li>v. 12, n. 3</li><li>v. 13, n. 1</li>"
    ));
    // A factory row saves from its parts in the reader's language.
    let factory_form = request(address, "GET", &format!("{LIST}/1"), &serials, "");
    let version = factory_form
        .split_once("name=\"row_version\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let mut unchanged = vec![
        ("csrf", token.as_str()),
        ("row_version", version),
        ("name", ""),
    ];
    unchanged.extend(part("text", "", "No. ", ""));
    unchanged.extend(part("counter", "x", "", ""));
    unchanged.extend([
        ("x_add", "1"),
        ("x_every", "1"),
        ("x_ceiling", ""),
        ("x_reset", "1"),
    ]);
    assert_status(
        &post(address, &serials, &format!("{LIST}/1"), &unchanged),
        303,
    );
}

#[test]
fn a_pattern_is_previewed_created_edited_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let form = request(address, "GET", &format!("{LIST}/nova"), &serials, "");
    assert_status(&form, 200);
    let token = csrf(&form);
    let mut fields = pattern_fields(&token, "0", "Estação e ano", "{Y} {X}");
    fields.push(("intent", "preview"));
    let preview = post(address, &serials, LIST, &fields);
    assert_status(&preview, 200);
    assert!(preview.contains(">Spring 2026</li>"), "{preview}");
    assert!(!request(address, "GET", LIST, &serials, "").contains("Estação e ano"));
    fields.pop();
    let saved = post(address, &serials, LIST, &fields);
    assert_status(&saved, 303);
    assert_eq!(location(&saved), "/equipe/periodicos/padroes?feito=salvo");
    let page = request(address, "GET", location(&saved), &serials, "");
    assert!(page.contains("Pattern saved."));
    assert!(page.contains(">Spring 2026</td>"));
    let url = format!("{LIST}/5");
    let edit = request(address, "GET", &url, &serials, "");
    assert!(edit.contains("name=\"part_slot\" value=\"y\""));
    assert!(edit.contains("<option value=\"season\" selected>"));
    // A stale form is refused; a fresh one saves.
    let stale = pattern_fields(&token, "0", "Estação e ano", "{X} / {Y}");
    let refused = post(address, &serials, &url, &stale);
    assert_status(&refused, 422);
    assert!(refused.contains("Someone changed this row meanwhile."));
    let fresh = pattern_fields(&token, "1", "Estação e ano", "{X} / {Y}");
    assert_status(&post(address, &serials, &url, &fresh), 303);
    assert!(request(address, "GET", LIST, &serials, "").contains(">2026 / Spring</td>"));
    let retired = post(
        address,
        &serials,
        &format!("{url}/acao"),
        &[("csrf", &token), ("action", "retire")],
    );
    let page = request(address, "GET", location(&retired), &serials, "");
    assert!(page.contains("Pattern retired."));
    let deleted = post(
        address,
        &serials,
        &format!("{url}/apagar"),
        &[("csrf", &token)],
    );
    let page = request(address, "GET", location(&deleted), &serials, "");
    assert!(page.contains("Pattern deleted."));
    assert_status(&request(address, "GET", &url, &serials, ""), 404);
}

#[test]
fn bad_formulas_and_counters_are_refused_next_to_their_field() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let serials = sign_in(address, "serials");
    let token = csrf(&request(address, "GET", LIST, &serials, ""));
    let fields = pattern_fields(&token, "0", "Sintético", "Vol. {x}");
    let refused = post(address, &serials, LIST, &fields);
    assert_status(&refused, 422);
    assert!(
        refused.contains("A text has {x} in braces, which Elzevir does not use."),
        "{refused}"
    );
    assert!(refused.contains("name=\"part_text\" value=\"Vol. {x}\""));
    // The formula names Z, whose numbers are empty: the refusal is on counter Z.
    let fields = pattern_fields(&token, "0", "Sintético", "{X}-{Z}");
    let refused = post(address, &serials, LIST, &fields);
    assert_status(&refused, 422);
    let counter_z = refused
        .split_once("name=\"part_slot\" value=\"z\"")
        .unwrap()
        .1;
    assert!(
        counter_z
            .split_once("</li>")
            .unwrap()
            .0
            .contains("This number needs")
    );
    let mut fields = pattern_fields(&token, "0", "Sintético", "{X}");
    fields.retain(|(name, _)| *name != "x_every");
    fields.push(("x_every", "0"));
    let refused = post(address, &serials, LIST, &fields);
    assert!(
        refused.contains("&#34;Every&#34; must be 1 or more."),
        "{refused}"
    );
    let fields = pattern_fields(&token, "0", "number", "{X}");
    assert_status(&post(address, &serials, LIST, &fields), 303);
    let fields = pattern_fields(&token, "0", "NUMBER", "{X}");
    let refused = post(address, &serials, LIST, &fields);
    assert!(refused.contains("Another row already has this name."));
}
