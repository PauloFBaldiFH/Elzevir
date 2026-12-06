// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the news and pages through the running server
//! (docs/specs/interface/news-and-pages.md, items 6 to 9).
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

/// A running server with its data folder, the editor's and the
/// cataloguer's sessions, and a form token of the editor.
struct Running {
    _data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    editor: String,
    cat: String,
    token: String,
}

fn running() -> Running {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let editor = sign_in(address, "editor");
    let cat = sign_in(address, "cat");
    let form = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        &editor,
        "",
    );
    assert_status(&form, 200);
    let token = csrf(&form);
    Running {
        _data: data,
        _server: server,
        address,
        editor,
        cat,
        token,
    }
}

#[test]
fn others_are_kept_out_and_a_refusal_keeps_what_was_typed() {
    let Running {
        address,
        editor,
        cat,
        token,
        ..
    } = &running();
    let (address, editor, cat, token) = (*address, editor.as_str(), cat.as_str(), token.as_str());
    // Without the news and pages permission, every page is refused.
    assert_status(&request(address, "GET", "/equipe/conteudo", cat, ""), 403);
    assert_status(
        &request(address, "GET", "/equipe/conteudo/nova?kind=news", cat, ""),
        403,
    );
    let cat_csrf = csrf(&request(address, "GET", "/equipe/mural/nova", cat, ""));
    assert_status(
        &post(
            address,
            cat,
            "/equipe/conteudo/previa",
            &[("csrf", &cat_csrf), ("text", "x")],
        ),
        403,
    );
    assert_status(&request(address, "GET", "/equipe/conteudo", "", ""), 303);

    let empty = request(address, "GET", "/equipe/conteudo", editor, "");
    assert_status(&empty, 200);
    assert!(empty.contains("No news yet"), "{empty}");
    assert!(empty.contains("No pages yet"), "{empty}");
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/conteudo/nova?kind=slip",
            editor,
            "",
        ),
        400,
    );
    let form = request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        editor,
        "",
    );
    assert_status(&form, 200);
    assert!(
        form.contains("name=\"published\" type=\"date\" required"),
        "{form}"
    );

    // A refusal keeps what was typed.
    let early = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "news"),
            ("title", "Recesso de fim de ano"),
            ("text", "Fechados de **24 a 26**."),
            ("audience", "opac"),
            ("published", "2026-12-20"),
            ("expires", "2026-12-10"),
        ],
    );
    assert_status(&early, 422);
    assert!(
        early.contains("The expiry cannot come before the publication."),
        "{early}"
    );
    assert!(early.contains("value=\"Recesso de fim de ano\""), "{early}");
    assert_status(
        &post(
            address,
            editor,
            "/equipe/conteudo",
            &[("csrf", "forged"), ("kind", "news"), ("title", "x")],
        ),
        403,
    );
}

