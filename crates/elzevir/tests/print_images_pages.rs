// SPDX-License-Identifier: GPL-3.0-or-later
//! The library images pages through the running server
//! (docs/specs/circulation/patron-cards.md, items 7 to 10).
#![expect(
    clippy::unwrap_used,
    reason = "integration helpers fail the test on error"
)]

use std::io::{Cursor, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::{ImageBuffer, ImageFormat, Rgb};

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
    String::from_utf8_lossy(&raw(address, method, path, headers, body.as_bytes())).into_owned()
}

/// Sends a request with a body of bytes and answers the response's bytes.
fn raw(address: SocketAddr, method: &str, path: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n",
        body.len(),
    )
    .unwrap();
    // A body past the route's limit may be cut short by the server, which answers anyway.
    drop(stream.write_all(body));
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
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
        ("desk", Permission::Circulation),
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

const LIST: &str = "/equipe/etiquetas/imagens";
const BOUNDARY: &str = "elzevir-test-boundary";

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

fn png(width: u32, height: u32) -> Vec<u8> {
    let picture: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(width, height);
    let mut bytes = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    bytes
}

/// Posts a multipart form of `fields` and an optional `file` to `path`.
fn send(
    address: SocketAddr,
    session: &str,
    path: &str,
    fields: &[(&str, &str)],
    file: Option<&[u8]>,
) -> String {
    let mut body = Vec::new();
    for (name, value) in fields {
        write!(
            body,
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        )
        .unwrap();
    }
    write!(
        body,
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"logo.png\"\r\nContent-Type: application/octet-stream\r\n\r\n"
    )
    .unwrap();
    body.extend_from_slice(file.unwrap_or_default());
    write!(body, "\r\n--{BOUNDARY}--\r\n").unwrap();
    let headers = format!("{session}Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n");
    String::from_utf8_lossy(&raw(address, "POST", path, &headers, &body)).into_owned()
}

fn body(response: &[u8]) -> &[u8] {
    let at = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    response.get(at + 4..).unwrap()
}

fn version(page: &str) -> String {
    page.split_once("name=\"row_version\" value=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// Reads the image's page for its version, then posts `action` with `name` and `file`.
fn act(
    address: SocketAddr,
    session: &str,
    path: &str,
    name: &str,
    action: &str,
    file: Option<&[u8]>,
) -> String {
    let page = request(address, "GET", path, session, "");
    let fields = [
        ("csrf", csrf(&page)),
        ("row_version", version(&page)),
        ("name", name.to_owned()),
        ("action", action.to_owned()),
    ];
    let fields: Vec<(&str, &str)> = fields
        .iter()
        .map(|(field, value)| (*field, value.as_str()))
        .collect();
    send(address, session, path, &fields, file)
}

#[test]
fn images_are_added_listed_served_replaced_retired_and_deleted() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "labels");
    let list = request(address, "GET", LIST, &session, "");
    assert_status(&list, 200);
    assert!(list.contains("0 of 50 images"), "{list}");
    assert!(list.contains("aria-current=\"page\">Images</a>"), "{list}");
    let new = request(address, "GET", &format!("{LIST}/nova"), &session, "");
    assert_status(&new, 200);
    assert!(new.contains("enctype=\"multipart/form-data\""));
    let token = csrf(&new);
    let logo = png(40, 20);
    let added = send(
        address,
        &session,
        &format!("{LIST}/nova"),
        &[("csrf", &token), ("name", " Logotipo ")],
        Some(&logo),
    );
    assert_status(&added, 303);
    let page_path = location(&added);
    assert!(page_path.ends_with("?salvo=1"), "{page_path}");
    let page = request(address, "GET", &page_path, &session, "");
    assert!(page.contains("Saved."), "{page}");
    assert!(page.contains("PNG, 40 × 20 pixels, 1 KB"), "{page}");
    let path = page_path.trim_end_matches("?salvo=1").to_owned();
    // The file comes back as uploaded, with its own type and no sniffing.
    let served = raw(address, "GET", &format!("{path}/arquivo"), &session, b"");
    let head = String::from_utf8_lossy(served.get(..200).unwrap()).to_ascii_lowercase();
    assert!(head.starts_with("http/1.0 200 "), "{head}");
    assert!(head.contains("content-type: image/png"), "{head}");
    assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    assert_eq!(body(&served), logo);
    let list = request(address, "GET", LIST, &session, "");
    assert!(
        list.contains("Logotipo") && list.contains("40 × 20"),
        "{list}"
    );
    assert!(list.contains("1 of 50 images"), "{list}");
    // A rename keeps the file; a new file replaces it.
    let renamed = act(address, &session, &path, "Logotipo antigo", "save", None);
    assert_status(&renamed, 303);
    let page = request(address, "GET", &path, &session, "");
    assert!(
        page.contains("Logotipo antigo") && page.contains("40 × 20"),
        "{page}"
    );
    let small = png(8, 6);
    let replaced = act(address, &session, &path, "Logotipo", "save", Some(&small));
    assert_status(&replaced, 303);
    let served = raw(address, "GET", &format!("{path}/arquivo"), &session, b"");
    assert_eq!(body(&served), small);
    assert_status(
        &act(address, &session, &path, "Logotipo", "retire", None),
        303,
    );
    let page = request(address, "GET", &path, &session, "");
    assert!(page.contains("Retired"), "{page}");
    let asked = act(address, &session, &path, "Logotipo", "delete", None);
    assert_status(&asked, 200);
    assert!(asked.contains("delete-confirmed"), "{asked}");
    let deleted = act(
        address,
        &session,
        &path,
        "Logotipo",
        "delete-confirmed",
        None,
    );
    assert_status(&deleted, 303);
    let list = request(address, "GET", &location(&deleted), &session, "");
    assert!(list.contains("Logotipo deleted."), "{list}");
    assert_status(&request(address, "GET", &path, &session, ""), 404);
    let gone = raw(address, "GET", &format!("{path}/arquivo"), &session, b"");
    assert!(gone.starts_with(b"HTTP/1.0 404 "));
}

