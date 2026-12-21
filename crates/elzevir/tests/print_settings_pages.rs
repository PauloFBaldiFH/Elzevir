// SPDX-License-Identifier: GPL-3.0-or-later
//! The sheets and printer adjustments pages through the running server
//! (docs/specs/catalog/labels.md, items 10 to 25).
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

/// A staff member with the labels and cards permission and one at the desk without it.
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("labels", Permission::LabelsAndCards),
        ("desk", Permission::OperateDesk),
        ("reports", Permission::ReportStudio),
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

const LIST: &str = "/equipe/etiquetas/ajustes";
const SHEETS: &str = "/equipe/etiquetas/folhas";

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

/// Posts the adjustment form to `path` with `fields` after the token.
fn send(
    address: SocketAddr,
    session: &str,
    token: &str,
    path: &str,
    fields: &[(&str, &str)],
) -> String {
    let mut all = vec![("csrf", token)];
    all.extend_from_slice(fields);
    post(address, session, path, &all)
}

fn laser<'a>(name: &'a str, across: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("name", name),
        ("tray", "Manual"),
        ("unit", "mm"),
        ("typed_in", "mm"),
        ("offset_across", across),
        ("offset_down", "-0.3"),
        ("creep_across", ""),
        ("creep_down", "0"),
    ]
}

#[test]
fn printer_adjustments_are_added_changed_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");

    let home = request(address, "GET", "/equipe/etiquetas", &labels, "");
    assert_status(&home, 303);
    assert_eq!(location(&home), "/equipe/etiquetas/desenhos");
    let empty = request(address, "GET", LIST, &labels, "");
    assert_status(&empty, 200);
    assert!(empty.contains("No printer adjustments yet"), "{empty}");
    let new = request(address, "GET", &format!("{LIST}/nova"), &labels, "");
    assert_status(&new, 200);
    let token = csrf(&new);

    // Added, then shown in its unit; the list sums it up.
    let added = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser(" Laser da sala ", "1,5"),
    );
    assert_status(&added, 303);
    let page = location(&added);
    assert!(page.ends_with("?salvo=1"), "{page}");
    let shown = request(address, "GET", &page, &labels, "");
    assert!(shown.contains("Saved."), "{shown}");
    assert!(shown.contains("value=\"Laser da sala\""), "{shown}");
    assert!(
        shown.contains("name=\"offset_across\" value=\"1.5\""),
        "{shown}"
    );
    assert!(
        shown.contains("name=\"creep_across\" value=\"0\""),
        "{shown}"
    );
    let listed = request(address, "GET", LIST, &labels, "");
    assert!(
        listed.contains("Offset 1.5 → -0.3 ↓ · creep 0 → 0 ↓ (mm)"),
        "{listed}"
    );
    let path = page.trim_end_matches("?salvo=1").to_owned();

    // Changing the unit without script reads the lengths in the unit they were typed in.
    let mut in_cm = laser("Laser da sala", "1.5");
    in_cm[2] = ("unit", "cm");
    in_cm.push(("row_version", "1"));
    let saved = send(address, &labels, &token, &path, &in_cm);
    assert_status(&saved, 303);
    let shown = request(address, "GET", &path, &labels, "");
    assert!(
        shown.contains("name=\"offset_across\" value=\"0.15\""),
        "{shown}"
    );
    assert!(shown.contains("name=\"typed_in\" value=\"cm\""), "{shown}");

    // A stale form is refused.
    let stale = send(address, &labels, &token, &path, &in_cm);
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this"), "{stale}");

    // Retired, then deleted with a second click.
    let retire = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "2"), ("action", "retire")],
    );
    assert_status(&retire, 303);
    let listed = request(address, "GET", LIST, &labels, "");
    assert!(listed.contains("Retired"), "{listed}");
    let ask = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "3"), ("action", "delete")],
    );
    assert_status(&ask, 200);
    assert!(ask.contains("Delete for good?"), "{ask}");
    let deleted = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "3"), ("action", "delete-confirmed")],
    );
    assert_status(&deleted, 303);
    let after = request(address, "GET", &location(&deleted), &labels, "");
    assert!(after.contains("Laser da sala deleted."), "{after}");
    assert_status(&request(address, "GET", &path, &labels, ""), 404);
}

#[test]
fn refusals_keep_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &labels,
        "",
    ));
    let first = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Laser da sala", "1"),
    );
    assert_status(&first, 303);

    // Refusals keep what was typed and mark the field.
    let name_taken = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("LASER DA SALA", "1"),
    );
    assert_status(&name_taken, 422);
    assert!(
        name_taken.contains("Another one already has this name."),
        "{name_taken}"
    );
    let far = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Jato", "51"),
    );
    assert_status(&far, 422);
    assert!(far.contains("up to 50 mm either way"), "{far}");
    assert!(far.contains("value=\"51\""), "{far}");
    let word = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Jato", "um"),
    );
    assert_status(&word, 422);
    assert!(word.contains("Write a number"), "{word}");
}

