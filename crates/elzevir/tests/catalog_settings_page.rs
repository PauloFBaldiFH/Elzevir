// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog settings page through the running server, and the automatic barcodes the
//! Items grid then gives (docs/specs/catalog/automatic-barcodes.md, items 6, 8, 16 and 17).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

mod index_ready;

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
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
            index_ready::wait(&path);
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

/// An administrator, an editor of news and pages, who has no administration, and a
/// chief who administers and catalogues.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("admin", vec![Permission::CatalogPolicy]),
        ("editor", vec![Permission::NewsAndPages]),
        (
            "chief",
            vec![Permission::CatalogPolicy, Permission::Cataloguing],
        ),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: permissions
                    .into_iter()
                    .chain([Permission::StaffInterface])
                    .collect(),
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

const PAGE: &str = "/equipe/admin/catalogo";

fn save(address: SocketAddr, session: &str, token: &str, version: &str, format: &str) -> String {
    let fields = [
        ("csrf", token),
        ("row_version", version),
        ("auto_barcode", format),
    ];
    post(address, session, PAGE, &fields)
}

/// The value of the format radio that is checked.
fn checked(page: &str) -> &str {
    page.split("name=\"auto_barcode\" value=\"")
        .skip(1)
        .find_map(|rest| {
            let (value, after) = rest.split_once('"')?;
            after.starts_with(" checked").then_some(value)
        })
        .unwrap()
}

#[test]
fn only_administrators_choose_the_barcode_format() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    assert_status(&request(address, "GET", PAGE, "", ""), 303);
    assert_status(&request(address, "GET", PAGE, &editor, ""), 403);
    // The Administration hub page offers the page to administrators only.
    let editor_bar = request(address, "GET", "/equipe/admin", &editor, "");
    assert!(!editor_bar.contains("href=\"/equipe/admin/catalogo\""));
    let admin_bar = request(address, "GET", "/equipe/admin", &admin, "");
    assert!(
        admin_bar.contains("href=\"/equipe/admin/catalogo\""),
        "{admin_bar}"
    );

    let form = request(address, "GET", PAGE, &admin, "");
    assert_status(&form, 200);
    // Nothing saved yet: the file's format, off by default, with the note that says so.
    assert_eq!(checked(&form), "off");
    assert!(form.contains("role=\"note\""));
    for format in ["off", "incremental", "annual", "branch_year_month", "ean13"] {
        assert!(form.contains(&format!("value=\"{format}\"")), "{format}");
    }
    // An empty catalog: incremental starts at 1 and the branch format needs a prefix.
    assert!(form.contains(": 1</span>"), "{form}");
    assert!(form.contains("barcode-format-warns"));
    let token = csrf(&form);
    // The page of the whole configuration says the format in force, and where it comes from
    // (library-configuration.md, item 7).
    let configured = |said: &str| {
        let page = "/equipe/admin/configuracao?busca=auto_barcode";
        let page = request(address, "GET", page, &admin, "");
        assert!(page.contains(said), "{said}: {page}");
        assert!(page.contains("href=\"/equipe/admin/catalogo\""), "{page}");
    };
    configured("off, Elzevir&#39;s default");

    assert_status(&save(address, &admin, "wrong", "1", "annual"), 403);
    assert_status(&save(address, &editor, &token, "1", "annual"), 403);
    assert_status(&save(address, &admin, &token, "1", "yearly"), 422);
    let saved = save(address, &admin, &token, "1", "annual");
    assert_status(&saved, 303);
    assert!(
        saved.contains("location: /equipe/admin/catalogo?feito=salvo"),
        "{saved}"
    );
    let form = request(
        address,
        "GET",
        "/equipe/admin/catalogo?feito=salvo",
        &admin,
        "",
    );
    assert_eq!(checked(&form), "annual");
    assert!(!form.contains("role=\"note\""));
    assert!(form.contains("role=\"status\""));

    // Edge case 12: a form read before that save is refused, its choice kept.
    let stale = save(address, &admin, &token, "1", "ean13");
    assert_status(&stale, 422);
    assert_eq!(checked(&stale), "ean13");
    assert!(stale.contains("name=\"row_version\" value=\"2\""));
    assert_status(&save(address, &admin, &token, "2", "ean13"), 303);
    let form = request(address, "GET", PAGE, &admin, "");
    assert_eq!(checked(&form), "ean13");
    configured("EAN-13, saved by the library on its page");
}

