// SPDX-License-Identifier: GPL-3.0-or-later
//! The appearance page through the running server, and the brand every page shows
//! (docs/specs/interface/appearance.md, items 1 to 7 and 15 to 21), and the languages of the
//! OPAC (docs/specs/opac/language.md, items 12 to 15).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

#[path = "library_style_page/mod.rs"]
mod library_style;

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

/// An administrator and an editor of news and pages, who has no administration.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("admin", Permission::OpacAppearance),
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
    upload_to(address, "logo", session, csrf, image)
}

/// Sends `image` to the form at `part` of the page; answers the whole response.
fn upload_to(address: SocketAddr, part: &str, session: &str, csrf: &str, image: &[u8]) -> String {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{csrf}\r\n\
         --{BOUNDARY}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"foto.png\"\r\n\
         Content-Type: image/svg+xml\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(image);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let head = format!(
        "POST /equipe/admin/aparencia/{part} HTTP/1.0\r\nHost: localhost\r\n{session}\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n"
    );
    String::from_utf8_lossy(&raw(address, &head, &body)).into_owned()
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01";

const PAGE: &str = "/equipe/admin/aparencia";

/// The browser tab while the library has neither an icon nor a logo.
const ICON_LINK: &str = "<link rel=\"icon\" href=\"/static/elzevir-icon.svg\"";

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
    // The Portal hub page links the page for the administrator only.
    let bar = |session: &str| request(address, "GET", "/equipe/modulo/portal", session, "");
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
    assert!(home.contains(ICON_LINK), "{home}");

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
    assert!(!home.contains(ICON_LINK), "{home}");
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
    assert!(home.contains(ICON_LINK), "{home}");
    assert!(!home.contains("brand-logo"), "{home}");
}

/// docs/specs/opac/found-by-search-engines.md, items 10 to 17.
#[test]
fn the_library_decides_what_search_engines_are_told() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    let told = |version: &str, engines: &[(&str, &str)], description: &str| {
        let fields = [
            ("csrf", token.as_str()),
            ("row_version", version),
            ("description", description),
        ];
        let fields = [&fields, engines].concat();
        post(
            address,
            &admin,
            "/equipe/admin/aparencia/buscadores",
            &fields,
        )
    };
    let read = |path: &str| request(address, "GET", path, "", "");
    let home = read("/");
    assert!(!home.contains("noindex"), "{home}");
    assert!(!home.contains("<meta name=\"description\""), "{home}");
    assert!(home.contains("href=\"/opensearch.xml\""), "{home}");

    // Found, as every library starts.
    let robots = read("/robots.txt");
    assert_status(&robots, 200);
    assert!(robots.contains("\r\n\r\nUser-agent: *\n"), "{robots}");
    assert!(robots.contains("Disallow: /equipe\n"), "{robots}");
    assert!(robots.contains("/sitemap.xml\n"), "{robots}");
    let map = read("/sitemap.xml");
    assert_status(&map, 200);
    assert!(map.contains("content-type: application/xml"), "{map}");
    assert!(map.contains("<sitemapindex"), "{map}");
    for none in ["/sitemap/99", "/sitemap/0", "/sitemap/-1"] {
        assert_status(&read(none), 404);
    }

    // Too long: what was typed stays, with the choice.
    let long = "é".repeat(301);
    let refused = told("1", &[], &long);
    assert_status(&refused, 422);
    assert!(refused.contains("longer than 300 characters"), "{refused}");
    assert!(refused.contains(&long));
    assert!(
        !refused.contains("name=\"engines\" value=\"1\" checked"),
        "{refused}"
    );

    let words = "Livros & <b>histórias</b>\r\nno bairro.";
    let saved = told("1", &[("engines", "1")], words);
    assert_status(&saved, 303);
    let home = read("/");
    let escaped = "content=\"Livros &#38; &#60;b&#62;histórias&#60;/b&#62; no bairro.\"";
    assert_eq!(home.matches(escaped).count(), 2, "{home}");

    // Not found: each page says so, and the list of records is not given. The addresses
    // stay open to the engines, which must read a page to be asked to leave it out.
    let hidden = told("2", &[], words);
    assert_status(&hidden, 303);
    for page in ["/", "/search?q=x", "/news"] {
        let page = read(page);
        assert!(
            page.contains("<meta name=\"robots\" content=\"noindex,nofollow\">"),
            "{page}"
        );
    }
    let robots = read("/robots.txt");
    assert!(!robots.contains("Sitemap"), "{robots}");
    assert!(!robots.contains("Disallow: /\n"), "{robots}");
    assert_status(&read("/sitemap.xml"), 404);
    assert_status(&read("/sitemap/1"), 404);
    let stale = told("1", &[("engines", "1")], words);
    assert_status(&stale, 422);

    // The search box of the browser, by the library's own name.
    let named = save(address, &admin, &token, "3", "Biblioteca & Arquivo", "teal");
    assert_status(&named, 303);
    let search = read("/opensearch.xml");
    assert!(
        search.contains("application/opensearchdescription+xml"),
        "{search}"
    );
    assert!(
        search.contains("<ShortName>Biblioteca &#38; Arq</ShortName>"),
        "{search}"
    );
    assert!(search.contains("/search?q={searchTerms}\""), "{search}");
}

