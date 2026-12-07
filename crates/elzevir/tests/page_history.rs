// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a page through the running server
//! (docs/specs/interface/page-builder.md, item 35): each save keeps the words before,
//! the form lists them, and a version is viewed or put back into the form.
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

/// An editor of news and pages and a cataloguer without that permission.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("editor", Permission::NewsAndPages),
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

fn get(address: SocketAddr, session: &str, path: &str) -> String {
    request(address, "GET", path, session, "")
}

#[test]
fn an_earlier_version_is_listed_viewed_and_put_back_into_the_form() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let editor = sign_in(address, "editor");
    let token = csrf(&get(address, &editor, "/equipe/conteudo/nova?kind=page"));
    let send = |path: &str, fields: &[(&str, &str)]| {
        let mut all = vec![
            ("csrf", token.as_str()),
            ("kind", "page"),
            ("audience", "opac"),
        ];
        all.extend_from_slice(fields);
        post(address, &editor, path, &all)
    };
    let created = send(
        "/equipe/conteudo",
        &[("title", "Horário"), ("text", "Das 8h às 18h.")],
    );
    assert_status(&created, 303);
    let form = get(address, &editor, "/equipe/conteudo/1");
    assert!(!form.contains("content-history"), "{form}");
    // Two saves keep the two earlier versions, the first in Markdown.
    for (row_version, text) in [("1", "Das 9h às 17h."), ("2", "Fechado no feriado.")] {
        let saved = send(
            "/equipe/conteudo/1",
            &[
                ("row_version", row_version),
                ("title", "Horário de funcionamento"),
                ("format", "blocks"),
                ("block-1-type", "text"),
                ("block-1-text", text),
            ],
        );
        assert_status(&saved, 303);
    }
    let form = get(address, &editor, "/equipe/conteudo/1");
    assert!(form.contains("Earlier versions (2)"), "{form}");
    let newest = form.find("/equipe/conteudo/1/versoes/2\"").unwrap();
    let oldest = form.find("/equipe/conteudo/1/versoes/1\"").unwrap();
    assert!(newest < oldest, "newest first: {form}");
    assert!(
        form.contains("href=\"/equipe/conteudo/1?versao=1\""),
        "{form}"
    );
    assert!(
        form.contains("<span class=\"muted\">editor</span>"),
        "{form}"
    );

    // "View" draws the version as readers would see it, saying it is not the current one.
    let viewed = get(address, &editor, "/equipe/conteudo/1/versoes/1");
    assert_status(&viewed, 200);
    assert!(viewed.contains("Das 8h às 18h."), "{viewed}");
    assert!(viewed.contains("Earlier version, saved on"), "{viewed}");
    assert!(!viewed.contains("Fechado no feriado."), "{viewed}");
    let viewed = get(address, &editor, "/equipe/conteudo/1/versoes/2");
    assert!(viewed.contains("Das 9h às 17h."), "{viewed}");

    // "Restore" opens the form with the version's words and the current row version;
    // nothing changes until it is saved.
    let restored = get(address, &editor, "/equipe/conteudo/1?versao=1");
    assert_status(&restored, 200);
    assert!(
        restored.contains("is in the form. Save to keep it"),
        "{restored}"
    );
    assert!(
        restored
            .contains("name=\"title\" type=\"text\" maxlength=\"250\" required value=\"Horário\""),
        "{restored}"
    );
    assert!(
        restored.contains(">Das 8h às 18h.</textarea>"),
        "{restored}"
    );
    assert!(
        restored.contains("name=\"row_version\" value=\"3\""),
        "{restored}"
    );
    assert!(!restored.contains("block-1-text"), "{restored}");
    let current = get(address, &editor, "/equipe/conteudo/1/ver");
    assert!(current.contains("Fechado no feriado."), "{current}");
    assert!(!current.contains("Das 8h às 18h."), "{current}");
    let saved = send(
        "/equipe/conteudo/1",
        &[
            ("row_version", "3"),
            ("title", "Horário"),
            ("format", "markdown"),
            ("text", "Das 8h às 18h."),
        ],
    );
    assert_status(&saved, 303);
    let form = get(address, &editor, "/equipe/conteudo/1");
    assert!(form.contains("Earlier versions (3)"), "{form}");
    assert!(form.contains(">Das 8h às 18h.</textarea>"), "{form}");
}

fn page<'a>(title: &'a str, text: &'a str) -> [(&'a str, &'a str); 3] {
    [("kind", "page"), ("title", title), ("text", text)]
}

#[test]
fn a_version_of_another_page_or_of_news_is_not_found_and_others_are_kept_out() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let editor = sign_in(address, "editor");
    let cat = sign_in(address, "cat");
    let token = csrf(&get(address, &editor, "/equipe/conteudo/nova?kind=page"));
    let send = |path: &str, fields: &[(&str, &str)]| {
        let mut all = vec![("csrf", token.as_str()), ("audience", "opac")];
        all.extend_from_slice(fields);
        post(address, &editor, path, &all)
    };
    assert_status(&send("/equipe/conteudo", &page("Horário", "Das 8h.")), 303);
    assert_status(
        &send("/equipe/conteudo", &page("Regras", "Sem comida.")),
        303,
    );
    let mut edit = page("Horário", "Das 9h.").to_vec();
    edit.push(("row_version", "1"));
    assert_status(&send("/equipe/conteudo/1", &edit), 303);
    let news = [
        ("kind", "news"),
        ("title", "Feriado"),
        ("text", "Fechado."),
        ("published", "2026-12-01"),
    ];
    assert_status(&send("/equipe/conteudo", &news), 303);

    assert_status(&get(address, &editor, "/equipe/conteudo/1/versoes/1"), 200);
    for path in [
        "/equipe/conteudo/2/versoes/1",
        "/equipe/conteudo/1/versoes/99",
        "/equipe/conteudo/2?versao=1",
        "/equipe/conteudo/3?versao=1",
        "/equipe/conteudo/3/versoes/1",
        "/equipe/conteudo/99/versoes/1",
    ] {
        assert_status(&get(address, &editor, path), 404);
    }
    assert_status(&get(address, &cat, "/equipe/conteudo/1/versoes/1"), 403);
    assert_status(&get(address, "", "/equipe/conteudo/1/versoes/1"), 303);
}
