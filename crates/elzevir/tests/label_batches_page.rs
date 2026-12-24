// SPDX-License-Identifier: GPL-3.0-or-later
//! The Batches tab and the batch screen through the running server
//! (docs/specs/catalog/labels.md, items 54, 57 and 58).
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

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::staff::{Permission, hash_password};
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

/// A cataloguer without the Labels and cards permission, a staff member with only that
/// permission, one at the desk with neither, and one with both.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permissions) in [
        ("cataloguer", &[Permission::Cataloguing][..]),
        ("labels", &[Permission::LabelsAndCards]),
        ("desk", &[Permission::OperateDesk]),
        (
            "both",
            &[Permission::Cataloguing, Permission::LabelsAndCards],
        ),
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
    let report = import_marc21(record().as_slice(), &store, &ImportOptions::default()).unwrap();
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

/// A fictional record with Items FICT-E1 to FICT-E3, the first with a call number.
fn record() -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9680001".to_vec(),
        },
        data(*b"245", &[(b'a', "Entradas fictícias")]),
        data(*b"999", &[(b'c', "9680001")]),
    ];
    for barcode in ["FICT-E1", "FICT-E2", "FICT-E3"] {
        let mut subfields = vec![
            (b'a', "FICB"),
            (b'b', "FICB"),
            (b'p', barcode),
            (b'y', "FICL"),
        ];
        // Only the first Item has a call number, for the quick spine labels.
        if barcode == "FICT-E1" {
            subfields.push((b'o', "869.3 F445e"));
        }
        fields.push(data(*b"952", &subfields));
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

const LIST: &str = "/equipe/etiquetas/lotes";

/// The links of the tabs on a labels and cards page.
fn tab_links(page: &str) -> Vec<&str> {
    let tabs = page
        .split_once("<nav class=\"contents-tabs\"")
        .unwrap()
        .1
        .split_once("</nav>")
        .unwrap()
        .0;
    tabs.split("<a href=\"")
        .skip(1)
        .map(|link| link.split_once('"').unwrap().0)
        .collect()
}

#[test]
fn batches_need_cataloguing_and_the_other_tabs_keep_their_permission() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cataloguer = sign_in(address, "cataloguer");
    let home = request(address, "GET", "/equipe/etiquetas", &cataloguer, "");
    assert_status(&home, 303);
    assert_eq!(location(&home), LIST);
    let list = request(address, "GET", LIST, &cataloguer, "");
    assert_status(&list, 200);
    assert_eq!(
        tab_links(&list),
        [LIST, "/equipe/etiquetas/trocar"],
        "cataloguing alone sees the batches and the labels to replace"
    );
    assert!(list.contains("The library has no label batch yet."));
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/etiquetas/desenhos",
            &cataloguer,
            "",
        ),
        403,
    );

    let labels = sign_in(address, "labels");
    let home = request(address, "GET", "/equipe/etiquetas", &labels, "");
    assert_eq!(location(&home), "/equipe/etiquetas/desenhos");
    let designs = request(address, "GET", "/equipe/etiquetas/desenhos", &labels, "");
    assert!(!tab_links(&designs).contains(&LIST));
    assert_status(&request(address, "GET", LIST, &labels, ""), 403);

    let desk = sign_in(address, "desk");
    assert_status(&request(address, "GET", LIST, &desk, ""), 403);
    // The desk keeps card batches instead (patron-cards.md, item 37).
    let home = request(address, "GET", "/equipe/etiquetas", &desk, "");
    assert_eq!(location(&home), "/equipe/etiquetas/lotes/carteirinhas");
}

