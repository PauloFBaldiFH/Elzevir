// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff pages of the library's lists, and adding to them from the catalog, through
//! the running server (docs/specs/opac/lists.md, items 9 to 11).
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

/// A librarian with the library lists permission, a cataloguer without it, and three
/// fictional records with a copy each; the atlas is hidden from the OPAC.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("lists", Permission::PublicLists),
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
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO branches (id, name) VALUES (1, 'Central') ON CONFLICT (id) DO NOTHING;
             INSERT INTO circulation_policies (id, name) VALUES (40, 'Normal');
             INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'A fictional atlas'),
                                                 (3, 'Fictional poems');
             INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'A fictional novel'),
                                                              (20, 2, 'A fictional atlas'),
                                                              (30, 3, 'Fictional poems');
             UPDATE instances SET opac_hidden = 1 WHERE id = 20;
             INSERT INTO items (instance_id, barcode, home_branch, holding_branch, policy_id)
                 VALUES (10, 'B-10', 1, 1, 40), (20, 'B-20', 1, 1, 40), (30, 'B-30', 1, 1, 40);",
        )
        .unwrap();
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

/// The `Location:` of a redirect.
fn location(response: &str) -> String {
    response
        .lines()
        .find(|line| line.to_ascii_lowercase().starts_with("location: "))
        .and_then(|line| line.split_once(": "))
        .unwrap()
        .1
        .trim()
        .to_owned()
}

fn body(response: &str) -> &str {
    response.split_once("\r\n\r\n").unwrap().1
}

const LISTS: &str = "/equipe/listas";

/// Signs in with the permission and creates "Summer reading"; the session, its form token
/// and the list's page.
fn new_list(address: SocketAddr) -> (String, String, String) {
    let session = sign_in(address, "lists");
    let token = csrf(&request(address, "GET", LISTS, &session, ""));
    let created = post(
        address,
        &session,
        LISTS,
        &[
            ("csrf", &token),
            ("name", "Summer reading"),
            ("sort", "title"),
        ],
    );
    assert_status(&created, 303);
    let saved = location(&created);
    let page = request(address, "GET", &saved, &session, "");
    assert!(body(&page).contains("Only staff see this list."), "{page}");
    assert!(body(&page).contains("No titles"));
    let list = saved.split_once('?').unwrap().0.to_owned();
    (session, token, list)
}

#[test]
fn only_staff_with_the_permission_keep_lists_and_a_list_needs_a_name() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address) = start(dir.path());
    let cataloguer = sign_in(address, "cat");
    assert_status(&request(address, "GET", LISTS, &cataloguer, ""), 403);
    let session = sign_in(address, "lists");
    let page = request(address, "GET", LISTS, &session, "");
    assert_status(&page, 200);
    assert!(
        body(&page).contains("The library has no lists yet."),
        "{page}"
    );
    let token = csrf(&page);
    let nameless = post(
        address,
        &session,
        LISTS,
        &[("csrf", &token), ("name", "  "), ("sort", "title")],
    );
    assert_status(&nameless, 422);
    assert!(body(&nameless).contains("The list needs a name."));
    assert_status(
        &post(
            address,
            &session,
            LISTS,
            &[("csrf", &token), ("name", "X"), ("sort", "?")],
        ),
        400,
    );
    assert_status(
        &post(
            address,
            &session,
            LISTS,
            &[("csrf", "wrong"), ("name", "X"), ("sort", "title")],
        ),
        403,
    );
    let (_, _, list) = new_list(address);
    assert_status(
        &post(
            address,
            &session,
            &list,
            &[("csrf", "wrong"), ("acao", "publicar"), ("published", "0")],
        ),
        403,
    );
    assert_status(
        &post(
            address,
            &session,
            &list,
            &[("csrf", &token), ("acao", "renomear")],
        ),
        400,
    );
    assert_status(
        &post(
            address,
            &session,
            "/equipe/listas/999",
            &[("csrf", &token), ("acao", "publicar"), ("published", "0")],
        ),
        404,
    );
}

#[test]
fn staff_fill_publish_rename_empty_and_delete_a_library_list() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address) = start(dir.path());
    let (session, token, list) = new_list(address);
    assert!(!body(&request(address, "GET", "/", "", "")).contains("href=\"/listas\""));

    let added = post(
        address,
        &session,
        &list,
        &[
            ("csrf", &token),
            ("acao", "adicionar"),
            ("codigos", "B-10\nB-20 NOPE"),
        ],
    );
    assert_status(&added, 422);
    let html = body(&added);
    assert!(html.contains("No copy has these barcodes: NOPE."), "{html}");
    assert!(html.contains("A fictional novel") && html.contains("A fictional atlas"));
    assert!(html.contains("Hidden from the OPAC"), "the atlas is marked");
    assert!(html.contains("2 titles"));

    for fields in [
        [("acao", "publicar"), ("published", "1"), ("", "")],
        [
            ("acao", "dados"),
            ("name", "Leituras de verão"),
            ("sort", "added"),
        ],
        [("acao", "remover"), ("registro", "20"), ("", "")],
    ] {
        let mut all = vec![("csrf", token.as_str())];
        all.extend(fields.iter().filter(|(name, _)| !name.is_empty()));
        assert_status(&post(address, &session, &list, &all), 303);
    }
    let page = request(address, "GET", &list, &session, "");
    let html = body(&page);
    let number = list.rsplit('/').next().unwrap();
    assert!(html.contains(&format!("/listas/{number}")), "{html}");
    assert!(
        html.contains("1 title") && !html.contains("A fictional atlas"),
        "{html}"
    );
    let lists = body(&request(address, "GET", LISTS, &session, "")).to_owned();
    assert!(
        lists.contains("Leituras de verão") && lists.contains("Published"),
        "{lists}"
    );
    assert!(lists.contains("Date added, newest first"), "{lists}");

    // The OPAC bar links to the lists while one is published (item 12).
    let opac_link = "href=\"/listas\"";
    assert!(body(&request(address, "GET", "/", "", "")).contains(opac_link));
    let deleted = post(
        address,
        &session,
        &format!("{list}/apagar"),
        &[("csrf", &token)],
    );
    assert_status(&deleted, 303);
    let after = request(address, "GET", &location(&deleted), &session, "");
    assert!(body(&after).contains("was deleted"), "{after}");
    assert_status(&request(address, "GET", &list, &session, ""), 404);
    assert!(!body(&request(address, "GET", "/", "", "")).contains(opac_link));
}

