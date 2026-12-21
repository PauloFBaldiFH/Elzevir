// SPDX-License-Identifier: GPL-3.0-or-later
//! Barcode ranges through the running server (docs/specs/catalog/labels.md, items 71
//! and 72).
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
use elzevir_app::catalog_settings::CatalogSettingsCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::print_settings::{DesignFields, PrintSettingsCommand};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::label_design::Design;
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

/// A cataloguer and a staff member at the desk, one fictional record with Items whose
/// barcodes are `0005`, `0006` and `41`, a design that prints barcodes only, and the
/// incremental format when `incremental`.
fn library(data: &Path, incremental: bool) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("cataloguer", Permission::Cataloguing),
        ("desk", Permission::OperateDesk),
    ] {
        let created = store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: hash_password("synthetic-password").unwrap(),
                permissions: [Permission::StaffInterface, permission]
                    .into_iter()
                    .collect(),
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
    let design = DesignFields {
        name: Some("Barcodes".to_owned()),
        description: None,
        sheet: None,
        design: Design::new_default(),
    };
    store
        .submit(WriteCommand::PrintSettings(
            PrintSettingsCommand::AddDesign(Box::new(design)),
        ))
        .unwrap()
        .wait()
        .unwrap();
    if incremental {
        store
            .submit(WriteCommand::CatalogSettings(
                CatalogSettingsCommand::MigrateKoha {
                    auto_barcode: AutoBarcode::Incremental,
                },
            ))
            .unwrap()
            .wait()
            .unwrap();
    }
    let report = import_marc21(record().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
    store.shutdown().unwrap();
}

/// A fictional record with Items `0005`, `0006` and `41`.
fn record() -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9710001".to_vec(),
        },
        data(*b"245", &[(b'a', "Faixa fictícia")]),
        data(*b"999", &[(b'c', "9710001")]),
    ];
    for barcode in ["0005", "0006", "41"] {
        fields.push(data(
            *b"952",
            &[
                (b'a', "FICB"),
                (b'b', "FICB"),
                (b'p', barcode),
                (b'y', "FICL"),
            ],
        ));
    }
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

const RANGE: &str = "/equipe/etiquetas/lotes/faixa";
const PRINT: &str = "/equipe/etiquetas/lotes/faixa/impressao";

#[test]
fn a_typed_range_prints_barcodes_only_and_names_the_numbers_items_hold() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), false);
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");

    let batches = request(address, "GET", "/equipe/etiquetas/lotes", &session, "");
    assert!(batches.contains(&format!("href=\"{RANGE}\">Barcode range</a>")));
    let form = request(address, "GET", RANGE, &session, "");
    assert_status(&form, 200);
    assert!(form.contains("name=\"de\"") && form.contains("name=\"ate\""));
    // The format is off, so there are no next free barcodes to offer.
    assert!(!form.contains("value=\"proximos\""), "{form}");

    let print = request(
        address,
        "GET",
        &format!("{PRINT}?modo=numeros&de=0001&ate=0012"),
        &session,
        "",
    );
    assert_status(&print, 200);
    assert!(print.contains("12 numbers, from 0001 to 0012."), "{print}");
    assert!(
        print.contains("2 numbers already belong to Items: 0005, 0006."),
        "{print}"
    );
    // Only the design that prints a barcode is offered; the spine label prints text only.
    assert!(print.contains("selected>Barcodes</option>"));
    assert!(!print.contains(">Spine label</option>"));
    assert!(print.contains("Items: 12. Labels: 12. Pages: 1."));
    assert!(print.contains("<svg"));
    assert!(print.contains("name=\"de\" value=\"0001\""));
    assert!(!print.contains("/csv\""), "a range has no CSV");
    assert!(print.contains(&format!(
        "href=\"{RANGE}?modo=numeros&#38;de=0001&#38;ate=0012\""
    )));

    let pdf = request(
        address,
        "GET",
        &format!("{PRINT}/pdf?modo=numeros&de=98&ate=102&inicio=2"),
        &session,
        "",
    );
    assert_status(&pdf, 200);
    let head = pdf.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
    assert!(head.contains("filename=\"etiquetas-faixa.pdf\""), "{head}");
    assert!(head.contains("x-elzevir-label-warnings: 0"), "{head}");
    assert!(pdf.contains("%PDF-"));
}

#[test]
fn a_refused_range_comes_back_with_its_reason_and_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), false);
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    for (query, reason) in [
        ("de=12&ate=3", "&#34;From&#34; comes after &#34;To&#34;."),
        ("de=01&ate=100", "must have the same length"),
        ("de=1&ate=5001", "The range holds 5001 numbers"),
        ("de=A1&ate=9", "digits only"),
        (
            "modo=proximos&quantos=5",
            "numbers no barcode automatically",
        ),
    ] {
        let refused = request(address, "GET", &format!("{PRINT}?{query}"), &session, "");
        assert_status(&refused, 422);
        assert!(refused.contains(reason), "{query}: {refused}");
        assert!(refused.contains("role=\"alert\""));
    }
    let kept = request(
        address,
        "GET",
        &format!("{PRINT}?de=12&ate=3"),
        &session,
        "",
    );
    assert!(kept.contains("name=\"de\" value=\"12\"") && kept.contains("name=\"ate\" value=\"3\""));

    let desk = sign_in(address, "desk");
    assert_status(&request(address, "GET", RANGE, &desk, ""), 403);
    assert_status(
        &request(address, "GET", &format!("{PRINT}?de=1&ate=2"), &desk, ""),
        403,
    );
}

#[test]
fn the_next_free_barcodes_pass_over_those_items_hold() {
    let data = tempfile::tempdir().unwrap();
    library(data.path(), true);
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let form = request(address, "GET", RANGE, &session, "");
    assert!(
        form.contains("Next free barcodes of the format Incremental"),
        "{form}"
    );
    let print = request(
        address,
        "GET",
        &format!("{PRINT}?modo=proximos&quantos=3"),
        &session,
        "",
    );
    assert_status(&print, 200);
    // The highest barcode made of digits is 41, so the next ones are 42 to 44.
    assert!(print.contains("3 numbers, from 42 to 44."), "{print}");
    assert!(print.contains("Printing reserves nothing"));
    assert!(!print.contains("already belong"));
}
