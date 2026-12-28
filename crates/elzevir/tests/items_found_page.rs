// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a search as a list, through the running server, with its index and its
//! database (docs/specs/catalog/items-as-a-list.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::quality_rules::QualityRulesCommand;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::EntityKind;
use elzevir_marc::{Field, Record, Subfield, Tag};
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
    // A PDF body is not text; the tests read its headers and its first bytes.
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

/// A cataloguer and one at the desk without cataloguing, and the two titles, of a library
/// that expects a subject of every Work.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("cataloguer", &[Permission::Cataloguing][..]),
        ("desk", &[Permission::OperateDesk]),
    ] {
        let mut granted = vec![Permission::StaffInterface];
        granted.extend_from_slice(permissions);
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: granted.into_iter().collect(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        assert!(matches!(created, WriteOutput::StaffCreated(_)));
    }
    for (table, code) in [(CodeTable::Branch, "FICB"), (CodeTable::ItemType, "FICL")] {
        let named = NamedCode {
            table,
            code: code.to_owned(),
            name: code.to_owned(),
        };
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                named,
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    let expected = QualityRule::new(EntityKind::Work, "subject").unwrap();
    store
        .submit(WriteCommand::QualityRules(QualityRulesCommand::Save {
            rules: vec![expected],
            row_version: 1,
        }))
        .unwrap()
        .wait()
        .unwrap();
    let report = import_marc21(records().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
    store.shutdown().unwrap();
}

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// Two fictional titles in Portuguese: one with sixty copies, `FICT-01` to `FICT-60`,
/// where `FICT-07` is damaged and `FICT-08` has a price and a date, and one with one copy
/// and no subject.
fn records() -> Vec<u8> {
    let mut out = Vec::new();
    for (number, title, copies) in [
        ("9680001", "Entradas fictícias", 1..=60),
        ("9680002", "Outro título", 61..=61),
    ] {
        let mut fields = vec![
            Field::Control {
                tag: Tag::new(*b"001"),
                value: number.as_bytes().to_vec(),
            },
            data(*b"100", &[(b'a', "Pessoa Inventada")]),
            data(*b"245", &[(b'a', title)]),
            data(*b"999", &[(b'c', number)]),
        ];
        if number == "9680001" {
            fields.push(data(*b"650", &[(b'a', "Assunto fictício")]));
        }
        for copy in copies {
            let barcode = format!("FICT-{copy:02}");
            let mut subfields = vec![
                (b'a', "FICB"),
                (b'b', "FICB"),
                (b'p', barcode.as_str()),
                (b'y', "FICL"),
            ];
            match copy {
                7 => subfields.push((b'4', "1")),
                8 => subfields.extend([(b'g', "45.50"), (b'd', "2026-03-01")]),
                _ => {}
            }
            fields.push(data(*b"952", &subfields));
        }
        Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        }
        .write_iso2709(&mut out)
        .unwrap();
    }
    out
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

/// The barcodes of the lines, in order: the cell after the check box.
fn listed(page: &str) -> Vec<&str> {
    page.split("<tr><td>")
        .skip(1)
        .map(|line| line.split("</td><td>").nth(1).unwrap())
        .collect()
}

#[test]
fn a_search_is_seen_as_items_with_their_own_filters_order_and_pages() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cataloguer = sign_in(address, "cataloguer");
    let get = |path: &str| {
        let page = request(address, "GET", path, &cataloguer, "");
        assert_status(&page, 200);
        page
    };
    let items = "/equipe/acervo/exemplares";

    // The server answers before its indexer has read the library.
    let deadline = Instant::now() + Duration::from_mins(1);
    while !get("/equipe/acervo/exemplares?q=entradas").contains("60 items") {
        assert!(Instant::now() < deadline, "the index never caught up");
        std::thread::sleep(Duration::from_millis(50));
    }

    // The search of titles leads to its Items, and back, with the words.
    let titles = get("/equipe/acervo?q=entradas&f=availability%3Aavailable");
    let link = "/equipe/acervo/exemplares?q=entradas&amp;f=availability%3Aavailable";
    let escaped = |page: &str| page.replace("&#38;", "&amp;");
    assert!(escaped(&titles).contains(link), "{titles}");
    let page = get(&link.replace("&amp;", "&"));
    assert!(
        escaped(&page).contains("/equipe/acervo?q=entradas&amp;f=availability%3Aavailable"),
        "{page}"
    );
    // Fifty of the fifty-nine good copies: not the damaged one, nor the other title.
    assert!(page.contains("59 items · page 1 of 2"), "{page}");
    let first = listed(&page);
    assert_eq!(
        (first.len(), first[0], first[6]),
        (50, "FICT-01", "FICT-08")
    );
    let next = get(&format!(
        "{items}?q=entradas&f=availability%3Aavailable&pagina=2"
    ));
    let second = listed(&next);
    assert_eq!(
        (second.len(), second[0], second[8]),
        (9, "FICT-52", "FICT-60")
    );

    let damaged = get(&format!("{items}?f=item_status%3Adamaged"));
    assert_eq!(listed(&damaged), ["FICT-07"]);
    assert!(damaged.contains("<td class=\"items-found-apart\">Damaged</td>"));
    assert!(damaged.contains("1 item<"), "{damaged}");
    let bought = get(&format!("{items}?acquired_from=2026-01-01"));
    assert_eq!(listed(&bought), ["FICT-08"]);
    assert!(bought.contains("45.50") && bought.contains("2026-03-01"));

    // Every Item, the priced one first, and a chip and a page keep the order.
    let priced = get(&format!("{items}?ordem=price&f=language%3Axxx"));
    assert!(priced.contains("No item fits this search"), "{priced}");
    assert!(
        priced.contains(
            "class=\"chip chip-filter\" href=\"/equipe/acervo/exemplares?q=&#38;ordem=price\""
        ),
        "{priced}"
    );
    let priced = get(&format!("{items}?ordem=price"));
    assert!(priced.contains("61 items"), "{priced}");
    assert_eq!(listed(&priced)[..2], ["FICT-08", "FICT-01"]);
    assert!(priced.contains("aria-sort=\"ascending\""));

    // The whole list as a file, in its order, and as a batch.
    let file = get(&format!("{items}?ordem=price&formato=csv"));
    let body = file.split_once("\r\n\r\n").unwrap().1;
    let rows: Vec<&str> = body.lines().collect();
    assert_eq!(rows.len(), 62, "{file}");
    assert!(file.contains("filename=\"exemplares.csv\""), "{file}");
    assert_eq!(
        rows[1],
        "FICT-08,,Entradas fictícias,,FICB,,,Available now,2026-03-01,45.50,"
    );
    let batch = get(&format!(
        "{items}/lote?q=entradas&f=item_status%3Adamaged&busca=1"
    ));
    assert!(batch.contains(">FICT-07</textarea>"), "{batch}");
    let batch = get(&format!("{items}/lote?item=1&item=x&item=2"));
    assert!(batch.contains(">FICT-01\nFICT-02</textarea>"), "{batch}");

    // What is to fill in goes along, narrows the Items and keeps their order.
    let titles = get("/equipe/acervo?q=&incomplete=any");
    let link = "/equipe/acervo/exemplares?q=&amp;incomplete=any";
    assert!(escaped(&titles).contains(link), "{titles}");
    let missing = get(&format!("{items}?q=&incomplete=any&ordem=price"));
    assert_eq!(listed(&missing), ["FICT-61"], "{missing}");
    assert!(missing.contains("data-menu=\"incomplete\""), "{missing}");
    let chip = "class=\"chip chip-filter\" href=\"/equipe/acervo/exemplares?q=&#38;ordem=price\"";
    assert!(missing.contains(chip), "{missing}");
    let one = "/equipe/acervo/exemplares?q=&amp;incomplete=obra%3Asubject&amp;ordem=price";
    assert!(escaped(&missing).contains(one), "{missing}");
    let batch = get(&format!("{items}/lote?q=&incomplete=any&busca=1"));
    assert!(batch.contains(">FICT-61</textarea>"), "{batch}");
    let file = get(&format!("{items}?q=&incomplete=any&formato=csv"));
    assert_eq!(
        file.split_once("\r\n\r\n").unwrap().1.lines().count(),
        2,
        "{file}"
    );

    let desk = sign_in(address, "desk");
    assert_status(&request(address, "GET", items, &desk, ""), 403);
    let titles = request(address, "GET", "/equipe/acervo", &desk, "");
    assert!(!titles.contains(items), "{titles}");
    // The whole catalog says how many families it has, and in which order they come.
    assert!(
        titles.contains(" families</span>") && titles.contains("by title, from A to Z"),
        "{titles}"
    );
}

/// The first page of a search by words follows the order asked, as the other pages do
/// (advanced-search.md, item 10a).
#[test]
fn a_search_by_words_starts_in_the_order_asked() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cataloguer = sign_in(address, "cataloguer");
    let get = |order: &str| {
        let path = format!("/equipe/acervo?q=inventada&sort={order}");
        let page = request(address, "GET", &path, &cataloguer, "");
        assert_status(&page, 200);
        page
    };
    // The server answers before its indexer has read the library.
    let deadline = Instant::now() + Duration::from_mins(1);
    while !["Entradas", "Outro"]
        .iter()
        .all(|t| get("title").contains(t))
    {
        assert!(Instant::now() < deadline, "the index never caught up");
        std::thread::sleep(Duration::from_millis(50));
    }
    let entradas_first = |page: &str| {
        let place = |title: &str| page.find(title).unwrap();
        place("Entradas fictícias") < place("Outro título")
    };
    assert!(entradas_first(&get("title")));
    assert!(!entradas_first(&get("title-desc")));
}