const BRANCHES: &str = "/equipe/admin/cadastros";
const TO_BRANCHES: &str = "href=\"/equipe/admin/cadastros#registry-branches\"";

/// The id of the branch named `name` on the registries page.
fn branch_id(page: &str, name: &str) -> String {
    page.split("id=\"branch-")
        .skip(1)
        .find_map(|rest| {
            let (id, after) = rest.split_once('"')?;
            let (article, _) = after.split_once("</article>")?;
            article
                .contains(&format!("value=\"{name}\""))
                .then(|| id.to_owned())
        })
        .unwrap()
}

fn prefix(address: SocketAddr, session: &str, token: &str, id: &str, typed: &str) -> String {
    post(
        address,
        session,
        BRANCHES,
        &[
            ("csrf", token),
            ("action", "prefix"),
            ("list", "branches"),
            ("id", id),
            ("barcode_prefix", typed),
        ],
    )
}

#[test]
fn branch_prefixes_are_typed_on_the_registries_and_preview_the_branch_format() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let chief = sign_in(address, "chief");
    // No prefix yet: the link to the branches only for who can open them.
    let form = request(address, "GET", PAGE, &chief, "");
    assert!(form.contains(TO_BRANCHES), "{form}");
    assert!(!request(address, "GET", PAGE, &admin, "").contains(TO_BRANCHES));

    let token = csrf(&form);
    for name in ["Biblioteca Norte", "Biblioteca Central"] {
        let created = post(
            address,
            &chief,
            BRANCHES,
            &[
                ("csrf", &token),
                ("action", "create"),
                ("list", "branches"),
                ("name", name),
            ],
        );
        assert_status(&created, 303);
    }
    let registries = request(address, "GET", BRANCHES, &chief, "");
    assert!(
        registries.contains("name=\"barcode_prefix\""),
        "{registries}"
    );
    let north = branch_id(&registries, "Biblioteca Norte");
    let central = branch_id(&registries, "Biblioteca Central");
    assert_status(&prefix(address, &chief, &token, &north, "NOR-TE"), 422);
    let saved = prefix(address, &chief, &token, &north, " norte ");
    assert_status(&saved, 303);
    assert!(saved.contains(&format!("#branch-{north}")), "{saved}");
    assert_status(&prefix(address, &chief, &token, &central, "NORTE"), 409);
    // Administration without cataloguing cannot type one.
    let admin_token = csrf(&request(address, "GET", PAGE, &admin, ""));
    assert_status(
        &prefix(address, &admin, &admin_token, &central, "CENTRO"),
        403,
    );
    let registries = request(address, "GET", BRANCHES, &chief, "");
    assert!(registries.contains("name=\"barcode_prefix\" value=\"norte\""));

    // The preview names the first prefixed branch and counts from its prefix.
    let form = request(address, "GET", PAGE, &chief, "");
    assert!(form.contains("Biblioteca Norte: norte"), "{form}");
    assert!(!form.contains(TO_BRANCHES));
    assert!(!form.contains("barcode-format-warns"));
}

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

/// The staff accounts and a catalog whose only barcode is `41`; returns the first Item's
/// Instance and its home branch, holding branch and policy ids.
fn catalog(data: &Path) -> (i64, [i64; 3]) {
    library(data);
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = item_codes(STAFF_EXPORT, elzevir_marc::Limits::default()).unwrap();
    let named = codes
        .branches
        .into_iter()
        .map(|code| (CodeTable::Branch, code))
        .chain(
            codes
                .item_types
                .into_iter()
                .map(|code| (CodeTable::ItemType, code)),
        );
    for (table, code) in named {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.clone(),
                    code,
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    store.shutdown().unwrap();
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "UPDATE items SET barcode = NULL;
         UPDATE items SET barcode = '41' WHERE id = (SELECT min(id) FROM items);",
    )
    .unwrap();
    db.query_row(
        "SELECT instance_id, home_branch, holding_branch, policy_id FROM items
         WHERE id = (SELECT min(id) FROM items)",
        [],
        |row| Ok((row.get(0)?, [row.get(1)?, row.get(2)?, row.get(3)?])),
    )
    .unwrap()
}