/// Library list 1 published and list 2 not (docs/specs/opac/cover-carousel.md, item 14).
fn lists(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO record_lists (id, name, sort, published, created_at, changed_at)
             VALUES (1, 'Leituras de verão', 'added', 1, 1796000000, 1796000000),
                    (2, 'Rascunho da equipe', 'added', 0, 1796000000, 1796000000);",
    )
    .unwrap();
}

/// Record 1, whose two addresses are of a journal platform and of a free site.
fn title_online(data: &Path) {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO works (id, title) VALUES (1, 'Revista fictícia');
         INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Revista fictícia');
         INSERT OR IGNORE INTO ontology_names (name) VALUES ('electronicLocator');
         INSERT INTO statements (subject_kind, subject_id, position, property, iri)
             SELECT 3, 1, 1000 + n.v, o.id, 'https://' || n.site || '/revista?a=1'
             FROM ontology_names o,
                  (SELECT 0 AS v, 'www.plataforma.example' AS site
                   UNION ALL SELECT 1, 'aberta.example') n
             WHERE o.name = 'electronicLocator';",
    )
    .unwrap();
}

/// Every kind of content, as the form names them.
const KINDS: [&str; 12] = [
    "text",
    "notated-music",
    "audio",
    "moving-image",
    "still-image",
    "serial",
    "tactile",
    "cartography",
    "object",
    "multimedia",
    "mixed",
    "dataset",
];

/// docs/specs/opac/full-text.md: the proxy, the resolver and their refusals.
#[test]
fn the_full_text_opens_by_the_institutions_subscription() {
    const DIRECT: &str = "href=\"https://www.plataforma.example/revista?a=1\"";
    const THROUGH: &str =
        "href=\"https://proxy.example/login?url=https://www.plataforma.example/revista?a=1\"";
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    title_online(data.path());
    let (_server, address) = start(data.path());
    let read = || request(address, "GET", "/record/1", "", "");
    let record = read();
    assert_status(&record, 200);
    assert!(record.contains(DIRECT), "{record}");
    assert!(!record.contains("Find the full text"), "{record}");

    let admin = sign_in(address, "admin");
    let form = request(address, "GET", PAGE, &admin, "");
    assert!(
        form.contains("name=\"kind\" value=\"serial\" checked"),
        "{form}"
    );
    let token = csrf(&form);
    let told = |version: &str, fields: &[(&str, &str)]| {
        let fields = [
            &[("csrf", token.as_str()), ("row_version", version)],
            fields,
        ]
        .concat();
        post(address, &admin, &format!("{PAGE}/texto-completo"), &fields)
    };
    let refused = told(
        "1",
        &[
            ("proxy", "https://proxy.example/login?url="),
            ("sites", "plataforma.example\nplata forma"),
        ],
    );
    assert_status(&refused, 422);
    assert!(
        refused.contains("“plata” is not the name of a site"),
        "{refused}"
    );
    assert!(refused.contains("plata forma</textarea>"), "{refused}");
    for (fields, message) in [
        (
            [("proxy", "javascript:x"), ("sites", "a.example")],
            "address of the proxy has to start",
        ),
        (
            [("proxy", "https://proxy.example/"), ("sites", "")],
            "which sites go through",
        ),
        (
            [("proxy", ""), ("sites", "a.example")],
            "no address of a proxy",
        ),
        (
            [("resolver", "r.example"), ("kind", "serial")],
            "address of the link resolver",
        ),
        (
            [("resolver", "https://r.example"), ("label", "")],
            "at least one kind",
        ),
    ] {
        let refused = told("1", &fields);
        assert_status(&refused, 422);
        assert!(refused.contains(message), "{refused}");
    }

    let ways = [
        ("proxy", "https://proxy.example/login?url="),
        ("sites", "https://www.plataforma.example/entrar"),
        ("resolver", "https://resolver.example/find?sid=bib"),
        ("label", "Ver na assinatura"),
    ];
    let every = KINDS.map(|kind| ("kind", kind));
    assert_status(&told("1", &[&ways[..], &every[..]].concat()), 303);
    // The record already read changes at once, and only the site of the subscription does.
    let record = read();
    assert!(
        record.contains(THROUGH) && !record.contains(DIRECT),
        "{record}"
    );
    assert!(
        record.contains("href=\"https://aberta.example/revista?a=1\""),
        "{record}"
    );
    assert!(record.contains("Ver na assinatura</a>"), "{record}");
    assert!(
        record.contains("href=\"https://resolver.example/find?sid=bib&#38;ctx_ver=Z39.88-2004"),
        "{record}"
    );
    // What programs read of the record keeps its own address (item 5).
    let data_of_it = request(address, "GET", "/record/1.ttl", "", "");
    assert!(!data_of_it.contains("proxy.example"), "{data_of_it}");

    // For serials alone, a record that does not say what it is has no link.
    let serials = told("2", &[&ways[..], &[("kind", "serial")]].concat());
    assert_status(&serials, 303);
    assert!(!read().contains("resolver.example"));
    assert_status(&told("2", &ways[..2]), 422);
    assert_status(&told("3", &[]), 303);
    assert!(read().contains(DIRECT));
}