#[test]
fn a_batch_is_created_described_and_found_on_its_pages() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let new = request(address, "GET", &format!("{LIST}/novo"), &session, "");
    assert_status(&new, 200);
    let token = csrf(&new);

    let long = "x".repeat(501);
    let refused = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", &long)],
    );
    assert_status(&refused, 200);
    assert!(refused.contains("at most 500 characters"), "{refused}");
    assert_status(
        &post(
            address,
            &session,
            &format!("{LIST}/novo"),
            &[("csrf", "wrong"), ("description", "")],
        ),
        403,
    );

    let created = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", " Doação fictícia ")],
    );
    assert_status(&created, 303);
    let batch = location(&created);
    assert_eq!(batch, format!("{LIST}/1"));
    let page = request(address, "GET", &batch, &session, "");
    assert_status(&page, 200);
    assert!(page.contains("Batch 1"));
    assert!(page.contains("value=\"Doação fictícia\""), "trimmed");
    assert!(page.contains("by cataloguer."));
    assert!(page.contains("This batch has no entries yet."));

    let saved = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "describe"),
            ("description", "Estante 3"),
        ],
    );
    assert_eq!(location(&saved), format!("{batch}?salvo=1"));
    let second = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", "")],
    );
    assert_eq!(location(&second), format!("{LIST}/2"));

    let list = request(address, "GET", LIST, &session, "");
    let first = list.find(&format!("href=\"{LIST}/2\"")).unwrap();
    assert!(
        first < list.find(&format!("href=\"{LIST}/1\"")).unwrap(),
        "newest first"
    );
    assert!(list.contains("Estante 3"));
    assert!(list.contains("0 entries"));
    let found = request(
        address,
        "GET",
        &format!("{LIST}?filtro=estante"),
        &session,
        "",
    );
    assert!(found.contains(&format!("href=\"{LIST}/1\"")));
    assert!(!found.contains(&format!("href=\"{LIST}/2\"")));
    let none = request(address, "GET", &format!("{LIST}?filtro=nada"), &session, "");
    assert!(none.contains("No batch matches."));
}

#[test]
fn a_batch_is_deleted_on_the_second_click_and_its_number_is_not_given_again() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/novo"),
        &session,
        "",
    ));
    for _ in 0..2 {
        let created = post(
            address,
            &session,
            &format!("{LIST}/novo"),
            &[("csrf", &token), ("description", "")],
        );
        assert_status(&created, 303);
    }
    let batch = format!("{LIST}/1");
    let asked = post(
        address,
        &session,
        &batch,
        &[("csrf", &token), ("action", "delete"), ("description", "")],
    );
    assert_status(&asked, 200);
    assert!(asked.contains("value=\"delete-confirmed\""));
    let deleted = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "delete-confirmed"),
            ("description", ""),
        ],
    );
    assert_eq!(location(&deleted), format!("{LIST}?apagado=1"));
    let list = request(address, "GET", &location(&deleted), &session, "");
    assert!(list.contains("Batch 1 was deleted."));
    assert_status(&request(address, "GET", &batch, &session, ""), 404);
    let again = post(
        address,
        &session,
        &batch,
        &[
            ("csrf", &token),
            ("action", "delete-confirmed"),
            ("description", ""),
        ],
    );
    assert_status(&again, 404);
    let third = post(
        address,
        &session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", "")],
    );
    assert_eq!(
        location(&third),
        format!("{LIST}/3"),
        "a number is not given again"
    );
}

