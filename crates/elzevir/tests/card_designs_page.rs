// SPDX-License-Identifier: GPL-3.0-or-later
//! The card design pages through the running server
//! (docs/specs/circulation/patron-cards.md, items 11 to 18, 25 and 26).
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

const DESIGNS: &str = "/equipe/etiquetas/desenhos";
const LIST: &str = "/equipe/etiquetas/carteirinhas";
const NEW: &str = "/equipe/etiquetas/carteirinhas/nova";

/// The fields of a new card design's form as the page fills it (item 21), named `name`.
fn new_design(name: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = [
        ("name", name),
        ("description", ""),
        ("sheet", ""),
        ("side", "front"),
        ("unit", "mm"),
        ("typed_in", "mm"),
        ("date_language", "printer"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_owned(), value.to_owned()))
    .collect();
    let text = |part: &str, style: &str, size: &str, down: &str| {
        vec![
            ("kind", "text".to_owned()),
            ("across", "3".to_owned()),
            ("down", down.to_owned()),
            ("part-0", part.to_owned()),
            ("font", "serif".to_owned()),
            ("style", style.to_owned()),
            ("size", size.to_owned()),
            ("line_spacing", "120".to_owned()),
            ("width", String::new()),
            ("align", "left".to_owned()),
            ("lines", "1".to_owned()),
        ]
    };
    let barcode = vec![
        ("kind", "barcode".to_owned()),
        ("across", "3".to_owned()),
        ("down", "14".to_owned()),
        ("symbology", "CODE39".to_owned()),
        ("barcode_width", "800".to_owned()),
        ("bar_height", "200".to_owned()),
        ("number", "1".to_owned()),
    ];
    for (index, element) in [
        text("full-name", "bold", "10", "6"),
        text("card-number", "regular", "8", "11"),
        barcode,
    ]
    .into_iter()
    .enumerate()
    {
        for (key, value) in element {
            fields.push((format!("element-{index}-{key}"), value));
        }
    }
    fields
}