/// docs/specs/opac/title-elsewhere.md, items 1, 4 and 5.
#[test]
fn the_record_links_to_the_places_the_library_ticks() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    title_online(data.path());
    let (_server, address) = start(data.path());
    let read = || request(address, "GET", "/record/1", "", "");
    let record = read();
    assert!(
        record.contains("Search elsewhere")
            && record.contains("href=\"https://search.worldcat.org/search?q=")
            && !record.contains("https://archive.org/search"),
        "{record}"
    );
    let admin = sign_in(address, "admin");
    let form = request(address, "GET", PAGE, &admin, "");
    assert!(
        form.contains("name=\"place\" value=\"open-library\" checked")
            && form.contains("name=\"place\" value=\"internet-archive\">"),
        "{form}"
    );
    let token = csrf(&form);
    let send = |token: &str, version: &str, places: &[(&str, &str)]| {
        let fields = [&[("csrf", token), ("row_version", version)], places].concat();
        post(
            address,
            &admin,
            &format!("{PAGE}/outros-catalogos"),
            &fields,
        )
    };
    let archive = [("place", "internet-archive"), ("place", "nowhere")];
    assert_status(&send("forged", "1", &archive), 403);
    assert_status(&send(&token, "1", &archive), 303);
    let record = read();
    assert!(
        record.contains("href=\"https://archive.org/search?query=Revista")
            && record.contains("rel=\"noopener noreferrer\">Internet Archive</a>")
            && !record.contains("worldcat.org"),
        "{record}"
    );
    // The page was read before the last change.
    assert_status(&send(&token, "1", &[]), 422);
    assert_status(&send(&token, "2", &[]), 303);
    assert!(!read().contains("Search elsewhere"));
}

/// Posts the carousel's form.
fn carousel(
    address: SocketAddr,
    session: &str,
    token: &str,
    version: &str,
    choice: [&str; 3],
    moves: bool,
) -> String {
    let [model, source, count] = choice;
    let mut fields = vec![
        ("csrf", token),
        ("row_version", version),
        ("model", model),
        ("source", source),
        ("count", count),
    ];
    if moves {
        fields.push(("moves", "1"));
    }
    post(address, session, &format!("{PAGE}/carrossel"), &fields)
}