/// Posts a multipart form, as the list box sends it.
fn multipart(address: SocketAddr, session: &str, path: &str, fields: &[(&str, &str)]) -> String {
    let boundary = "elzevir-test-boundary";
    let mut body = String::new();
    for (name, value) in fields {
        write!(
            body,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
        .unwrap();
    }
    write!(body, "--{boundary}--\r\n").unwrap();
    let headers = format!("{session}Content-Type: multipart/form-data; boundary={boundary}\r\n");
    request(address, "POST", path, &headers, &body)
}

/// The barcodes of the batch screen's entries, in order.
fn barcodes(page: &str) -> Vec<&str> {
    page.split("name=\"entry\" value=\"")
        .skip(1)
        .map(|row| {
            // The cells after the box: call number, barcode, Item type, branch.
            row.split("<td>")
                .nth(2)
                .unwrap()
                .split_once("</td>")
                .unwrap()
                .0
        })
        .collect()
}

/// The entry number of the row at `position` (from 0) on the batch screen.
fn entry(page: &str, position: usize) -> &str {
    page.split("name=\"entry\" value=\"")
        .nth(position + 1)
        .unwrap()
        .split_once('"')
        .unwrap()
        .0
}

/// A new batch with the Items of `list` added; its address, the page and the token.
fn batch_with(address: SocketAddr, session: &str, list: &str) -> (String, String, String) {
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/novo"),
        session,
        "",
    ));
    let created = post(
        address,
        session,
        &format!("{LIST}/novo"),
        &[("csrf", &token), ("description", "")],
    );
    let batch = location(&created);
    let page = multipart(
        address,
        session,
        &format!("{batch}/adicionar"),
        &[("csrf", &token), ("kind", "barcodes"), ("list", list)],
    );
    assert_status(&page, 200);
    (batch, page, token)
}

#[test]
fn items_are_added_by_list_in_its_order_and_unknown_lines_stay_in_the_box() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let (batch, added, token) = batch_with(address, &session, "FICT-E2 FICT-E1\nFICT-E2 NADA-1");
    assert!(
        added.contains("2 entries were added at the end of the batch."),
        "{added}"
    );
    assert!(added.contains("1 line repeated an earlier one and was added once."));
    assert!(added.contains("<code>NADA-1</code>"));
    assert!(
        added.contains(">NADA-1</textarea>"),
        "not found lines stay in the box"
    );
    assert_eq!(barcodes(&added), ["FICT-E2", "FICT-E1"]);
    let add = format!("{batch}/adicionar");
    let again = multipart(
        address,
        &session,
        &add,
        &[
            ("csrf", &token),
            ("kind", "barcodes"),
            ("list", "fict-e3 FICT-E2"),
        ],
    );
    assert_eq!(
        barcodes(&again),
        ["FICT-E2", "FICT-E1", "FICT-E3", "FICT-E2"]
    );
    assert_status(
        &multipart(
            address,
            &session,
            &add,
            &[("csrf", "wrong"), ("list", "FICT-E3")],
        ),
        403,
    );
    let labels = sign_in(address, "labels");
    assert_status(
        &multipart(
            address,
            &labels,
            &add,
            &[("csrf", &token), ("list", "FICT-E3")],
        ),
        403,
    );
}

#[test]
fn entries_are_moved_removed_and_de_duplicated() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let (batch, _, token) = batch_with(address, &session, "FICT-E2 FICT-E1 FICT-E3");
    let again = multipart(
        address,
        &session,
        &format!("{batch}/adicionar"),
        &[("csrf", &token), ("kind", "barcodes"), ("list", "FICT-E2")],
    );
    assert_eq!(
        barcodes(&again),
        ["FICT-E2", "FICT-E1", "FICT-E3", "FICT-E2"]
    );

    let entries = format!("{batch}/entradas");
    let third = entry(&again, 2).to_owned();
    let moved = post(
        address,
        &session,
        &entries,
        &[
            ("csrf", &token),
            ("pagina", "1"),
            ("action", "up"),
            ("entry", &third),
        ],
    );
    assert_eq!(
        barcodes(&moved),
        ["FICT-E2", "FICT-E3", "FICT-E1", "FICT-E2"]
    );
    assert!(
        moved.contains(&format!(
            "value=\"{third}\" id=\"label-entry-{third}\" checked"
        )),
        "a moved entry stays checked"
    );

    let cleaned = post(
        address,
        &session,
        &entries,
        &[("csrf", &token), ("pagina", "1"), ("action", "duplicates")],
    );
    assert!(cleaned.contains("1 repeated entry was removed"));
    assert_eq!(barcodes(&cleaned), ["FICT-E2", "FICT-E3", "FICT-E1"]);
    let none = post(
        address,
        &session,
        &entries,
        &[("csrf", &token), ("pagina", "1"), ("action", "duplicates")],
    );
    assert!(none.contains("The batch has no repeated Items."));

    let first = entry(&cleaned, 0).to_owned();
    let last = entry(&cleaned, 2).to_owned();
    let removed = post(
        address,
        &session,
        &entries,
        &[
            ("csrf", &token),
            ("pagina", "1"),
            ("action", "remove"),
            ("entry", &first),
            ("entry", &last),
        ],
    );
    assert!(removed.contains("2 entries were removed."));
    assert_eq!(barcodes(&removed), ["FICT-E3"]);
    let nothing = post(
        address,
        &session,
        &entries,
        &[("csrf", &token), ("pagina", "1"), ("action", "remove")],
    );
    assert!(nothing.contains("Choose at least one entry first."));
    assert_status(
        &post(
            address,
            &session,
            &format!("{LIST}/99/entradas"),
            &[("csrf", &token), ("action", "duplicates")],
        ),
        404,
    );
}

