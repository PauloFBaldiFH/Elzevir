// SPDX-License-Identifier: GPL-3.0-or-later
//! The label design pages through the running server (docs/specs/catalog/labels.md,
//! items 32 to 38, 48 and 49).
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

const LIST: &str = "/equipe/etiquetas/desenhos";
const NEW: &str = "/equipe/etiquetas/desenhos/novo";
/// The start of the Typst drawing of an A4 page, in points.
const A4_DRAWING: &str = "<svg viewBox=\"0 0 595.27";

/// The fields of a new design's form as the page fills it (item 37), named `name`.
fn koha_new(name: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = [
        ("name", name),
        ("description", ""),
        ("sheet", ""),
        ("arrangement", "BAR"),
        ("symbology", "CODE39"),
        ("barcode_width", "800"),
        ("bar_height", "200"),
        ("font", "serif"),
        ("size", "10"),
        ("line_spacing", "100"),
        ("across", "left"),
        ("down", "top"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    for (index, part) in [
        "title",
        "main-contributor",
        "isbn",
        "issn",
        "item-type",
        "barcode",
        "call-number",
    ]
    .into_iter()
    .enumerate()
    {
        let lines = if index == 0 { "2" } else { "1" };
        for (key, value) in [
            (String::new(), "1"),
            ("-part-0".to_owned(), part),
            ("-style".to_owned(), "regular"),
            ("-lines".to_owned(), lines),
        ] {
            fields.push((format!("element-{index}{key}"), value.to_owned()));
        }
    }
    fields
}

/// `fields` with `changes` set (added when missing).
fn with(mut fields: Vec<(String, String)>, changes: &[(&str, &str)]) -> Vec<(String, String)> {
    for (key, value) in changes {
        match fields.iter_mut().find(|(each, _)| each == key) {
            Some(field) => (*value).clone_into(&mut field.1),
            None => fields.push(((*key).to_owned(), (*value).to_owned())),
        }
    }
    fields
}

/// Posts `fields` after the token.
fn send(
    address: SocketAddr,
    session: &str,
    token: &str,
    path: &str,
    fields: &[(String, String)],
) -> String {
    let mut all = vec![("csrf", token)];
    all.extend(
        fields
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    );
    post(address, session, path, &all)
}

/// The label of the option selected in the select named `name`.
fn selected<'a>(page: &'a str, name: &str) -> &'a str {
    let select = page
        .split_once(&format!("<select name=\"{name}\""))
        .unwrap()
        .1;
    let select = select.split_once("</select>").unwrap().0;
    select
        .split_once(" selected>")
        .unwrap()
        .1
        .split_once('<')
        .unwrap()
        .0
}

#[test]
fn designs_are_listed_added_changed_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");

    let home = request(address, "GET", "/equipe/etiquetas", &labels, "");
    assert_status(&home, 303);
    assert_eq!(location(&home), LIST);
    let listed = request(address, "GET", LIST, &labels, "");
    assert_status(&listed, 200);
    assert!(
        listed.contains("Spine label")
            && listed.contains("Text only")
            && listed.contains("DejaVu Sans Mono, 9 pt"),
        "{listed}"
    );

    let new = request(address, "GET", NEW, &labels, "");
    assert_status(&new, 200);
    assert!(
        new.contains("Element 7") && !new.contains("Element 8"),
        "{new}"
    );
    assert_eq!(selected(&new, "element-0-part-0"), "Title");
    assert_eq!(selected(&new, "arrangement"), "Barcode only");
    let token = csrf(&new);

    let fields = with(
        koha_new("Lombada e código"),
        &[
            ("arrangement", "BIBBAR"),
            ("symbology", "CODE128"),
            ("sheet", "1"),
            ("outlines", "1"),
            ("element-0-part-1", "fixed"),
            ("element-0-text-1", "Doação"),
            ("element-6-split", "1"),
        ],
    );
    let added = send(address, &labels, &token, NEW, &fields);
    assert_status(&added, 303);
    let page = location(&added);
    assert_eq!(page, format!("{LIST}/2?salvo=1"));
    let shown = request(address, "GET", &page, &labels, "");
    assert!(
        shown.contains("Saved.") && shown.contains("value=\"Lombada e código\""),
        "{shown}"
    );
    assert_eq!(selected(&shown, "arrangement"), "Text, then barcode");
    assert_eq!(selected(&shown, "symbology"), "Code 128");
    assert_eq!(selected(&shown, "sheet"), "A4, 65 labels");
    assert_eq!(selected(&shown, "element-0-part-1"), "Fixed text");
    assert!(
        shown.contains("name=\"element-0-text-1\" value=\"Doação\""),
        "{shown}"
    );
    assert!(
        shown.contains("name=\"element-6-split\" value=\"1\" checked")
            && shown.contains("name=\"outlines\" value=\"1\" checked"),
        "{shown}"
    );

    // A save of the stored version, then a stale one.
    let edited = with(fields.clone(), &[("row_version", "1"), ("size", "12")]);
    assert_status(
        &send(address, &labels, &token, &format!("{LIST}/2"), &edited),
        303,
    );
    let stale = send(address, &labels, &token, &format!("{LIST}/2"), &edited);
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this"), "{stale}");

    let set_state = |action: &str, version: &str| {
        send(
            address,
            &labels,
            &token,
            &format!("{LIST}/2"),
            &[
                ("row_version".to_owned(), version.to_owned()),
                ("action".to_owned(), action.to_owned()),
            ],
        )
    };
    assert_status(&set_state("retire", "2"), 303);
    let listed = request(address, "GET", LIST, &labels, "");
    assert!(
        listed.contains("Retired") && listed.contains("Serif (Liberation Serif), 12 pt"),
        "{listed}"
    );
    let asked = set_state("delete", "3");
    assert_status(&asked, 200);
    assert!(asked.contains("Delete for good?"), "{asked}");
    let deleted = set_state("delete-confirmed", "3");
    assert_status(&deleted, 303);
    assert!(
        location(&deleted).starts_with(&format!("{LIST}?apagado=")),
        "{deleted}"
    );
    assert_status(
        &request(address, "GET", &format!("{LIST}/2"), &labels, ""),
        404,
    );
}