/// The page, card and elements the preview gives the script to drag elements with.
fn drag_data(page: &str) -> [String; 3] {
    let (_, rest) = page.split_once("class=\"card-drag-data\"").unwrap();
    let tag = rest.split_once('>').unwrap().0;
    ["data-page", "data-card", "data-elements"].map(|name| {
        let (_, value) = tag.split_once(&format!("{name}=\"")).unwrap();
        value.split_once('"').unwrap().0.to_owned()
    })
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
fn card_designs_are_listed_added_changed_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");

    let list = request(address, "GET", LIST, &labels, "");
    assert_status(&list, 303);
    assert_eq!(location(&list), format!("{DESIGNS}#carteirinhas"));
    let listed = request(address, "GET", DESIGNS, &labels, "");
    assert!(
        listed.contains("Card designs")
            && listed.contains("Patron card")
            && listed.contains("4 texts, 1 barcode, no images")
            && listed.contains("A4, 10 ID-1 cards"),
        "{listed}"
    );

    let new = request(address, "GET", NEW, &labels, "");
    assert_status(&new, 200);
    assert!(
        new.contains("Element 3: barcode") && !new.contains("Element 4"),
        "{new}"
    );
    assert_eq!(selected(&new, "element-0-part-0"), "Full name");
    // The preview draws one A4 page of the factory cards sheet.
    assert!(
        new.contains("<svg viewBox=\"0 0 595.27") && new.contains("One page of A4, 10 ID-1 cards"),
        "{new}"
    );
    assert_eq!(selected(&new, "element-0-style"), "Bold");
    // The script's handles (item 52): the page, the first card and each element's box.
    let handles = drag_data(&new);
    assert_eq!(handles[0], "210000 297000", "{new}");
    assert_eq!(handles[1].split(' ').nth(2), Some("85600"), "{new}");
    let boxes: Vec<&str> = handles[2].split(';').collect();
    assert_eq!(boxes.len(), 3, "{new}");
    assert!(
        boxes[0].starts_with("3000 ") && boxes[2].starts_with("3000 14000 "),
        "{boxes:?}"
    );
    // The design has its barcode, so only texts and images can be added.
    assert!(
        new.contains("value=\"add-text\"")
            && new.contains("value=\"add-image\"")
            && !new.contains("value=\"add-barcode\""),
        "{new}"
    );
    let token = csrf(&new);

    let fields = with(
        new_design("Carteirinha escolar"),
        &[
            ("sheet", "2"),
            ("side", "back"),
            ("grid", "1"),
            ("date_language", "pt-BR"),
            ("element-0-part-1", "fixed"),
            ("element-0-text-1", "(aluno)"),
            ("element-0-width", "40.5"),
            ("element-0-align", "centre"),
            ("element-2-number", ""),
        ],
    );
    let fields: Vec<_> = fields
        .into_iter()
        .filter(|(key, value)| key != "element-2-number" || !value.is_empty())
        .collect();
    let added = send(address, &labels, &token, NEW, &fields);
    assert_status(&added, 303);
    let page = location(&added);
    assert_eq!(page, format!("{LIST}/2?salvo=1"));
    let shown = request(address, "GET", &page, &labels, "");
    assert!(
        shown.contains("Saved.") && shown.contains("value=\"Carteirinha escolar\""),
        "{shown}"
    );
    assert_eq!(selected(&shown, "sheet"), "A4, 10 ID-1 cards");
    assert_eq!(selected(&shown, "side"), "Back");
    assert_eq!(selected(&shown, "date_language"), "Portuguese (12/03/2027)");
    assert_eq!(selected(&shown, "element-0-part-1"), "Fixed text");
    assert_eq!(selected(&shown, "element-0-align"), "Centre");
    assert!(
        shown.contains("name=\"element-0-text-1\" value=\"(aluno)\"")
            && shown.contains("name=\"element-0-width\" value=\"40.5\"")
            && shown.contains("name=\"grid\" value=\"1\" checked")
            && shown.contains("name=\"element-2-number\" value=\"1\">"),
        "{shown}"
    );

    // A save of the stored version, then a stale one.
    let edited = with(fields.clone(), &[("row_version", "1"), ("unit", "cm")]);
    assert_status(
        &send(address, &labels, &token, &format!("{LIST}/2"), &edited),
        303,
    );
    let converted = request(address, "GET", &format!("{LIST}/2"), &labels, "");
    assert!(
        converted.contains("name=\"element-0-width\" value=\"4.05\"")
            && converted.contains("name=\"typed_in\" value=\"cm\""),
        "{converted}"
    );
    let stale = send(address, &labels, &token, &format!("{LIST}/2"), &edited);
    assert_status(&stale, 422);
    assert!(stale.contains("Someone changed this"), "{stale}");

    retire_and_delete(address, &labels, &token);
}

/// Retires design 2, asks to delete it, deletes it.
fn retire_and_delete(address: SocketAddr, labels: &str, token: &str) {
    let set_state = |action: &str, version: &str| {
        send(
            address,
            labels,
            token,
            &format!("{LIST}/2"),
            &[
                ("row_version".to_owned(), version.to_owned()),
                ("action".to_owned(), action.to_owned()),
            ],
        )
    };
    assert_status(&set_state("retire", "2"), 303);
    let listed = request(address, "GET", DESIGNS, labels, "");
    assert!(
        listed.contains("Carteirinha escolar") && listed.contains("Retired"),
        "{listed}"
    );
    let asked = set_state("delete", "3");
    assert_status(&asked, 200);
    assert!(asked.contains("Delete for good?"), "{asked}");
    let deleted = set_state("delete-confirmed", "3");
    assert_status(&deleted, 303);
    assert!(
        location(&deleted).starts_with(&format!("{DESIGNS}?apagado=")),
        "{deleted}"
    );
    assert!(
        request(address, "GET", &location(&deleted), labels, "")
            .contains("Carteirinha escolar deleted."),
    );
    assert_status(
        &request(address, "GET", &format!("{LIST}/2"), labels, ""),
        404,
    );
}