#[test]
fn the_ways_in_offer_their_items_to_a_chosen_or_new_batch() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let choose = format!("{LIST}/adicionar");

    let empty = request(address, "GET", &choose, &session, "");
    assert_status(&empty, 200);
    assert!(empty.contains("No Item was chosen"));
    let family = request(address, "GET", &format!("{choose}?head=w1"), &session, "");
    assert!(
        family.contains("3 Items will be added at the end of the batch."),
        "{family}"
    );
    assert!(
        family.contains("<option value=\"new\" selected>"),
        "no batch yet"
    );
    let token = csrf(&family);
    let created = post(
        address,
        &session,
        &choose,
        &[
            ("csrf", &token),
            ("item", "3"),
            ("item", "1"),
            ("batch", "new"),
            ("description", "Seleção"),
        ],
    );
    assert_eq!(location(&created), format!("{LIST}/1?adicionados=2"));
    let opened = request(address, "GET", &location(&created), &session, "");
    assert!(opened.contains("2 entries were added at the end of the batch."));
    assert_eq!(barcodes(&opened), ["FICT-E3", "FICT-E1"]);
    assert!(opened.contains("value=\"Seleção\""));

    let offered = request(address, "GET", &format!("{choose}?item=2"), &session, "");
    assert!(offered.contains("<option value=\"1\" selected>1 · Seleção (2 entries)</option>"));
    let added = post(
        address,
        &session,
        &choose,
        &[
            ("csrf", &token),
            ("item", "2"),
            ("batch", "1"),
            ("description", ""),
        ],
    );
    assert_eq!(location(&added), format!("{LIST}/1?adicionados=1"));
    let gone = post(
        address,
        &session,
        &choose,
        &[
            ("csrf", &token),
            ("item", "2"),
            ("batch", "9"),
            ("description", ""),
        ],
    );
    assert_status(&gone, 200);
    assert!(gone.contains("This batch no longer exists."));
    assert_status(
        &post(
            address,
            &session,
            &choose,
            &[("csrf", &token), ("item", "x"), ("batch", "1")],
        ),
        400,
    );
    assert_status(
        &request(address, "GET", &choose, &sign_in(address, "labels"), ""),
        403,
    );

    // The item batches report offers its Items to a label batch.
    let report = multipart(
        address,
        &session,
        "/equipe/acervo/exemplares/lote/leitura",
        &[
            ("csrf", &token),
            ("kind", "barcodes"),
            ("list", "FICT-E2 FICT-E1"),
        ],
    );
    assert_status(&report, 200);
    assert!(report.contains(
        "<form method=\"get\" action=\"/equipe/etiquetas/lotes/adicionar\" class=\"item-batch-labels\">\n    <input type=\"hidden\" name=\"item\" value=\"2\"><input type=\"hidden\" name=\"item\" value=\"1\">"
    ), "{report}");
}