#[test]
fn a_refused_file_or_name_keeps_the_name_typed() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "labels");
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &session,
        "",
    ));
    let new = format!("{LIST}/nova");
    for (file, error) in [
        (Vec::new(), "Choose a PNG or JPEG file."),
        (
            b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
            "The file is not a PNG or JPEG image",
        ),
        (png(4_001, 1), "The image is 4001 × 1 pixels"),
        (vec![0; 1024 * 1024 + 1], "The file is larger than 1 MiB."),
        (vec![0; 2 * 1024 * 1024], "The file is larger than 1 MiB."),
    ] {
        let refused = send(
            address,
            &session,
            &new,
            &[("csrf", &token), ("name", "Assinatura da diretora")],
            Some(&file),
        );
        assert_status(&refused, 422);
        assert!(refused.contains(error), "{error}: {refused}");
        assert!(
            refused.contains("value=\"Assinatura da diretora\""),
            "{refused}"
        );
    }
    let added = send(
        address,
        &session,
        &new,
        &[("csrf", &token), ("name", "Brasão")],
        Some(&png(3, 3)),
    );
    assert_status(&added, 303);
    let repeated = send(
        address,
        &session,
        &new,
        &[("csrf", &token), ("name", "BRASÃO")],
        Some(&png(3, 3)),
    );
    assert_status(&repeated, 422);
    assert!(repeated.contains("value=\"BRASÃO\""), "{repeated}");
    assert!(repeated.contains("print-name-error"), "{repeated}");
}

#[test]
fn forged_forms_and_other_permissions_are_refused() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (_server, address) = start(data.path());
    let session = sign_in(address, "labels");
    let forged = send(
        address,
        &session,
        &format!("{LIST}/nova"),
        &[("csrf", "forged"), ("name", "Logotipo")],
        Some(&png(3, 3)),
    );
    assert_status(&forged, 403);
    let token = csrf(&request(
        address,
        "GET",
        &format!("{LIST}/nova"),
        &session,
        "",
    ));
    let added = send(
        address,
        &session,
        &format!("{LIST}/nova"),
        &[("csrf", &token), ("name", "Logotipo")],
        Some(&png(3, 3)),
    );
    let path = location(&added).trim_end_matches("?salvo=1").to_owned();
    let desk = sign_in(address, "desk");
    for page in [LIST.to_owned(), path.clone(), format!("{path}/arquivo")] {
        assert_status(&request(address, "GET", &page, &desk, ""), 403);
    }
    let signed_out = raw(address, "GET", &format!("{path}/arquivo"), "", b"");
    assert!(signed_out.starts_with(b"HTTP/1.0 303 "));
}