/// Posts `json` to the adding endpoint with the form token `token`.
fn join(address: SocketAddr, session: &str, token: &str, json: &str) -> String {
    let headers = format!("{session}Content-Type: application/json\r\nx-elzevir-csrf: {token}\r\n");
    request(address, "POST", "/equipe/listas/juntar", &headers, json)
}

/// The JSON answer of the adding endpoint.
fn answer(response: &str) -> serde_json::Value {
    serde_json::from_str(body(response)).unwrap()
}

/// The page's form token, which the catalog's script sends in a header.
fn page_token(page: &str) -> String {
    page.split_once("data-csrf=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

#[test]
fn only_staff_with_the_permission_see_the_catalog_adding() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address) = start(dir.path());
    let cataloguer = sign_in(address, "cat");
    let catalog = request(address, "GET", "/equipe/acervo", &cataloguer, "");
    assert_status(&catalog, 200);
    assert!(!body(&catalog).contains("data-action=\"library-list\""));
    assert!(!body(&catalog).contains("elzevir-library-lists.js"));
    assert_status(
        &request(address, "GET", "/equipe/listas/escolha", &cataloguer, ""),
        403,
    );
    let token = page_token(&catalog);
    let refused = join(
        address,
        &cataloguer,
        &token,
        r#"{"name":"X","instance":10}"#,
    );
    assert_status(&refused, 403);

    let session = sign_in(address, "lists");
    let catalog = request(address, "GET", "/equipe/acervo", &session, "");
    let html = body(&catalog);
    assert!(html.contains("class=\"selection-library-list\""), "{html}");
    assert!(
        html.contains("data-action=\"library-list\" data-instance=\"10\""),
        "{html}"
    );
    let dialog = request(address, "GET", "/equipe/listas/escolha", &session, "");
    assert_status(&dialog, 200);
    assert!(body(&dialog).contains("<option value=\"new\">New list…</option>"));
    assert!(body(&dialog).contains("<label class=\"library-list-join-name\">"));
    let wrong = join(address, &session, "wrong", r#"{"name":"X","instance":10}"#);
    assert_status(&wrong, 403);
}

#[test]
fn a_card_or_the_selection_joins_a_new_or_an_existing_list() {
    let dir = tempfile::tempdir().unwrap();
    library(dir.path());
    let (_server, address) = start(dir.path());
    let session = sign_in(address, "lists");
    let token = page_token(&request(address, "GET", "/equipe/acervo", &session, ""));

    let nameless = join(address, &session, &token, r#"{"name":" ","instance":10}"#);
    assert_status(&nameless, 422);
    assert_eq!(answer(&nameless)["message"], "The list needs a name.");
    assert_status(&join(address, &session, &token, "{}"), 400);

    let created = join(
        address,
        &session,
        &token,
        r#"{"name":"New arrivals","instance":10}"#,
    );
    assert_status(&created, 200);
    let created = answer(&created);
    assert_eq!(
        created["message"],
        "The list \"New arrivals\" now has one title."
    );
    let url = created["url"].as_str().unwrap().to_owned();
    let number = url.rsplit('/').next().unwrap().to_owned();

    // The novel is in the list already; only the poems join it.
    let added = join(
        address,
        &session,
        &token,
        &format!(r#"{{"list":{number},"heads":["w3","w1"]}}"#),
    );
    assert_status(&added, 200);
    assert_eq!(
        answer(&added)["message"],
        "The list \"New arrivals\" now has 2 titles."
    );
    let picked = join(
        address,
        &session,
        &token,
        r#"{"name":"Picked","heads":["w3","w2","w1"]}"#,
    );
    assert_status(&picked, 200);
    let gone = join(address, &session, &token, r#"{"list":999,"instance":10}"#);
    assert_status(&gone, 422);
    assert_eq!(answer(&gone)["message"], "This list no longer exists.");
    let unknown = join(
        address,
        &session,
        &token,
        &format!(r#"{{"list":{number},"instance":77}}"#),
    );
    assert_status(&unknown, 422);

    // A new list stays out of the OPAC; the selection keeps the listing's order.
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let order: Vec<(String, i64, bool)> = db
        .prepare(
            "SELECT l.name, e.instance_id, l.published FROM record_list_entries e
             JOIN record_lists l ON l.id = e.list_id ORDER BY l.id, e.id",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let arrivals = "New arrivals".to_owned();
    let picked = "Picked".to_owned();
    assert_eq!(
        order,
        [
            (arrivals.clone(), 10, false),
            (arrivals, 30, false),
            (picked.clone(), 30, false),
            (picked.clone(), 20, false),
            (picked, 10, false),
        ]
    );
    let dialog = body(&request(
        address,
        "GET",
        "/equipe/listas/escolha",
        &session,
        "",
    ))
    .to_owned();
    assert!(
        dialog.contains(&format!("<option value=\"{number}\">New arrivals</option>")),
        "{dialog}"
    );
    assert!(dialog.contains("<label class=\"library-list-join-name\" hidden>"));
}