#[test]
fn the_item_grid_can_offer_new_items_to_a_label_batch() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let grid = "/equipe/acervo/instancia/1/exemplares";
    let cataloguer = request(address, "GET", grid, &sign_in(address, "cataloguer"), "");
    assert_status(&cataloguer, 200);
    assert!(
        cataloguer.contains("<p class=\"grid-label-batch\" hidden><a href=\"/equipe/etiquetas/impressao\" data-labels=\"/equipe/etiquetas/impressao\">Print the labels of the new Items</a> <a href=\"/equipe/etiquetas/lotes/adicionar\" data-labels=\"/equipe/etiquetas/lotes/adicionar\">Add the new Items to a label batch</a></p>"),
        "{cataloguer}"
    );
}

#[test]
fn a_batch_prints_from_a_chosen_position_with_a_preview_and_a_report() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let (batch, page, _) = batch_with(address, &session, "FICT-E1 FICT-E2 FICT-E3");
    let print = format!("{batch}/impressao");
    assert!(page.contains(&format!("<a class=\"currency-link\" href=\"{print}\">")));

    let form = request(address, "GET", &print, &session, "");
    assert_status(&form, 200);
    // The factory design and sheet are the defaults, so they are chosen.
    assert!(form.contains("selected>Spine label</option>"), "{form}");
    assert!(form.contains("selected>A4, 65 labels</option>"));
    assert!(form.contains("<option value=\"\" selected>None</option>"));
    assert_eq!(form.matches("name=\"inicio\"").count(), 65);
    assert!(form.contains("value=\"1\" checked>"));
    assert!(form.contains("Items: 3. Labels: 3. Pages: 1."));
    assert!(form.contains("<svg"), "the first page is drawn");
    assert!(form.contains("Every label prints as the design asks."));

    // From position 64 the third Item starts a second page; the positions before are used.
    let later = request(address, "GET", &format!("{print}?inicio=64"), &session, "");
    assert!(later.contains("Items: 3. Labels: 3. Pages: 2."));
    assert_eq!(later.matches("label-print-position is-used").count(), 63);
    assert!(later.contains("value=\"64\" checked>"));
    // A position past the sheet starts at the first.
    let past = request(address, "GET", &format!("{print}?inicio=66"), &session, "");
    assert!(past.contains("value=\"1\" checked>"));

    assert_status(
        &request(
            address,
            "GET",
            &format!("{LIST}/999/impressao"),
            &session,
            "",
        ),
        404,
    );
    let labels = sign_in(address, "labels");
    assert_status(&request(address, "GET", &print, &labels, ""), 403);
}

#[test]
fn a_batch_downloads_as_a_pdf_with_its_warnings_counted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let (batch, _, _) = batch_with(address, &session, "FICT-E1 FICT-E2");
    let form = request(address, "GET", &format!("{batch}/impressao"), &session, "");
    assert!(form.contains(&format!("formaction=\"{batch}/impressao/pdf\"")));
    let pdf = request(
        address,
        "GET",
        &format!("{batch}/impressao/pdf?inicio=3"),
        &session,
        "",
    );
    assert_status(&pdf, 200);
    let head = pdf.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
    assert!(head.contains("content-type: application/pdf"), "{head}");
    let number = batch.rsplit('/').next().unwrap();
    assert!(head.contains(&format!("filename=\"etiquetas-lote-{number}.pdf\"")));
    assert!(head.contains("x-elzevir-label-warnings: 0"), "{head}");
    assert!(pdf.contains("%PDF-"));

    // An empty batch has nothing to print: back to the form, which says so.
    let (empty, _, _) = batch_with(address, &session, "NOT-THERE");
    let back = request(
        address,
        "GET",
        &format!("{empty}/impressao/pdf?inicio=2"),
        &session,
        "",
    );
    assert_status(&back, 303);
    assert_eq!(location(&back), format!("{empty}/impressao?inicio=2"));
}