#[test]
fn the_home_carousel_is_set_on_the_appearance_page() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    lists(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    let form = request(address, "GET", PAGE, &admin, "");
    assert!(form.contains("Home carousel"), "{form}");
    // A library that never chose has the default (item 16).
    assert!(form.contains("value=\"coverflow\" checked"), "{form}");
    assert!(
        form.contains("name=\"moves\" value=\"1\" checked"),
        "{form}"
    );
    assert!(form.contains("<option value=\"novidades\" selected>New titles</option>"));
    assert!(
        form.contains("<option value=\"1\">Leituras de verão</option>"),
        "{form}"
    );
    assert!(!form.contains("Rascunho da equipe"), "{form}");
    // An empty catalog: no title yet, so the home keeps its text strip (item 5).
    assert!(form.contains("The carousel shows 0 titles now."), "{form}");
    assert!(form.contains("fewer than 4 titles"), "{form}");
    let token = csrf(&form);

    // The editor has no administration (item 15).
    let editor_token = csrf(&request(
        address,
        "GET",
        "/equipe/conteudo/nova?kind=news",
        &editor,
        "",
    ));
    let choice = ["strip", "1", "8"];
    assert_status(
        &carousel(address, &editor, &editor_token, "1", choice, true),
        403,
    );
    assert_status(&carousel(address, &admin, "forged", "1", choice, true), 403);
    // Hand-made values are refused with their reason.
    for (choice, message) in [
        (["coverflow", "1", "25"], "from 4 to 24 titles"),
        (["carousel3d", "1", "8"], "Choose one of the models"),
        (["strip", "2", "8"], "Choose a published library list"),
        (["strip", "99", "8"], "Choose a published library list"),
    ] {
        let refused = carousel(address, &admin, &token, "1", choice, false);
        assert_status(&refused, 422);
        assert!(refused.contains(message), "{refused}");
    }

    let saved = carousel(address, &admin, &token, "1", choice, false);
    assert_status(&saved, 303);
    assert!(
        saved.contains("location: /equipe/admin/aparencia?feito=carrossel"),
        "{saved}"
    );
    let form = request(
        address,
        "GET",
        &format!("{PAGE}?feito=carrossel"),
        &admin,
        "",
    );
    assert!(form.contains("Carousel saved."), "{form}");
    assert!(form.contains("value=\"strip\" checked"), "{form}");
    assert!(form.contains("<option value=\"1\" selected>Leituras de verão</option>"));
    assert!(form.contains(
        "name=\"count\" type=\"number\" min=\"4\" max=\"24\" step=\"1\" required value=\"8\""
    ));
    assert!(form.contains("name=\"moves\" value=\"1\""), "{form}");
    assert!(
        !form.contains("name=\"moves\" value=\"1\" checked"),
        "{form}"
    );

    // A form read before the save is refused as stale and keeps what was chosen.
    let stale = carousel(
        address,
        &admin,
        &token,
        "1",
        ["spotlight", "novidades", "5"],
        false,
    );
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed the appearance meanwhile"));
    assert!(stale.contains("value=\"spotlight\" checked"), "{stale}");
    assert!(stale.contains("required value=\"5\""), "{stale}");
    assert!(
        stale.contains("name=\"row_version\" value=\"2\""),
        "{stale}"
    );

    // Unpublishing the list brings back the new titles and the page says so (item 2).
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    db.execute("UPDATE record_lists SET published = 0 WHERE id = 1", [])
        .unwrap();
    let form = request(address, "GET", PAGE, &admin, "");
    assert!(form.contains("no longer published"), "{form}");
    assert!(form.contains("<option value=\"novidades\" selected>New titles</option>"));
}