#[test]
fn element_buttons_and_refusals_keep_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(address, "GET", NEW, &labels, ""));
    let typed = with(koha_new("Doações"), &[("size", "nove")]);

    // Buttons answer with the rearranged form, nothing saved, values kept as typed.
    let moved = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("action", "down-0")]),
    );
    assert_status(&moved, 200);
    assert_eq!(selected(&moved, "element-0-part-0"), "Main contributor");
    assert_eq!(selected(&moved, "element-1-part-0"), "Title");
    assert!(
        moved.contains("name=\"element-1-lines\" value=\"2\""),
        "{moved}"
    );
    assert!(moved.contains("name=\"size\" value=\"nove\""), "{moved}");
    let added = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("action", "add")]),
    );
    assert!(added.contains("Element 8"), "{added}");
    assert_eq!(selected(&added, "element-7-part-0"), "(none)");
    let removed = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("action", "remove-0")]),
    );
    assert!(!removed.contains("Element 7"), "{removed}");
    assert_eq!(selected(&removed, "element-0-part-0"), "Main contributor");
    assert!(request(address, "GET", LIST, &labels, "").contains("Spine label"));

    let not_number = send(address, &labels, &token, NEW, &typed);
    assert_status(&not_number, 422);
    assert!(not_number.contains("Write a whole number."), "{not_number}");

    let refused = send(
        address,
        &labels,
        &token,
        NEW,
        &with(
            typed,
            &[
                ("size", "99"),
                ("element-0-split", "1"),
                ("element-2-part-1", "fixed"),
                ("sheet", "2"),
            ],
        ),
    );
    assert_status(&refused, 422);
    for message in [
        "Use a whole number from 2 to 72.",
        "Only an element whose one part is the call number can be split for the spine.",
        "A fixed text takes 1 to 200 characters.",
    ] {
        assert!(refused.contains(message), "{message}: {refused}");
    }
    assert!(refused.contains("value=\"Doações\""), "{refused}");
    // The cards sheet is not offered, and posting it is refused by the writer.
    let fixed = with(koha_new("Doações"), &[("sheet", "2")]);
    let sheet = send(address, &labels, &token, NEW, &fixed);
    assert_status(&sheet, 422);
    assert!(
        sheet.contains("The preferred sheet must be a labels sheet."),
        "{sheet}"
    );
    let empty = with(koha_new("Doações"), &[("arrangement", "BIB")]);
    let empty: Vec<_> = empty
        .into_iter()
        .filter(|(key, _)| !key.starts_with("element-"))
        .collect();
    let none = send(address, &labels, &token, NEW, &empty);
    assert!(
        none.contains("A design that prints text needs at least one element."),
        "{none}"
    );
    let first = send(address, &labels, &token, NEW, &koha_new("spine LABEL"));
    assert_status(&first, 303);
    let again = send(address, &labels, &token, NEW, &koha_new("Spine label"));
    assert!(
        again.contains("Another one already has this name."),
        "{again}"
    );
}