#[test]
fn element_buttons_keep_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(address, "GET", NEW, &labels, ""));
    let typed = with(new_design("Carteirinha"), &[("element-0-size", "dez")]);

    // Updating the preview marks what keeps it from drawing, without refusing the page.
    let preview = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("action", "preview")]),
    );
    assert_status(&preview, 200);
    assert!(
        preview.contains("Write a whole number.")
            && preview.contains("Fix the fields marked in the form to see the preview."),
        "{preview}"
    );
    // Buttons answer with the rearranged form, nothing saved, values kept as typed.
    let moved = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("action", "down-0")]),
    );
    assert_status(&moved, 200);
    assert_eq!(selected(&moved, "element-0-part-0"), "Card number");
    assert!(
        moved.contains("name=\"element-1-size\" value=\"dez\""),
        "{moved}"
    );
    let added = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("action", "add-image")]),
    );
    assert!(added.contains("Element 4: image"), "{added}");
    assert_eq!(selected(&added, "element-3-image"), "(choose an image)");
    // A change of unit with a button converts what reads; a form that does not read
    // stays as typed.
    let fixed = with(
        new_design("Carteirinha"),
        &[("unit", "cm"), ("action", "remove-1")],
    );
    let removed = send(address, &labels, &token, NEW, &fixed);
    assert!(
        !removed.contains("Element 3") && removed.contains("name=\"element-1-down\" value=\"1.4\""),
        "{removed}"
    );
    let kept = send(
        address,
        &labels,
        &token,
        NEW,
        &with(typed.clone(), &[("unit", "cm"), ("action", "remove-1")]),
    );
    assert!(
        kept.contains("name=\"element-1-down\" value=\"14\""),
        "{kept}"
    );
}

#[test]
fn refusals_keep_what_was_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let token = csrf(&request(address, "GET", NEW, &labels, ""));
    let typed = with(new_design("Carteirinha"), &[("element-0-size", "dez")]);
    let not_number = send(address, &labels, &token, NEW, &typed);
    assert_status(&not_number, 422);
    assert!(
        not_number.contains("Write a whole number.")
            && not_number.contains("name=\"element-0-size\" value=\"dez\" inputmode=\"numeric\" maxlength=\"3\" aria-invalid=\"true\""),
        "{not_number}"
    );
    let no_image = send(
        address,
        &labels,
        &token,
        NEW,
        &with(
            new_design("Carteirinha"),
            &[
                ("element-3-kind", "image"),
                ("element-3-across", "0"),
                ("element-3-down", "0"),
                ("element-3-image", ""),
                ("element-3-height", "10"),
            ],
        ),
    );
    assert_status(&no_image, 422);
    assert!(no_image.contains("Choose an image."), "{no_image}");

    let refused = send(
        address,
        &labels,
        &token,
        NEW,
        &with(
            new_design("Carteirinha"),
            &[
                ("element-0-size", "99"),
                ("element-1-part-0", ""),
                ("element-2-down", "-1"),
            ],
        ),
    );
    assert_status(&refused, 422);
    for message in [
        "Use a whole number from 2 to 72.",
        "A text element or a QR code needs at least one part.",
        "A length is negative or longer than 1 metre",
    ] {
        assert!(refused.contains(message), "{message}: {refused}");
    }
    assert!(refused.contains("value=\"Carteirinha\""), "{refused}");
    // The labels sheet is not offered, and posting it is refused by the writer.
    let sheet = send(
        address,
        &labels,
        &token,
        NEW,
        &with(new_design("Carteirinha"), &[("sheet", "1")]),
    );
    assert_status(&sheet, 422);
    assert!(
        sheet.contains("preferred sheet must be a cards sheet."),
        "{sheet}"
    );
    let field = send(
        address,
        &labels,
        &token,
        NEW,
        &with(
            new_design("Carteirinha"),
            &[("element-1-part-1", "field-9")],
        ),
    );
    assert_status(&field, 422);
    assert!(
        field.contains("An additional field is not printed on cards"),
        "{field}"
    );
    // The factory design keeps no name of its own, so its name is free.
    let first = send(address, &labels, &token, NEW, &new_design("patron CARD"));
    assert_status(&first, 303);
    let repeated = send(address, &labels, &token, NEW, &new_design("Patron card"));
    assert!(
        repeated.contains("Another one already has this name."),
        "{repeated}"
    );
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
        [("element-20-kind", "text")],
        [("element-0-part-0", "cpf")],
        [("element-0-kind", "photo")],
        [("unit", "furlong")],
        [("action", "add-barcode")],
        [("action", "up-0")],
        [("action", "delete-confirmed")],
    ] {
        let forged = send(
            address,
            &labels,
            &token,
            NEW,
            &with(new_design("X"), &change),
        );
        assert_status(&forged, 400);
    }
    assert_status(
        &send(address, &labels, "forged", NEW, &new_design("X")),
        403,
    );
    assert_status(&request(address, "GET", NEW, &desk, ""), 403);
    assert_status(
        &request(address, "GET", &format!("{LIST}/1"), &desk, ""),
        403,
    );
    assert_status(&send(address, &desk, "x", NEW, &new_design("X")), 403);
    assert_status(&request(address, "GET", NEW, "", ""), 303);
    assert_status(
        &request(address, "GET", &format!("{LIST}/99"), &labels, ""),
        404,
    );
    // The factory design keeps its name while the field is left empty.
    let factory = request(address, "GET", &format!("{LIST}/1"), &labels, "");
    assert!(
        factory.contains("placeholder=\"Patron card\"") && factory.contains("Element 5: barcode"),
        "{factory}"
    );
}