/// A plain PNG of `width` by `height` pixels.
fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(width, height, image::Rgb([20, 90, 160]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// The size of the image the server serves at `path`.
fn served_size(address: SocketAddr, path: &str) -> (u32, u32) {
    let head = format!("GET {path} HTTP/1.0\r\nHost: localhost\r\n");
    let response = raw(address, &head, b"");
    let body = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap()
        + 4;
    let picture = image::load_from_memory(response.get(body..).unwrap()).unwrap();
    image::GenericImageView::dimensions(&picture)
}

#[test]
fn a_background_is_chosen_sent_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let form = request(address, "GET", PAGE, &admin, "");
    let token = csrf(&form);
    assert!(form.contains("value=\"dots\" checked"), "{form}");
    assert!(!form.contains("value=\"own\""), "{form}");
    let home = || request(address, "GET", "/", "", "");
    assert!(home().contains(" data-backdrop=\"dots\">"), "{}", home());

    let choose = |token: &str, version: &str, background: &str| {
        let fields = [
            ("csrf", token),
            ("row_version", version),
            ("background", background),
        ];
        post(address, &admin, &format!("{PAGE}/fundo"), &fields)
    };
    assert_status(&choose("forged", "1", "waves"), 403);
    for (background, message) in [
        ("comic", "Choose a background from the list"),
        ("own", "keeps no background image"),
    ] {
        let refused = choose(&token, "1", background);
        assert_status(&refused, 422);
        assert!(refused.contains(message), "{refused}");
    }
    let saved = choose(&token, "1", "waves");
    assert_status(&saved, 303);
    assert!(saved.contains("?feito=fundo"), "{saved}");
    let page = home();
    assert!(
        page.contains("data-accent=\"teal\" data-backdrop=\"waves\" data-sheet>"),
        "{page}"
    );
    let drawing = request(address, "GET", "/static/backdrops/waves-a.svg", "", "");
    assert_status(&drawing, 200);
    assert!(drawing.contains("image/svg+xml"), "{drawing}");
    assert_status(
        &request(address, "GET", "/static/backdrops/other.svg", "", ""),
        404,
    );
    // A stale form keeps what was chosen.
    let stale = choose(&token, "1", "tiles");
    assert_status(&stale, 422);
    assert!(stale.contains("value=\"tiles\" checked"), "{stale}");

    // The library's own image, redrawn within 1920 pixels (items 16 and 17).
    let send = |token: &str, image: &[u8]| upload_to(address, "fundo/imagem", &admin, token, image);
    assert_status(&send("forged", &picture(700, 700)), 403);
    let small = send(&token, &picture(900, 599));
    assert_status(&small, 422);
    assert!(small.contains("900 × 599 pixels"), "{small}");
    let svg = send(&token, b"<svg onload=\"alert(1)\"/>");
    assert_status(&svg, 422);
    assert!(svg.contains("PNG, JPEG, GIF or WebP"), "{svg}");
    let big = send(&token, &vec![0; 12 * 1024 * 1024 + 1]);
    assert_status(&big, 413);
    assert!(big.contains("larger than 12 MiB"), "{big}");
    assert_status(&send(&token, &picture(2400, 1200)), 303);
    let page = home();
    assert!(page.contains("data-backdrop=\"own\" data-sheet>"), "{page}");
    assert!(
        page.contains("<img class=\"page-backdrop\" src=\"/media/1\" alt=\"\">"),
        "{page}"
    );
    assert_eq!(served_size(address, "/media/1"), (1920, 960));
    // The staff pages keep their dots (item 15).
    for path in ["/equipe", "/equipe/login"] {
        let staff = request(address, "GET", path, &admin, "");
        assert!(!staff.contains("page-backdrop"), "{staff}");
        assert!(!staff.contains("data-sheet"), "{staff}");
    }
    let form = request(address, "GET", PAGE, &admin, "");
    assert!(form.contains("value=\"own\" checked"), "{form}");

    let gone = post(
        address,
        &admin,
        &format!("{PAGE}/fundo/imagem/remover"),
        &[("csrf", &token)],
    );
    assert_status(&gone, 303);
    assert!(home().contains("data-backdrop=\"waves\""), "{}", home());
    let history = request(address, "GET", &format!("{PAGE}/historico"), &admin, "");
    for said in [
        "OPAC background chosen",
        "OPAC background image replaced",
        "OPAC background image deleted",
    ] {
        assert!(history.contains(said), "{history}");
    }
}

#[test]
fn the_browser_icon_is_apart_from_the_logo() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    let token = csrf(&request(address, "GET", PAGE, &admin, ""));
    assert_status(&upload(address, &admin, &token, PNG), 303);
    let icon = |session: &str, token: &str, image: &[u8]| {
        upload_to(address, "icone", session, token, image)
    };
    assert_status(&icon(&editor, "any", &picture(64, 64)), 403);
    let small = icon(&admin, &token, &picture(15, 10));
    assert_status(&small, 422);
    assert!(small.contains("15 × 10 pixels"), "{small}");
    assert_status(&icon(&admin, &token, &picture(800, 200)), 303);
    assert_eq!(served_size(address, "/media/2"), (256, 256));
    // Both interfaces take the icon, and the bar keeps the logo (edge case 18).
    for path in ["/", "/equipe"] {
        let page = request(address, "GET", path, &admin, "");
        assert!(
            page.contains("<link rel=\"icon\" href=\"/media/2\">"),
            "{page}"
        );
        assert!(
            page.contains("class=\"brand-logo\" src=\"/media/1\""),
            "{page}"
        );
    }
    let removed = post(
        address,
        &admin,
        &format!("{PAGE}/icone/remover"),
        &[("csrf", &token)],
    );
    assert_status(&removed, 303);
    let page = request(address, "GET", "/", "", "");
    assert!(
        page.contains("<link rel=\"icon\" href=\"/media/1\">"),
        "{page}"
    );
    let history = request(address, "GET", &format!("{PAGE}/historico"), &admin, "");
    assert!(history.contains("Browser icon replaced"), "{history}");
    assert!(history.contains("Browser icon deleted"), "{history}");
}