#[test]
fn news_and_pages_are_listed_in_order_and_previewed_safely() {
    let Running {
        address,
        editor,
        token,
        ..
    } = &running();
    let (address, editor, token) = (*address, editor.as_str(), token.as_str());
    let news = |title: &str, published: &str, expires: &str| {
        post(
            address,
            editor,
            "/equipe/conteudo",
            &[
                ("csrf", token),
                ("kind", "news"),
                ("title", title),
                ("text", "Fechados de **24 a 26**."),
                ("audience", "both"),
                ("published", published),
                ("expires", expires),
            ],
        )
    };
    let saved = news("Recesso de fim de ano", "2026-12-20", "2027-01-05");
    assert_status(&saved, 303);
    assert!(
        saved.contains("location: /equipe/conteudo?feito=salvo"),
        "{saved}"
    );
    assert_status(&news("Feira do livro", "2099-05-01", ""), 303);
    assert_status(&news("Inventário de 2000", "2000-01-01", "2000-01-02"), 303);
    let page = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "page"),
            ("title", "Regras de empréstimo"),
            ("text", "## Prazos\n\n- 14 dias"),
            ("audience", "opac"),
            ("position", "1"),
            ("published", "2026-12-20"),
        ],
    );
    assert_status(&page, 303);

    let list = request(address, "GET", "/equipe/conteudo?feito=salvo", editor, "");
    assert!(list.contains(">Saved.<"), "{list}");
    assert!(list.contains("status-scheduled\">Scheduled<"), "{list}");
    assert!(list.contains("status-expired\">Expired<"), "{list}");
    assert!(list.contains("OPAC and staff interface"), "{list}");
    assert!(list.contains("Regras de empréstimo"), "{list}");
    assert!(!list.contains("No pages yet"), "{list}");
    // The scheduled news item comes before the older ones.
    let feira = list.find("Feira do livro").unwrap();
    let recesso = list.find("Recesso de fim de ano").unwrap();
    assert!(feira < recesso, "{list}");

    // The preview renders the Markdown safely and stores nothing.
    let preview = post(
        address,
        editor,
        "/equipe/conteudo/previa",
        &[
            ("csrf", token),
            ("title", "Teste"),
            (
                "text",
                "<script>alert(1)</script>\n\n[x](javascript:alert(1)) **ok**",
            ),
        ],
    );
    assert_status(&preview, 200);
    assert!(!preview.contains("<script"), "{preview}");
    assert!(preview.contains("&lt;script&gt;"), "{preview}");
    assert!(!preview.contains("javascript:"), "{preview}");
    assert!(preview.contains("<strong>ok</strong>"), "{preview}");
}

#[test]
fn a_stale_edit_or_removal_is_refused() {
    let Running {
        address,
        editor,
        token,
        ..
    } = &running();
    let (address, editor, token) = (*address, editor.as_str(), token.as_str());
    let saved = post(
        address,
        editor,
        "/equipe/conteudo",
        &[
            ("csrf", token),
            ("kind", "news"),
            ("title", "Recesso de fim de ano"),
            ("text", "Fechados de **24 a 26**."),
            ("audience", "both"),
            ("published", "2026-12-20"),
        ],
    );
    assert_status(&saved, 303);

    // An edit with an old version is refused, and the form takes the stored version.
    let edit = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert_status(&edit, 200);
    assert!(edit.contains("Edit news item"), "{edit}");
    let rewrite = |row_version: &str| {
        post(
            address,
            editor,
            "/equipe/conteudo/1",
            &[
                ("csrf", token),
                ("kind", "page"),
                ("row_version", row_version),
                ("title", "Recesso de 2026"),
                ("text", "Fechados."),
                ("audience", "opac"),
                ("published", "2026-12-20"),
            ],
        )
    };
    assert_status(&rewrite("1"), 303);
    let stale = rewrite("1");
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this meanwhile."), "{stale}");
    assert!(
        stale.contains("name=\"row_version\" value=\"2\""),
        "{stale}"
    );
    // It stays a news item: a stored content keeps its kind.
    let renamed = request(address, "GET", "/equipe/conteudo/1", editor, "");
    assert!(renamed.contains("value=\"Recesso de 2026\""), "{renamed}");
    assert!(renamed.contains("name=\"published\""), "{renamed}");

    let remove = |row_version: &str| {
        post(
            address,
            editor,
            "/equipe/conteudo/1/remover",
            &[("csrf", token), ("row_version", row_version)],
        )
    };
    let refused = remove("1");
    assert_status(&refused, 303);
    assert!(
        refused.contains("location: /equipe/conteudo/1"),
        "{refused}"
    );
    let removed = remove("2");
    assert!(
        removed.contains("location: /equipe/conteudo?feito=removido"),
        "{removed}"
    );
    assert_status(&remove("2"), 404);
    assert_status(
        &request(address, "GET", "/equipe/conteudo/1", editor, ""),
        404,
    );
    assert!(!request(address, "GET", "/equipe/conteudo", editor, "").contains("Recesso de 2026"));
}