#[test]
fn qr_codes_are_added_saved_refused_and_previewed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let labels = sign_in(address, "labels");
    let new = request(address, "GET", NEW, &labels, "");
    assert!(new.contains("value=\"add-qr\""), "{new}");
    let token = csrf(&new);

    // The button adds a 20 mm QR code of the card number, 3 mm in from the corner.
    let added = send(
        address,
        &labels,
        &token,
        NEW,
        &with(new_design("Carteirinha"), &[("action", "add-qr")]),
    );
    assert_status(&added, 200);
    assert!(
        added.contains("Element 4: QR code")
            && added.contains("name=\"element-3-qr_size\" value=\"20\"")
            && !added.contains("name=\"element-3-part-3\""),
        "{added}"
    );
    assert_eq!(selected(&added, "element-3-part-0"), "Card number");

    let qr = |size: &str, part: &str| {
        with(
            new_design("Carteirinha QR"),
            &[
                ("element-3-kind", "qr"),
                ("element-3-across", "60"),
                ("element-3-down", "20"),
                ("element-3-qr_size", size),
                ("element-3-part-0", "fixed"),
                (
                    "element-3-text-0",
                    "https://biblioteca.exemplo.org/entrar?c=",
                ),
                ("element-3-part-1", part),
            ],
        )
    };
    let small = send(address, &labels, &token, NEW, &qr("5", "card-number"));
    assert_status(&small, 422);
    assert!(
        small.contains("A QR code is 10 to 100 mm on each side.")
            && small.contains("name=\"element-3-qr_size\" value=\"5\" inputmode=\"decimal\" maxlength=\"12\" aria-invalid=\"true\""),
        "{small}"
    );
    let named = send(address, &labels, &token, NEW, &qr("20", "full-name"));
    assert_status(&named, 422);
    assert!(
        named.contains("A QR code holds only the card number and fixed texts."),
        "{named}"
    );

    // The preview draws the sample cards' codes without a warning.
    let preview = send(
        address,
        &labels,
        &token,
        NEW,
        &with(qr("20", "card-number"), &[("action", "preview")]),
    );
    assert_status(&preview, 200);
    assert!(
        preview.contains("<svg") && !preview.contains("too small for most phone cameras"),
        "{preview}"
    );
    let tiny = send(
        address,
        &labels,
        &token,
        NEW,
        &with(qr("10", "card-number"), &[("action", "preview")]),
    );
    assert!(tiny.contains("too small for most phone cameras"), "{tiny}");

    let saved = send(address, &labels, &token, NEW, &qr("20", "card-number"));
    assert_status(&saved, 303);
    let shown = request(address, "GET", &location(&saved), &labels, "");
    assert!(
        shown.contains("name=\"element-3-qr_size\" value=\"20\"")
            && shown.contains(
                "name=\"element-3-text-0\" value=\"https://biblioteca.exemplo.org/entrar?c=\""
            ),
        "{shown}"
    );
    assert_eq!(selected(&shown, "element-3-part-1"), "Card number");
    let listed = request(address, "GET", DESIGNS, &labels, "");
    assert!(
        listed.contains("2 texts, 1 barcode, no images, 1 QR code"),
        "{listed}"
    );
}