/// docs/specs/opac/language.md, items 13 to 15.
#[test]
fn the_library_offers_languages_and_the_opac_follows_at_once() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let admin = sign_in(address, "admin");
    let editor = sign_in(address, "editor");
    let form = request(address, "GET", PAGE, &admin, "");
    let token = csrf(&form);
    // Until somebody chooses, the language of the installation alone.
    assert!(
        form.contains("name=\"offered\" value=\"en\" checked"),
        "{form}"
    );
    assert!(form.contains("name=\"offered\" value=\"pt-BR\">"), "{form}");
    let home = |address, headers: &str| request(address, "GET", "/", headers, "");
    let brazilian = "Accept-Language: pt-BR\r\n";
    assert!(home(address, brazilian).contains("<html lang=\"en\""));

    let save = |session: &str, token: &str, version: &str, first: &str, place: &str| {
        let fields = [
            ("csrf", token),
            ("row_version", version),
            ("first", first),
            ("offered", "en"),
            ("offered", "pt-BR"),
            ("place", place),
        ];
        post(address, session, &format!("{PAGE}/idiomas"), &fields)
    };
    assert_status(&save(&editor, "any", "1", "en", "both"), 403);
    assert_status(&save(&admin, "forged", "1", "en", "both"), 403);
    for (first, place, message) in [
        ("fr", "both", "Choose languages from the list"),
        ("en", "side", "Choose one of the places of the list"),
    ] {
        let refused = save(&admin, &token, "1", first, place);
        assert_status(&refused, 422);
        assert!(refused.contains(message), "{refused}");
    }
    let saved = save(&admin, &token, "1", "en", "top");
    assert_status(&saved, 303);
    assert!(saved.contains("?feito=idiomas"), "{saved}");
    let page = home(address, brazilian);
    assert!(page.contains("<html lang=\"pt-BR\""), "{page}");
    assert!(page.contains("lang=\"en\">English</button>"), "{page}");
    // The staff interface stays as it was, whatever the browser.
    let staff = request(address, "GET", PAGE, &format!("{admin}{brazilian}"), "");
    assert!(staff.contains("<html lang=\"en\""), "{staff}");
    assert!(staff.contains("value=\"top\" selected"), "{staff}");
    // A stale form keeps what was chosen.
    let stale = save(&admin, &token, "1", "pt-BR", "footer");
    assert_status(&stale, 422);
    assert!(stale.contains("value=\"footer\" selected"), "{stale}");
    let history = request(address, "GET", &format!("{PAGE}/historico"), &admin, "");
    assert!(history.contains("OPAC languages changed"), "{history}");

    // The choice of a visitor, and the library's after the server starts again.
    let headers = "Referer: http://localhost/search?q=a\r\n\
                   Content-Type: application/x-www-form-urlencoded\r\n";
    let chosen = request(address, "POST", "/idioma", headers, "idioma=en");
    assert_status(&chosen, 303);
    assert!(chosen.contains("location: /search?q=a\r\n"), "{chosen}");
    let line = chosen
        .lines()
        .find(|line| line.starts_with("set-cookie: elzevir_language=en;"))
        .unwrap();
    for part in [
        "Path=/",
        "HttpOnly",
        "SameSite=Lax",
        "Max-Age=31536000",
        "Secure",
    ] {
        assert!(line.contains(part), "{line}");
    }
    drop(server);
    let (_server, address) = start(data.path());
    assert!(home(address, brazilian).contains("<html lang=\"pt-BR\""));
    let remembered = format!("{brazilian}Cookie: elzevir_language=en\r\n");
    assert!(home(address, &remembered).contains("<html lang=\"en\""));
}
