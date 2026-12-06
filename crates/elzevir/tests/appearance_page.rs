// SPDX-License-Identifier: GPL-3.0-or-later
//! The appearance page through the running server, and the brand every page shows
//! (docs/specs/interface/appearance.md, items 1 to 7).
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

/// An administrator and an editor of news and pages, who has no administration.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("admin", Permission::Administration),
        ("editor", Permission::NewsAndPages),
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

const BOUNDARY: &str = "elzevir-logo-boundary";

/// Sends `body` as it is and answers the whole response as bytes.
fn raw(address: SocketAddr, head: &str, body: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(stream, "{head}Content-Length: {}\r\n\r\n", body.len()).unwrap();
    stream.write_all(body).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    response
}

/// Sends `image` as the logo in `session` with `csrf`; answers the whole response.
fn upload(address: SocketAddr, session: &str, csrf: &str, image: &[u8]) -> String {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"foto.png\"\r\n\
         Content-Type: image/svg+xml\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(image);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let head = format!(
        "POST /equipe/admin/aparencia/logo HTTP/1.0\r\nHost: localhost\r\n{session}\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n"
    );
    String::from_utf8_lossy(&raw(address, &head, &body)).into_owned()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01";

const PAGE: &str = "/equipe/admin/aparencia";

/// Posts the appearance form with `version`, `name` and `accent`.
fn save(
    address: SocketAddr,
    session: &str,
    token: &str,
    version: &str,
    name: &str,
    accent: &str,
) -> String {
    let fields = [
        ("csrf", token),
        ("row_version", version),
        ("name", name),
        ("accent", accent),
    ];
    post(address, session, PAGE, &fields)
}

#[test]
fn only_administrators_change_the_appearance() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    assert_status(&request(address, "GET", PAGE, "", ""), 303);
    assert_status(&request(address, "GET", PAGE, &editor, ""), 403);
    let form = request(address, "GET", PAGE, &admin, "");
    assert_status(&form, 200);
    // The editor's own token does not open the door (edge case 6).
    let editor_token = csrf(&request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        &editor,
        "",
    ));
    let fields = [
        ("csrf", editor_token.as_str()),
        ("row_version", "1"),
        ("name", "X"),
        ("accent", "blue"),
    ];
    assert_status(&post(address, &editor, PAGE, &fields), 403);
    assert_status(&upload(address, &editor, &editor_token, PNG), 403);
    assert_status(
        &post(
            address,
            &editor,
            &format!("{PAGE}/logo/remover"),
            &[("csrf", &editor_token)],
        ),
        403,
    );
    // The administration menu links the page for the administrator only.
    let bar = |session: &str| request(address, "GET", "/equipe/barra?escopo=acervo", session, "");
    assert!(bar(&admin).contains(PAGE));
    assert!(!bar(&editor).contains(PAGE));
    // A forged token is refused.
    let forged = [
        ("csrf", "forged"),
        ("row_version", "1"),
        ("name", "X"),
        ("accent", "blue"),
    ];
    assert_status(&post(address, &admin, PAGE, &forged), 403);
    assert!(form.contains("value=\"teal\" checked"), "{form}");
}

#[test]
fn the_name_and_accent_show_on_every_page_and_a_refusal_keeps_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    // Elzevir's own brand before anything is set.
    let home = request(address, "GET", "/", "", "");
    assert!(home.contains("data-accent=\"teal\""), "{home}");
    assert!(home.contains("elzevir-mark.svg"), "{home}");

    // A name too long and an accent off the list are refused, keeping what was typed
    // (edge case 1).
    let long = "B".repeat(81);
    let refused = save(address, &admin, &token, "1", &long, "blue");
    assert_status(&refused, 422);
    assert!(refused.contains("more than 80 characters"), "{refused}");
    assert!(refused.contains(&long));
    assert!(refused.contains("value=\"blue\" checked"), "{refused}");
    let refused = save(address, &admin, &token, "1", "X", "pink");
    assert_status(&refused, 422);
    assert!(refused.contains("Pick a color from the list"), "{refused}");

    let name = "Biblioteca <script>alert(1)</script> Exemplo";
    let saved = save(address, &admin, &token, "1", name, "indigo");
    assert_status(&saved, 303);
    assert!(
        saved.contains("location: /equipe/admin/aparencia?feito=salvo"),
        "{saved}"
    );
    let home = request(address, "GET", "/", "", "");
    assert!(home.contains("data-accent=\"indigo\""), "{home}");
    let escaped = "Biblioteca &#60;script&#62;alert(1)&#60;/script&#62; Exemplo";
    assert!(
        home.contains(&format!("<span class=\"brand-name\">{escaped}</span>")),
        "{home}"
    );
    assert!(home.contains(&format!("· {escaped}</title>")), "{home}");
    assert!(!home.contains("<script>alert(1)"));
    // The staff pages carry the name but not the accent (item 2).
    let staff = request(address, "GET", "/equipe", &admin, "");
    assert!(staff.contains(escaped), "{staff}");
    assert!(!staff.contains("data-accent=\"indigo\""), "{staff}");

    // A form read before the save is refused as stale (edge case 3).
    let stale = save(address, &admin, &token, "1", "Outra", "rose");
    assert_status(&stale, 422);
    assert!(
        stale.contains("Someone changed the appearance meanwhile"),
        "{stale}"
    );
    assert!(
        stale.contains("name=\"row_version\" value=\"2\""),
        "{stale}"
    );
    // An empty name brings Elzevir's name back.
    let cleared = save(address, &admin, &token, "2", "  ", "indigo");
    assert_status(&cleared, 303);
    let home = request(address, "GET", "/", "", "");
    assert!(!home.contains("brand-name"), "{home}");
    assert!(home.contains("· Elzevir</title>"), "{home}");
}

#[test]
fn the_logo_is_checked_by_its_bytes_and_becomes_the_bar_and_tab_image() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    let svg = upload(address, &admin, &token, b"<svg onload=\"alert(1)\"/>");
    assert_status(&svg, 422);
    assert!(svg.contains("PNG, JPEG, GIF or WebP"), "{svg}");
    let mut big = PNG.to_vec();
    big.resize(1024 * 1024 + 1, 0);
    let too_big = upload(address, &admin, &token, &big);
    assert_status(&too_big, 413);
    assert!(too_big.contains("larger than 1 MiB"), "{too_big}");
    assert_status(&upload(address, &admin, "forged", PNG), 403);

    let sent = upload(address, &admin, &token, PNG);
    assert_status(&sent, 303);
    assert!(
        sent.contains("location: /equipe/admin/aparencia?feito=logo"),
        "{sent}"
    );
    let home = request(address, "GET", "/", "", "");
    assert!(
        home.contains("<img class=\"brand-logo\" src=\"/media/1\" alt=\"Elzevir\">"),
        "{home}"
    );
    assert!(
        home.contains("<link rel=\"icon\" href=\"/media/1\">"),
        "{home}"
    );
    assert!(!home.contains("brand-crab"), "{home}");
    let served = raw(address, "GET /media/1 HTTP/1.0\r\nHost: localhost\r\n", b"");
    assert!(served.starts_with(b"HTTP/1.0 200 ") && served.ends_with(PNG));

    let removed = post(
        address,
        &admin,
        &format!("{PAGE}/logo/remover"),
        &[("csrf", &token)],
    );
    assert_status(&removed, 303);
    let home = request(address, "GET", "/", "", "");
    assert!(home.contains("elzevir-mark.svg"), "{home}");
    assert!(!home.contains("brand-logo"), "{home}");
}