#[test]
fn the_call_number_splits_by_the_method_chosen() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(address, "GET", NEW, &labels, ""));
    // Items 75 and 80: the method where chosen, Dewey offered first elsewhere.
    for (code, label) in [
        ("lc", "Library of Congress (also NLM)"),
        (
            "dewey-together",
            "Dewey, with “v. 3” and “2. ed.” on one line",
        ),
        (
            "lc-together",
            "Library of Congress, with “v. 3” and “2. ed.” on one line",
        ),
    ] {
        let fields = with(
            koha_new(code),
            &[("element-6-split", "1"), ("element-6-split_method", code)],
        );
        let added = send(address, &labels, &token, NEW, &fields);
        assert_status(&added, 303);
        let shown = request(address, "GET", &location(&added), &labels, "");
        assert_eq!(selected(&shown, "element-6-split_method"), label);
        assert_eq!(selected(&shown, "element-5-split_method"), "Dewey");
        assert!(
            shown.contains("name=\"element-6-split\" value=\"1\" checked"),
            "{shown}"
        );
    }
}

#[test]
fn forged_forms_and_other_permissions_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let desk = sign_in(address, "desk");
    let token = csrf(&request(address, "GET", NEW, &labels, ""));
    for change in [
        [("element-20", "1")],
        [("element-0-part-0", "shelf")],
        [("font", "comic")],
        [("element-6-split_method", "udc")],
        [("action", "up-0")],
        [("action", "delete-confirmed")],
    ] {
        let forged = send(address, &labels, &token, NEW, &with(koha_new("X"), &change));
        assert_status(&forged, 400);
    }
    assert_status(&send(address, &labels, "forged", NEW, &koha_new("X")), 403);
    assert_status(&request(address, "GET", LIST, &desk, ""), 403);
    assert_status(&request(address, "GET", NEW, &desk, ""), 403);
    assert_status(&send(address, &desk, "x", NEW, &koha_new("X")), 403);
    assert_status(&request(address, "GET", LIST, "", ""), 303);
    assert_status(
        &request(address, "GET", &format!("{LIST}/99"), &labels, ""),
        404,
    );
}

#[test]
fn the_factory_design_keeps_its_name_until_renamed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let factory = request(address, "GET", &format!("{LIST}/1"), &labels, "");
    assert_status(&factory, 200);
    assert!(factory.contains("placeholder=\"Spine label\""), "{factory}");
    assert_eq!(selected(&factory, "font"), "DejaVu Sans Mono");
    assert_eq!(selected(&factory, "element-0-part-0"), "Call number");
    assert_eq!(selected(&factory, "element-0-style"), "Bold");
    assert!(
        factory.contains("name=\"element-0-split\" value=\"1\" checked"),
        "{factory}"
    );
    let token = csrf(&factory);
    let mut fields = koha_new("");
    fields = with(fields, &[("row_version", "1")]);
    let saved = send(address, &labels, &token, &format!("{LIST}/1"), &fields);
    assert_status(&saved, 303);
    let listed = request(address, "GET", LIST, &labels, "");
    assert!(
        listed.contains("Spine label") && listed.contains("Barcode only"),
        "{listed}"
    );
}

#[test]
fn the_editor_previews_a_page_of_sample_items_and_its_warnings() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");

    // The factory design on its preferred sheet: text only, nothing cut.
    let factory = request(address, "GET", &format!("{LIST}/1"), &labels, "");
    assert!(
        factory.contains("One page of A4, 65 labels, filled with fictional sample items.")
            && factory.contains(A4_DRAWING)
            && !factory.contains("class=\"print-warning\""),
        "{factory}"
    );
    assert_eq!(selected(&factory, "preview_sheet"), "A4, 65 labels");

    let token = csrf(&factory);
    // Seven elements of 10 points do not fit above a barcode on a 21.2 mm label.
    let crowded = send(
        address,
        &labels,
        &token,
        NEW,
        &with(
            koha_new("Teste"),
            &[("arrangement", "BIBBAR"), ("action", "preview")],
        ),
    );
    assert_status(&crowded, 200);
    assert!(
        crowded.contains(A4_DRAWING) && crowded.contains("Some text does not fit its label"),
        "{crowded}"
    );
    // Bars of a 100 thousandths wide barcode are too narrow to scan.
    let narrow = send(
        address,
        &labels,
        &token,
        NEW,
        &with(
            koha_new("Teste"),
            &[("barcode_width", "100"), ("action", "preview")],
        ),
    );
    assert!(
        narrow.contains("The narrowest bar is under 0.19 mm"),
        "{narrow}"
    );
    // A form that does not read shows no drawing, and keeps what was typed.
    let invalid = send(
        address,
        &labels,
        &token,
        NEW,
        &with(koha_new("Teste"), &[("size", "99"), ("action", "preview")]),
    );
    assert_status(&invalid, 200);
    assert!(
        invalid.contains("Fix the fields marked in the form to see the preview.")
            && invalid.contains("name=\"size\" value=\"99\"")
            && invalid.contains("Use a whole number from 2 to 72.")
            && !invalid.contains(A4_DRAWING),
        "{invalid}"
    );
    // The cards sheet is never offered for the preview.
    assert!(!factory.contains("A4, 10 ID-1 cards"), "{factory}");
}