#[test]
fn forged_forms_and_other_permissions_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let desk = sign_in(address, "desk");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &labels,
        "",
    ));

    let unit = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &[("name", "X"), ("unit", "agate")],
    );
    assert_status(&unit, 400);
    let forged = send(
        address,
        &labels,
        "forged",
        &format!("{LIST}/nova"),
        &laser("X", "0"),
    );
    assert_status(&forged, 403);
    assert_status(&request(address, "GET", LIST, &desk, ""), 403);
    assert_status(&request(address, "GET", SHEETS, &desk, ""), 403);
    // The desk keeps card batches only (docs/specs/circulation/patron-cards.md, item 37).
    let home = request(address, "GET", "/equipe/etiquetas", &desk, "");
    assert!(
        home.contains("/equipe/etiquetas/lotes/carteirinhas"),
        "{home}"
    );
    let buyer = sign_in(address, "reports");
    assert_status(
        &request(address, "GET", "/equipe/etiquetas", &buyer, ""),
        403,
    );
    let desk_post = send(
        address,
        &desk,
        "x",
        &format!("{LIST}/nova"),
        &laser("X", "0"),
    );
    assert_status(&desk_post, 403);
    assert_status(&request(address, "GET", LIST, "", ""), 303);

    // The Catalog hub page offers the pages to those who may open one of them.
    let bar = |session: &str| request(address, "GET", "/equipe/modulo/catalogo", session, "");
    assert!(bar(&labels).contains("/equipe/etiquetas"));
    assert!(bar(&desk).contains("/equipe/etiquetas"));
    assert!(!bar(&buyer).contains("/equipe/etiquetas"));
}

/// The sheet form's fields: an A4 page of `columns` × 2 labels of 38.1 × 21.2 mm, the
/// first column `left` mm from the left edge.
fn grid<'a>(name: &'a str, columns: &'a str, left: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("kind", "labels"),
        ("name", name),
        ("description", ""),
        ("unit", "mm"),
        ("typed_in", "mm"),
        ("page_size", "a4"),
        ("page_width", ""),
        ("page_height", ""),
        ("label_width", "38.1"),
        ("label_height", "21.2"),
        ("columns", columns),
        ("rows", "2"),
        ("top_padding", "1"),
        ("left_padding", "1"),
        ("top_margin", "10.7"),
        ("left_margin", left),
        ("column_gap", "2.5"),
        ("row_gap", "0"),
        ("adjustment", ""),
    ]
}

fn with<'a>(
    mut fields: Vec<(&'a str, &'a str)>,
    extra: &[(&'a str, &'a str)],
) -> Vec<(&'a str, &'a str)> {
    for (name, value) in extra {
        fields.retain(|(each, _)| each != name);
        fields.push((name, value));
    }
    fields
}

#[test]
fn sheets_are_listed_previewed_added_and_changed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let new_sheet = format!("{SHEETS}/nova");

    // The factory sheets, named in the reader's language.
    let listed = request(address, "GET", SHEETS, &labels, "");
    assert_status(&listed, 200);
    assert!(
        listed.contains("A4, 65 labels") && listed.contains("A4, 10 ID-1 cards"),
        "{listed}"
    );
    assert!(listed.contains("A4 · 5 × 13 · 38.1 × 21.2 mm"), "{listed}");
    let blank = request(address, "GET", &new_sheet, &labels, "");
    assert_eq!(
        blank.matches("class=\"preview-label\"").count(),
        65,
        "{blank}"
    );
    let token = csrf(&blank);

    // "Update preview" draws the posted grid without saving.
    let preview = send(
        address,
        &labels,
        &token,
        &new_sheet,
        &with(grid("Pimaco", "3", "4.7"), &[("action", "preview")]),
    );
    assert_status(&preview, 200);
    assert_eq!(
        preview.matches("class=\"preview-label\"").count(),
        6,
        "{preview}"
    );
    assert!(preview.contains("class=\"preview-padding\""), "{preview}");
    // After a change of unit, the preview shows the values converted.
    let in_inches = send(
        address,
        &labels,
        &token,
        &new_sheet,
        &with(
            grid("Pimaco", "3", "25.4"),
            &[("unit", "in"), ("action", "preview")],
        ),
    );
    assert!(
        in_inches.contains("name=\"left_margin\" value=\"1\""),
        "{in_inches}"
    );
    assert!(
        in_inches.contains("name=\"typed_in\" value=\"in\""),
        "{in_inches}"
    );

    // A column that starts off the page is refused on its field, by how much.
    let off = send(
        address,
        &labels,
        &token,
        &new_sheet,
        &grid("Pimaco", "5", "50"),
    );
    assert_status(&off, 422);
    assert!(
        off.contains("The last column would start off the page, 2.4 mm past its right edge."),
        "{off}"
    );
    assert!(off.contains("value=\"50\""), "{off}");
    assert!(
        !off.contains("sheet-preview\""),
        "no preview of a refused grid"
    );

    // One that ends past the edge is saved, with a warning.
    let saved = send(
        address,
        &labels,
        &token,
        &new_sheet,
        &grid("Pimaco", "5", "10"),
    );
    assert_status(&saved, 303);
    let page = location(&saved);
    let shown = request(address, "GET", &page, &labels, "");
    assert!(
        shown.contains("The last column ends 0.5 mm past the page"),
        "{shown}"
    );
    assert!(shown.contains("<option value=\"a4\" selected>"), "{shown}");
    assert!(
        shown.contains("class=\"preview-label preview-off\""),
        "{shown}"
    );
    let name_taken = send(
        address,
        &labels,
        &token,
        &new_sheet,
        &grid("PIMACO", "5", "4.7"),
    );
    assert_status(&name_taken, 422);
    assert!(
        name_taken.contains("Another one already has this name."),
        "{name_taken}"
    );
}