#[test]
fn checked_entries_and_listed_items_print_on_their_own() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let (batch, page, token) = batch_with(address, &session, "FICT-E1 FICT-E2 FICT-E3");
    let entries = format!("{batch}/entradas");
    let print = |checked: &[&str]| {
        let mut fields = vec![
            ("csrf", token.as_str()),
            ("pagina", "1"),
            ("action", "print"),
        ];
        fields.extend(checked.iter().map(|entry| ("entry", *entry)));
        post(address, &session, &entries, &fields)
    };
    let nothing = print(&[]);
    assert_status(&nothing, 200);
    assert!(nothing.contains("Choose at least one entry first."));

    let chosen = print(&[entry(&page, 2), entry(&page, 0)]);
    assert_status(&chosen, 303);
    let listed = location(&chosen);
    assert!(
        listed.starts_with("/equipe/etiquetas/impressao?item="),
        "{listed}"
    );
    assert_eq!(listed.matches("item=").count(), 2, "in batch order");
    let form = request(address, "GET", &listed, &session, "");
    assert_status(&form, 200);
    assert!(form.contains("<h2 id=\"label-print-title\">Print labels</h2>"));
    assert!(form.contains("Items: 2. Labels: 2. Pages: 1."));
    assert_eq!(
        form.matches("<input type=\"hidden\" name=\"item\"").count(),
        2
    );
    assert!(form.contains("formaction=\"/equipe/etiquetas/impressao/pdf\""));

    let query = listed.split_once('?').unwrap().1;
    let pdf = request(
        address,
        "GET",
        &format!("/equipe/etiquetas/impressao/pdf?{query}"),
        &session,
        "",
    );
    assert_status(&pdf, 200);
    assert!(pdf.contains("filename=\"etiquetas.pdf\""));

    let none = request(address, "GET", "/equipe/etiquetas/impressao", &session, "");
    assert!(none.contains("No Item was chosen"));
    assert!(!none.contains("/impressao/pdf\""), "nothing to download");
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/etiquetas/impressao?item=x",
            &session,
            "",
        ),
        400,
    );
}

#[test]
fn a_batch_downloads_as_a_csv_with_a_header_row() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let (batch, _, _) = batch_with(address, &session, "FICT-E1 FICT-E2 FICT-E3");
    let form = request(address, "GET", &format!("{batch}/impressao"), &session, "");
    assert!(form.contains(&format!("formaction=\"{batch}/impressao/csv\"")));
    let csv = request(
        address,
        "GET",
        &format!("{batch}/impressao/csv"),
        &session,
        "",
    );
    assert_status(&csv, 200);
    let (head, body) = csv.split_once("\r\n\r\n").unwrap();
    let head = head.to_ascii_lowercase();
    assert!(
        head.contains("content-type: text/csv; charset=utf-8"),
        "{head}"
    );
    let number = batch.rsplit('/').next().unwrap();
    assert!(head.contains(&format!("filename=\"etiquetas-lote-{number}.csv\"")));
    // The factory spine design prints the call number only, which two Items lack.
    assert_eq!(body, "\u{feff}Call number\r\n869.3 F445e\r\n\r\n\r\n");

    let (empty, _, _) = batch_with(address, &session, "NOT-THERE");
    let back = request(
        address,
        "GET",
        &format!("{empty}/impressao/csv"),
        &session,
        "",
    );
    assert_status(&back, 303);
}

#[test]
fn the_quick_spine_labels_print_through_the_default_design() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let pdf = request(
        address,
        "GET",
        "/equipe/acervo/lote/etiquetas?head=w1",
        &session,
        "",
    );
    assert_status(&pdf, 200);
    let head = pdf.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
    assert!(head.contains("filename=\"etiquetas.pdf\""), "{head}");
    assert!(head.contains("x-elzevir-without-call-number: 2"), "{head}");
    // Only the defaults' print reports warnings; the built-in template does not.
    assert!(head.contains("x-elzevir-label-warnings: 0"), "{head}");
    assert!(pdf.contains("%PDF-"));
}