#[test]
fn the_grid_gives_new_items_the_barcode_of_the_format_chosen() {
    let data = tempfile::tempdir().unwrap();
    let (instance, [home, holding, policy]) = catalog(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let grid = format!("/equipe/acervo/instancia/{instance}/exemplares");
    // Off: a new row's barcode stays empty, with no placeholder.
    let page = request(address, "GET", &grid, &chief, "");
    assert_status(&page, 200);
    assert!(!page.contains("data-automatic="), "{page}");

    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    assert_status(&save(address, &chief, &token, "1", "incremental"), 303);
    let page = request(address, "GET", &grid, &chief, "");
    assert!(page.contains("data-automatic=\"automatic\""), "{page}");

    let version = page
        .split_once("data-version=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap()
        .0
        .to_owned();
    let row = |barcode: &str| {
        format!(
            "{{\"id\":null,\"barcode\":\"{barcode}\",\"inventory_number\":\"\",\"call_number\":\"\",\"home_branch\":\"{home}\",\"holding_branch\":\"{holding}\",\"location\":\"\",\"collection\":\"\",\"policy\":\"{policy}\",\"copy_number\":\"\",\"price\":\"\"}}"
        )
    };
    let body = format!(
        "{{\"version\":{version},\"rows\":[{},{},{}]}}",
        row(""),
        row("43"),
        row("")
    );
    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let saved = request(address, "POST", &grid, &headers, &body);
    assert_status(&saved, 200);
    // The answer carries the barcodes given, so the grid shows them.
    assert!(
        saved.contains("\"barcodes\":[\"42\",null,\"44\"]"),
        "{saved}"
    );
}

#[test]
fn new_rows_count_on_by_the_format_chosen() {
    let data = tempfile::tempdir().unwrap();
    let (_, [home, _, _]) = catalog(data.path());
    // The Koha code the switch named the branch from is its prefix (item 6).
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let prefix: String = db
        .query_row(
            "SELECT prefix FROM branch_barcode_prefixes WHERE branch_id = ?1",
            [home],
            |row| row.get(0),
        )
        .unwrap();
    drop(db);
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let run = |query: &str| {
        request(
            address,
            "GET",
            &format!("/equipe/acervo/exemplares/codigos?{query}"),
            &chief,
            "",
        )
    };
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    // Item 12: the branch format puts the new rows' home branch prefix before the
    // second copy on, and refuses several copies for rows without a branch prefix.
    assert_status(
        &save(address, &chief, &token, "1", "branch_year_month"),
        303,
    );
    let copies = run(&format!("de=X26120001&quantos=2&biblioteca={home}"));
    assert_status(&copies, 200);
    assert!(
        copies.contains(&format!(
            "\"barcodes\":[\"X26120001\",\"{prefix}26120002\"]"
        )),
        "{copies}"
    );
    let refused = run("de=X26120001&quantos=2&biblioteca=");
    assert_status(&refused, 422);
    assert!(refused.contains("\"reason\":\"no-prefix\""), "{refused}");
    // The annual format drops what stood before the year.
    assert_status(&save(address, &chief, &token, "2", "annual"), 303);
    let copies = run("de=X2026-0040&quantos=2");
    assert!(
        copies.contains("\"barcodes\":[\"X2026-0040\",\"2026-0041\"]"),
        "{copies}"
    );
    // Edge case 11.
    let refused = run("de=ABC0099&quantos=2");
    assert_status(&refused, 422);
    assert!(refused.contains("\"reason\":\"no-number\""), "{refused}");
}

#[test]
fn configured_call_numbers_preview_in_the_grid_without_writing() {
    let data = tempfile::tempdir().unwrap();
    let (instance, _) = catalog(data.path());
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let token = csrf(&request(address, "GET", PAGE, &chief, ""));
    let path = "/equipe/admin/catalogo/chamada";
    let fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Rare"),
        ("action", "save"),
        ("scheme", "primary"),
        ("method", "none"),
        ("mark", "none"),
        ("edition", "later"),
        ("copy", "later"),
        ("layout", "R {inventory};v. {volume};ex. {copy}"),
        ("separator", " / "),
    ];
    let example: Vec<_> = fields
        .iter()
        .map(|&(key, value)| {
            if key == "action" {
                (key, "example")
            } else {
                (key, value)
            }
        })
        .collect();
    let samples = post(address, &chief, path, &example);
    assert_status(&samples, 200);
    assert!(
        samples.contains("R 0001\nR 0002 / v. 3 / ex. 2"),
        "{samples}"
    );
    let saved = post(address, &chief, path, &fields);
    assert_status(&saved, 303);
    assert_status(&post(address, &chief, path, &fields), 409);
    let grid = format!("/equipe/acervo/instancia/{instance}/exemplares");
    let page = request(address, "GET", &grid, &chief, "");
    assert!(
        page.contains("Rare") && page.contains("data-grid=\"generate\""),
        "{page}"
    );
    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let body = r#"{"name":"Rare","volume":"3","choice":"","rows":[{"copy":"1","inventory":"007"},{"copy":"2","inventory":"008"}]}"#;
    let response = request(address, "POST", &format!("{grid}/chamada"), &headers, body);
    assert_status(&response, 200);
    assert!(
        response.contains(r#"["R 007 / v. 3","R 008 / v. 3 / ex. 2"]"#),
        "{response}"
    );
    assert!(!request(address, "GET", &grid, &chief, "").contains("R 007"));
    let headers = format!("{chief}Content-Type: application/json\r\n");
    assert_status(
        &request(address, "POST", &format!("{grid}/chamada"), &headers, body),
        403,
    );
}

#[test]
fn a_named_table_stays_selected_when_its_file_section_disappears() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let tables = data.path().join("authors.txt");
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    std::fs::write(&tables, "Ab 101\n@table kids\nAb 202\n").unwrap();
    let (server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let page = request(address, "GET", PAGE, &chief, "");
    assert!(page.contains("value=\"kids\""));
    let token = csrf(&page);
    let path = "/equipe/admin/catalogo/chamada";
    let mut fields = [
        ("csrf", token.as_str()),
        ("row_version", "1"),
        ("name", "Children"),
        ("digits", "pha_two"),
        ("personal", "surname"),
        ("corporate", "full"),
        ("action", "create"),
        ("scheme", "primary"),
        ("method", "table"),
        ("mark", "one"),
        ("edition", "later"),
        ("copy", "later"),
        ("layout", "{notation}"),
        ("separator", " "),
        ("table_name", "missing"),
    ];
    assert_status(&post(address, &chief, path, &fields), 422);
    fields
        .iter_mut()
        .find(|(key, _)| *key == "table_name")
        .unwrap()
        .1 = "kids";
    let mut example = fields;
    example.iter_mut().find(|(k, _)| *k == "action").unwrap().1 = "example";
    let samples = post(address, &chief, path, &example);
    assert_status(&samples, 200);
    assert!(samples.contains("S12p\nS12p"));
    assert_status(&post(address, &chief, path, &fields), 303);
    let compare = |suffix: &str| {
        let response = request(
            address,
            "POST",
            &format!("/equipe/admin/catalogo/tabela/previa?encoding=utf8{suffix}"),
            &format!("{chief}X-CSRF-Token: {token}\r\nContent-Type: application/octet-stream\r\n"),
            "Ab 301",
        );
        assert_status(&response, 200);
        response
    };
    assert!(compare("&section=kids").contains(r#""names":["Children"]"#));
    assert!(compare("&section=").contains(r#""names":[]"#));
    assert!(!compare("").contains(r#""impact":"#));
    let saved = request(address, "GET", PAGE, &chief, "");
    assert!(saved.contains("value=\"kids\" selected>kids</option>"));
    assert!(saved.contains("value=\"pha_two\" selected>"));
    assert!(saved.contains("value=\"surname\" selected>"));
    assert!(saved.contains("value=\"full\" selected>"));
    drop(server);
    std::fs::write(&tables, "Ab 101\n").unwrap();
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let stale = request(address, "GET", PAGE, &chief, "");
    assert!(stale.contains("value=\"kids\" selected>kids —"));
}

#[test]
fn automatic_preview_resolves_each_draft_item_and_allows_a_manual_override() {
    let data = tempfile::tempdir().unwrap();
    let (instance, [home, _, _]) = catalog(data.path());
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO collections(branch_id,name) VALUES(?1,'Special test shelves')",
        [home],
    )
    .unwrap();
    let collection = db.last_insert_rowid();
    db.execute(
        "INSERT INTO instances(work_id,title,edition)
         SELECT work_id,'Alternative edition','3' FROM instances WHERE id = ?1",
        [instance],
    )
    .unwrap();
    let sibling = db.last_insert_rowid();
    db.execute(
        "INSERT INTO items(instance_id,home_branch,holding_branch,policy_id,call_number,collection_id)
         SELECT ?1, home_branch, holding_branch, policy_id, ' s 01 ', ?2
         FROM items WHERE instance_id = ?3 LIMIT 1",
        [sibling,collection,instance],
    ).unwrap();
    drop(db);
    let (_server, address) = start(data.path());
    let chief = sign_in(address, "chief");
    let page = request(address, "GET", PAGE, &chief, "");
    assert!(page.contains("Special test shelves"));
    let token = csrf(&page);
    let save = |version: &str, name: &str, scope: &str, layout: &str| {
        post(
            address,
            &chief,
            "/equipe/admin/catalogo/chamada",
            &[
                ("csrf", token.as_str()),
                ("row_version", version),
                ("name", name),
                ("action", "create"),
                ("scheme", "primary"),
                ("scope", scope),
                ("shelf", "collection"),
                ("method", "none"),
                ("mark", "none"),
                ("edition", "later"),
                ("copy", "later"),
                ("layout", layout),
                ("separator", " "),
            ],
        )
    };
    let grid = format!("/equipe/acervo/instancia/{instance}/exemplares");
    let headers = format!("{chief}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let preview = |name: &str| {
        let body = serde_json::json!({"name":name,"choice":"","volume":"","rows":[
            {"home":home.to_string(),"collection":collection.to_string(),"inventory":"01","copy":""},
            {"home":home.to_string(),"collection":"","inventory":"02","copy":""},
            {"home":"","collection":"","inventory":"03","copy":""}
        ]});
        request(
            address,
            "POST",
            &format!("{grid}/chamada"),
            &headers,
            &body.to_string(),
        )
    };
    assert_status(
        &save(
            "1",
            "Special",
            &format!("{home}/{collection}"),
            "S {inventory}",
        ),
        303,
    );
    assert_status(
        &save("2", "Branch", &home.to_string(), "B {inventory}"),
        303,
    );
    let unmatched = preview("");
    assert!(
        unmatched.contains(r#""unmatched":2"#) && !unmatched.contains("S 01"),
        "{unmatched}"
    );
    assert_status(&save("3", "Fallback", "*", "F {inventory}"), 303);
    assert_status(&save("4", "Duplicate", "*", "D {inventory}"), 422);
    let automatic = preview("");
    assert!(
        automatic.contains(r#"["S 01","B 02","F 03"]"#),
        "{automatic}"
    );
    assert!(automatic.contains(r#""kind":"instance""#), "{automatic}");
    assert!(automatic.contains("Alternative edition"), "{automatic}");
    assert!(automatic.contains(r#""skipped":"location""#), "{automatic}");
    assert!(!preview("Branch").contains("Alternative edition"));
    assert!(preview("Branch").contains(r#"["B 01","B 02","B 03"]"#));
    let html = request(address, "GET", &grid, &chief, "");
    assert!(html.contains("class=\"call-profile-name\"><option value=\"\""));
}

#[test]
fn inspect_author_tables_without_writing() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let file = data.path().join("authors.txt");
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    let mut text = String::from("Ab 101\nAd 109\n");
    for i in 10..30 {
        writeln!(text, "B{i} {i}").unwrap();
    }
    text.push_str("@table junior\nAb 202\nAd 209\nAb 999\n???\nAf 100\n");
    std::fs::write(&file, &text).unwrap();
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    let get = |query: &str, who: &str| request(address, "GET", &format!("{PAGE}?{query}"), who, "");
    let denied = get("section=junior&heading=Ac", &editor);
    assert_status(&denied, 403);
    assert!(!denied.contains("A202"));
    for (query, expected) in [
        ("heading=Ad", "A109"),
        ("heading=Ac", "A101"),
        ("heading=Aa", "A101"),
        ("heading=Ac&section=junior", "A202"),
        ("heading=B29", "B29"),
    ] {
        let page = get(query, &admin);
        assert_status(&page, 200);
        assert!(
            page.contains(&format!("<strong>{expected}</strong>")),
            "{query}"
        );
        assert!(page.contains("name=\"row_version\" value=\"1\""));
    }
    let first = get("heading=Ac", &admin);
    assert!(!first.contains("<td>B29</td>"));
    assert!(get("table_page=2", &admin).contains("<td>B29</td>"));
    let junior = get("section=junior", &admin);
    for line in 26..=28 {
        assert!(junior.contains(&format!("— {line}</li>")));
    }
    assert!(!get("heading=Z", &admin).contains("<mark>"));
    let stale = get("section=gone&heading=Ad", &admin);
    assert!(stale.contains("<p role=\"alert\">"));
    assert!(!stale.contains("<strong>A109</strong>"));
    assert_status(&get(&format!("heading={}", "a".repeat(257)), &admin), 400);
    assert_eq!(std::fs::read_to_string(file).unwrap(), text);
}

#[test]
fn preview_table_checks_access_and_preserves_the_loaded_section() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let file = data.path().join("authors.txt");
    std::fs::write(
        data.path().join("elzevir.toml"),
        "[call_number]\nauthor_table = 'authors.txt'\n",
    )
    .unwrap();
    std::fs::write(&file, "Ab 001\nAz 999\n").unwrap();
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    let preview = |who: &str, csrf: &str, body: &str| {
        request(
            address,
            "POST",
            "/equipe/admin/catalogo/tabela/previa?encoding=utf8&delimiter=comma&section=&header=true",
            &format!("{who}X-CSRF-Token: {csrf}\r\nContent-Type: application/octet-stream\r\n"),
            body,
        )
    };
    let input = "name,number\r\nAb,002\r\n\"Ada, F.\",007\r\nAb,002\r\nAb,003\r\nBad,x";
    assert_status(&preview(&editor, &token, input), 403);
    assert_status(&preview(&admin, "invalid", input), 403);
    let response = preview(&admin, &token, input);
    assert_status(&response, 200);
    for expected in [
        r#""accepted":2"#,
        r#""repeated":1"#,
        r#""conflicts":1"#,
        r#""rejected":1"#,
        r#""added":1"#,
        r#""removed":1"#,
        r#""changed":1"#,
        r#"[3,"Ada, F.","007"]"#,
    ] {
        assert!(response.contains(expected), "{response}");
    }
    assert_status(&preview(&admin, &token, "a,b\n\"unterminated,1"), 422);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "Ab 001\nAz 999\n");
    assert!(
        request(address, "GET", &format!("{PAGE}?heading=Ab"), &admin, "")
            .contains("<strong>A001</strong>")
    );
}

#[path = "catalog_settings_page/activation.rs"]
mod activation;
#[path = "catalog_settings_page/audit.rs"]
mod audit;
#[path = "catalog_settings_page/audit_whole.rs"]
mod audit_whole;
#[path = "catalog_settings_page/biography.rs"]
mod biography;
#[path = "catalog_settings_page/help.rs"]
mod help;
#[path = "catalog_settings_page/labels.rs"]
mod labels;
#[path = "catalog_settings_page/lc.rs"]
mod lc;
#[path = "catalog_settings_page/managed_tables.rs"]
mod managed_tables;
#[path = "catalog_settings_page/neighbors.rs"]
mod neighbors;
#[path = "catalog_settings_page/preferred_title.rs"]
mod preferred_title;
#[path = "catalog_settings_page/review.rs"]
mod review;
#[path = "catalog_settings_page/spine.rs"]
mod spine;
#[path = "catalog_settings_page/starters.rs"]
mod starters;
#[path = "catalog_settings_page/translation.rs"]
mod translation;
#[path = "catalog_settings_page/trial.rs"]
mod trial;
#[path = "catalog_settings_page/volumes.rs"]
mod volumes;