#[test]
fn a_sheet_keeps_its_kind_and_is_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let new_sheet = format!("{SHEETS}/nova");
    let token = csrf(&request(address, "GET", &new_sheet, &labels, ""));
    let saved = send(
        address,
        &labels,
        &token,
        &new_sheet,
        &grid("Pimaco", "5", "10"),
    );
    assert_status(&saved, 303);
    let path = location(&saved).trim_end_matches("?salvo=1").to_owned();

    // The kind stays; another unit keeps the sizes typed.
    let edited = send(
        address,
        &labels,
        &token,
        &path,
        &with(
            grid("Pimaco", "5", "10"),
            &[("kind", "cards"), ("unit", "cm"), ("row_version", "1")],
        ),
    );
    assert_status(&edited, 303);
    let shown = request(address, "GET", &path, &labels, "");
    assert!(
        shown.contains("name=\"label_width\" value=\"3.81\""),
        "{shown}"
    );
    let listed = request(address, "GET", SHEETS, &labels, "");
    assert!(listed.contains("A4 · 5 × 2 · 3.81 × 2.12 cm"), "{listed}");
    assert!(
        !listed.contains("Patron cards</td>\n    <td class=\"print-summary\">A4 · 5 × 2"),
        "{listed}"
    );

    // Retired, then deleted with a second click.
    let retired = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "2"), ("action", "retire")],
    );
    assert_status(&retired, 303);
    let ask = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "3"), ("action", "delete")],
    );
    assert!(ask.contains("Delete for good?"), "{ask}");
    let deleted = send(
        address,
        &labels,
        &token,
        &path,
        &[("row_version", "3"), ("action", "delete-confirmed")],
    );
    assert_status(&deleted, 303);
    let after = request(address, "GET", &location(&deleted), &labels, "");
    assert!(after.contains("Pimaco deleted."), "{after}");
}

#[test]
fn a_factory_sheet_keeps_its_name_until_renamed_and_takes_an_adjustment() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &labels,
        "",
    ));
    let added = send(
        address,
        &labels,
        &token,
        &format!("{LIST}/nova"),
        &laser("Laser", "5"),
    );
    assert_status(&added, 303);

    let factory = format!("{SHEETS}/1");
    let form = request(address, "GET", &factory, &labels, "");
    assert!(form.contains("placeholder=\"A4, 65 labels\""), "{form}");
    assert!(
        form.contains("<option value=\"1\">Laser</option>"),
        "{form}"
    );
    let fields = with(
        grid("", "5", "4.7"),
        &[("row_version", "1"), ("adjustment", "1")],
    );
    let saved = send(address, &labels, &token, &factory, &fields);
    assert_status(&saved, 303);
    let form = request(address, "GET", &factory, &labels, "");
    assert!(
        form.contains("<option value=\"1\" selected>Laser</option>"),
        "{form}"
    );
    let listed = request(address, "GET", SHEETS, &labels, "");
    assert!(listed.contains("A4, 65 labels"), "{listed}");
    let adjustment = request(address, "GET", &format!("{LIST}/1"), &labels, "");
    assert!(adjustment.contains("One sheet uses it."), "{adjustment}");

    // The preview applies the default adjustment: the first box moves 5 mm right, 0.3 up.
    assert!(form.contains("x=\"9700\" y=\"10400\""), "{form}");
    let renamed = send(
        address,
        &labels,
        &token,
        &factory,
        &with(
            fields,
            &[("name", "Etiqueta lombada"), ("row_version", "2")],
        ),
    );
    assert_status(&renamed, 303);
    let listed = request(address, "GET", SHEETS, &labels, "");
    assert!(
        listed.contains("Etiqueta lombada") && !listed.contains("A4, 65 labels"),
        "{listed}"
    );
}

#[test]
fn the_default_labels_sheet_cannot_be_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let factory = format!("{SHEETS}/1");
    let token = csrf(&request(address, "GET", &factory, &labels, ""));
    // The factory labels sheet is the printing default (labels.md, item 65); the store
    // tests cover a sheet that only label designs name (item 38).
    let refused = send(
        address,
        &labels,
        &token,
        &factory,
        &[("row_version", "1"), ("action", "delete-confirmed")],
    );
    assert!(
        refused.contains("default for printing labels, so it cannot be retired or deleted"),
        "{refused}"
    );
    let listed = request(address, "GET", SHEETS, &labels, "");
    assert!(listed.contains("A4, 65 labels"), "{listed}");
}