#[test]
fn one_items_label_prints_from_the_batches_tab() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "cataloguer");
    let tab = request(address, "GET", LIST, &session, "");
    assert!(tab.contains("<form method=\"get\" action=\"/equipe/etiquetas/etiqueta\""));

    let pdf = request(
        address,
        "GET",
        "/equipe/etiquetas/etiqueta?codigo=fict-e1&inicio=12",
        &session,
        "",
    );
    assert_status(&pdf, 200);
    let head = pdf.split_once("\r\n\r\n").unwrap().0.to_ascii_lowercase();
    assert!(head.contains("filename=\"etiqueta.pdf\""), "{head}");
    assert!(head.contains("x-elzevir-label-warnings: 0"), "{head}");

    let missing = request(
        address,
        "GET",
        "/equipe/etiquetas/etiqueta?codigo=NO-SUCH&inicio=1",
        &session,
        "",
    );
    assert_status(&missing, 303);
    let back = location(&missing);
    assert_eq!(back, format!("{LIST}?sem_exemplar=NO-SUCH"));
    let told = request(address, "GET", &back, &session, "");
    assert!(told.contains("No Item has the barcode NO-SUCH."));
    assert!(told.contains("name=\"codigo\" value=\"NO-SUCH\""));

    let labels = sign_in(address, "labels");
    assert_status(
        &request(
            address,
            "GET",
            "/equipe/etiquetas/etiqueta?codigo=FICT-E1",
            &labels,
            "",
        ),
        403,
    );
}

#[test]
fn the_printing_defaults_show_on_the_batches_tab_and_change_with_labels_and_cards() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let cataloguer = sign_in(address, "cataloguer");
    let shown = request(address, "GET", LIST, &cataloguer, "");
    assert!(
        shown.contains("<dt>Label design</dt><dd>Spine label</dd>"),
        "{shown}"
    );
    assert!(shown.contains("<dd>A4, 65 labels</dd>"));
    assert!(!shown.contains("action=\"/equipe/etiquetas/lotes/padroes\""));

    let both = sign_in(address, "both");
    let tab = request(address, "GET", LIST, &both, "");
    assert!(tab.contains("action=\"/equipe/etiquetas/lotes/padroes\""));
    let token = csrf(&tab);
    let selected = |page: &str, name: &str| -> String {
        let select = page
            .split_once(&format!("<select name=\"{name}\""))
            .unwrap()
            .1
            .split_once("</select>")
            .unwrap()
            .0;
        select
            .split("<option value=\"")
            .find(|option| option.contains("\" selected>"))
            .unwrap()
            .split_once('"')
            .unwrap()
            .0
            .to_owned()
    };
    let (design, sheet) = (selected(&tab, "desenho"), selected(&tab, "folha"));
    let saved = post(
        address,
        &both,
        "/equipe/etiquetas/lotes/padroes",
        &[("csrf", &token), ("desenho", &design), ("folha", &sheet)],
    );
    assert_status(&saved, 303);
    let told = request(address, "GET", &location(&saved), &both, "");
    assert!(told.contains("The printing defaults were saved."));

    let refused = post(
        address,
        &both,
        "/equipe/etiquetas/lotes/padroes",
        &[("csrf", &token), ("desenho", "999"), ("folha", &sheet)],
    );
    let told = request(address, "GET", &location(&refused), &both, "");
    assert!(told.contains("codes-refused"), "{told}");
    // A query cannot put other words on the page.
    let other = request(
        address,
        "GET",
        &format!("{LIST}?padroes=label-batches-title"),
        &both,
        "",
    );
    assert!(!other.contains("codes-refused"));

    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/novo"),
        &cataloguer,
        "",
    ));
    let forbidden = post(
        address,
        &cataloguer,
        "/equipe/etiquetas/lotes/padroes",
        &[("csrf", &token), ("desenho", &design), ("folha", &sheet)],
    );
    assert_status(&forbidden, 403);
}
