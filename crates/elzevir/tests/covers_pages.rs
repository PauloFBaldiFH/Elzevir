// SPDX-License-Identifier: GPL-3.0-or-later
//! Covers through the running server (docs/specs/catalog/covers.md, items 4 to 12 and 24
//! to 27): the staff page that sends, orders and removes them, their addresses, and how
//! the OPAC and the staff catalog show them and the outside addresses.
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

use elzevir_app::catalog::{CatalogCommand, WorkChange};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::creating::new_record;
use elzevir_app::staff::{Permission, hash_password};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::codecs::png::PngEncoder;
use image::{DynamicImage, ImageBuffer, Rgb};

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

fn request(address: SocketAddr, method: &str, path: &str, headers: &str, body: &str) -> String {
    let head = format!("{method} {path} HTTP/1.0\r\nHost: localhost\r\n{headers}");
    String::from_utf8_lossy(&raw(address, &head, body.as_bytes())).into_owned()
}

fn get(address: SocketAddr, path: &str, session: &str) -> String {
    request(address, "GET", path, session, "")
}

/// The results of `/search?q={query}` once the background indexer has `title`: the server
/// indexes the records written before it started while it already answers.
fn searched(address: SocketAddr, query: &str, title: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let results = get(address, &format!("/search?q={query}"), "");
        if results.contains(title) || Instant::now() >= deadline {
            return results;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A cataloguer, a desk clerk without the cataloguing permission, and two fictional
/// records: Instance 1, "A fictional novel", and Instance 2, "A fictional atlas".
fn library(data: &Path) {
    let store = ElzevirStore::open(
        &data.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (login, permission) in [
        ("cat", Permission::Cataloguing),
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
    for title in ["A fictional novel", "A fictional atlas"] {
        let record = new_record(vec![WorkChange::Title(title.into())], vec![]).unwrap();
        store
            .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
                record,
            ))))
            .unwrap()
            .wait()
            .unwrap();
    }
    store.shutdown().unwrap();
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

fn csrf(page: &str) -> String {
    page.split_once("name=\"csrf\" value=\"")
        .unwrap()
        .1
        .split_once('"')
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
    let page = get(address, "/equipe/login", "");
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

const BOUNDARY: &str = "elzevir-cover-boundary";

/// Sends `image` as a cover of `instance`; answers the whole response.
fn upload(running: &Running, session: &str, instance: i64, image: &[u8], first: bool) -> String {
    let mut body = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"csrf\"\r\n\r\n{}\r\n",
        running.token
    );
    if first {
        write!(
            body,
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"first\"\r\n\r\n1\r\n"
        )
        .unwrap();
    }
    write!(
        body,
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"capa.jpg\"\r\n\
         Content-Type: image/jpeg\r\n\r\n"
    )
    .unwrap();
    let mut body = body.into_bytes();
    body.extend_from_slice(image);
    body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let head = format!(
        "POST /equipe/acervo/instancia/{instance}/capas HTTP/1.0\r\nHost: localhost\r\n{session}\
         Content-Type: multipart/form-data; boundary={BOUNDARY}\r\n"
    );
    String::from_utf8_lossy(&raw(running.address, &head, &body)).into_owned()
}

fn png(width: u32, height: u32, shade: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    DynamicImage::ImageRgb8(ImageBuffer::from_pixel(
        width,
        height,
        Rgb([shade, 90, 140]),
    ))
    .write_with_encoder(PngEncoder::new(&mut bytes))
    .unwrap();
    bytes
}

/// A running server with its data folder, the cataloguer's session and form token.
struct Running {
    data: tempfile::TempDir,
    _server: Server,
    address: SocketAddr,
    cat: String,
    token: String,
}

fn running() -> Running {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let page = get(address, "/equipe/acervo/instancia/1/capas", &cat);
    assert_status(&page, 200);
    let token = csrf(&page);
    Running {
        data,
        _server: server,
        address,
        cat,
        token,
    }
}

fn post(running: &Running, path: &str) -> String {
    let headers = format!(
        "{}Content-Type: application/x-www-form-urlencoded\r\n",
        running.cat
    );
    request(
        running.address,
        "POST",
        path,
        &headers,
        &format!("csrf={}", running.token),
    )
}

/// The `src` of each cover `<img>` of `page`.
fn images(page: &str) -> Vec<&str> {
    page.split("<img ")
        .skip(1)
        .filter_map(|tag| tag.split_once("src=\"")?.1.split_once('"'))
        .map(|(src, _)| src)
        .filter(|src| src.starts_with("/capa/"))
        .collect()
}

#[test]
fn a_cover_sent_by_the_library_shows_in_the_opac_and_the_staff_catalog() {
    let running = running();
    let address = running.address;
    assert!(
        get(address, "/equipe/acervo/instancia/1/capas", &running.cat)
            .contains("This record has no cover yet.")
    );
    let sent = upload(&running, &running.cat, 1, &png(1200, 1600, 10), true);
    assert_status(&sent, 303);
    assert!(sent.contains("location: /equipe/acervo/instancia/1/capas?feito=adicionada"));
    let page = get(
        address,
        "/equipe/acervo/instancia/1/capas?feito=adicionada",
        &running.cat,
    );
    assert!(page.contains("Cover added."), "{page}");
    assert!(page.contains("600 × 800 pixels"), "{page}");
    assert!(page.contains("Sent by the library"), "{page}");
    // Item 8: both sizes, with their type, nosniff and a long cache, to anyone.
    let image = get(address, "/capa/1", "");
    assert_status(&image, 200);
    let lower = image.to_ascii_lowercase();
    assert!(lower.contains("content-type: image/png"), "{image}");
    assert!(lower.contains("x-content-type-options: nosniff"));
    assert!(lower.contains("cache-control: public, max-age=31536000, immutable"));
    assert_status(&get(address, "/capa/1/miniatura", ""), 200);
    assert_status(&get(address, "/capa/99", ""), 404);
    // Items 9 and 10: the results show the thumbnail, the record the image.
    let results = searched(address, "fictional", "A fictional atlas");
    assert!(images(&results).contains(&"/capa/1/miniatura"), "{results}");
    // Every result draws its cover: the atlas from its title, the novel as the sketch of
    // its own picture, one colour (10, 90, 140 is 1, 5, 8 in four bits), on which the
    // picture lies (item 29).
    assert_eq!(
        results.matches("<svg class=\"drawn-cover\"").count(),
        1,
        "{results}"
    );
    assert!(
        results.contains(
            "<span class=\"cover-stack opac-hit-cover result-cover has-sketch\"><span \
             class=\"book-cover\" aria-hidden=\"true\"><svg class=\"cover-sketch\" \
             viewBox=\"0 0 6 9\" preserveAspectRatio=\"none\" aria-hidden=\"true\" \
             focusable=\"false\"><path fill=\"#158\" d=\"M0 0h1v1h-1zM1 0h1v1h-1z"
        ),
        "{results}"
    );
    assert_eq!(
        results.matches("<img class=\"cover-picture\"").count(),
        1,
        "the atlas keeps its drawn cover"
    );
    let record = get(address, "/record/1", "");
    assert!(images(&record).contains(&"/capa/1"), "{record}");
    assert!(
        record.contains("alt=\"Cover of A fictional novel\""),
        "{record}"
    );
    // The record keeps the picture's place with its size, its sketch under it.
    assert!(
        record.contains(
            "<span class=\"cover-stack record-main has-sketch\"><svg class=\"cover-sketch\""
        ),
        "{record}"
    );
    assert!(record.contains("width=\"600\" height=\"800\""), "{record}");
    assert!(!get(address, "/record/2", "").contains("record-cover"));
    // Item 11: the staff catalog shows the thumbnail in place of the placeholder.
    let catalog = get(address, "/equipe/acervo?q=novel", &running.cat);
    assert!(images(&catalog).contains(&"/capa/1/miniatura"), "{catalog}");
    assert!(catalog.contains("has-sketch\"><span class=\"book-cover\" aria-hidden=\"true\"><svg class=\"cover-sketch\""), "{catalog}");
}

#[test]
fn covers_are_ordered_and_removed_with_their_buttons() {
    let running = running();
    for shade in [1, 2, 3] {
        assert_status(
            &upload(&running, &running.cat, 1, &png(30, 40, shade), false),
            303,
        );
    }
    // Edge case 7: "Make main" on the third gives 3, 1, 2.
    let moved = post(&running, "/equipe/acervo/instancia/1/capas/3/principal");
    assert_status(&moved, 303);
    let page = get(
        running.address,
        "/equipe/acervo/instancia/1/capas?feito=principal",
        &running.cat,
    );
    assert!(page.contains("Main cover changed."));
    let shown: Vec<&str> = images(&page);
    assert_eq!(
        shown,
        [
            "/capa/3/miniatura",
            "/capa/1/miniatura",
            "/capa/2/miniatura"
        ]
    );
    assert_eq!(
        page.matches("Make main").count(),
        2,
        "not on the main cover"
    );
    assert_status(
        &post(&running, "/equipe/acervo/instancia/1/capas/3/remover"),
        303,
    );
    let record = get(running.address, "/record/1", "");
    let shown = images(&record);
    assert_eq!(shown.first(), Some(&"/capa/1"));
    assert!(
        shown.contains(&"/capa/2/miniatura"),
        "the others follow as thumbnails"
    );
    assert_status(&get(running.address, "/capa/3", ""), 404);
    // A cover of another Instance is not this one's.
    assert_status(
        &post(&running, "/equipe/acervo/instancia/2/capas/1/remover"),
        404,
    );
}

#[test]
fn a_refused_picture_shows_its_reason_and_keeps_nothing() {
    let running = running();
    let refused = |image: &[u8], status: u16, reason: &str| {
        let answer = upload(&running, &running.cat, 1, image, true);
        assert_status(&answer, status);
        assert!(answer.contains(reason), "{answer}");
    };
    refused(
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(1)\"/>",
        422,
        "The file is not a PNG, JPEG, GIF or WebP image.",
    );
    let whole = png(200, 300, 5);
    refused(&whole[..whole.len() / 2], 422, "The image is damaged");
    refused(&png(1, 20_000, 5), 422, "The image has 1 × 20000 pixels");
    let mut big = png(10, 10, 5);
    big.resize(5 * 1024 * 1024 + 1, 0);
    refused(&big, 413, "The image is larger than 5 MB.");
    assert_status(&get(running.address, "/capa/1", ""), 404);
}

#[test]
fn only_a_cataloguer_changes_covers_and_a_hidden_record_s_cover_is_staff_only() {
    let running = running();
    let address = running.address;
    let desk = sign_in(address, "desk");
    assert_status(
        &get(address, "/equipe/acervo/instancia/1/capas", &desk),
        403,
    );
    assert_status(&get(address, "/equipe/acervo/instancia/1/capas", ""), 303);
    assert_status(&upload(&running, &desk, 1, &png(30, 40, 9), true), 403);
    assert_status(
        &upload(&running, &running.cat, 1, &png(30, 40, 9), true),
        303,
    );
    let wrong = request(
        address,
        "POST",
        "/equipe/acervo/instancia/1/capas/1/remover",
        &format!(
            "{}Content-Type: application/x-www-form-urlencoded\r\n",
            running.cat
        ),
        "csrf=forged",
    );
    assert_status(&wrong, 403);
    // Item 8: hidden from the OPAC, the cover is only the staff's.
    let db = rusqlite::Connection::open(running.data.path().join("elzevir.db")).unwrap();
    db.execute("UPDATE instances SET opac_hidden = 1 WHERE id = 1", [])
        .unwrap();
    assert_status(&get(address, "/capa/1/miniatura", ""), 404);
    let staff = get(address, "/capa/1/miniatura", &running.cat);
    assert_status(&staff, 200);
    assert!(
        staff
            .to_ascii_lowercase()
            .contains("cache-control: private")
    );
}

#[test]
fn an_outside_address_loads_from_its_source_until_the_library_removes_it() {
    let running = running();
    let address = running.address;
    // What a lookup at Amazon keeps for the atlas (items 26 and 27), written as the run
    // writes it, with a new version for the OPAC's cache.
    let db = rusqlite::Connection::open(running.data.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "INSERT INTO cover_lookups (instance_id, isbn, looked_at, blocked)
             VALUES (2, '8571647593', 1800000000, 0);
         INSERT INTO cover_links (instance_id, source, address, found_at)
             VALUES (2, 'amazon',
                     'https://images-na.ssl-images-amazon.com/images/P/8571647593.01.MZZZZZZZ.jpg',
                     1800000000);
         UPDATE instances SET row_version = row_version + 1 WHERE id = 2;",
    )
    .unwrap();
    let small = "https://images-na.ssl-images-amazon.com/images/P/8571647593.01.TZZZZZZZ.jpg";
    let large = "https://images-na.ssl-images-amazon.com/images/P/8571647593.01.LZZZZZZZ.jpg";
    let results = searched(address, "atlas", "A fictional atlas");
    assert!(
        results.contains(&format!(
            "src=\"{small}\" alt=\"\" loading=\"lazy\" referrerpolicy=\"no-referrer\" data-cover>"
        )),
        "{results}"
    );
    // The drawn cover lies under the picture until it loads (item 29).
    assert!(
        results.contains("<span class=\"cover-stack opac-hit-cover result-cover\"><span class=\"book-cover\" aria-hidden=\"true\"><svg class=\"drawn-cover\""),
        "{results}"
    );
    // Item 12: the page lets in images from the sources that are on, and nothing else.
    let policy = results
        .lines()
        .find(|line| {
            line.to_ascii_lowercase()
                .starts_with("content-security-policy:")
        })
        .unwrap();
    assert!(
        policy.contains(
            "img-src 'self' https://books.google.com https://images-na.ssl-images-amazon.com;"
        ),
        "{policy}"
    );
    assert!(policy.contains("default-src 'self';"), "{policy}");
    let record = get(address, "/record/2", "");
    assert!(record.contains(&format!("src=\"{large}\"")), "{record}");
    // Item 24: the staff page names the source and the address, and removes it.
    let page = get(address, "/equipe/acervo/instancia/2/capas", &running.cat);
    assert!(
        page.contains("Amazon: the patron&#x27;s browser loads this address")
            || page.contains("Amazon: the patron&#39;s browser loads this address"),
        "{page}"
    );
    assert!(page.contains(large), "{page}");
    assert_status(
        &post(
            &running,
            "/equipe/acervo/instancia/2/capas/endereco/remover",
        ),
        303,
    );
    assert!(!get(address, "/search?q=atlas", "").contains(small));
    let blocked: bool = db
        .query_row(
            "SELECT blocked FROM cover_lookups WHERE instance_id = 2",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(blocked, "the ISBN is not looked up again");
    assert_status(
        &post(
            &running,
            "/equipe/acervo/instancia/2/capas/endereco/remover",
        ),
        404,
    );
}

fn gray_jpeg(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode_image(&image::GrayImage::from_pixel(
            width,
            height,
            image::Luma([128]),
        ))
        .unwrap();
    bytes
}

/// docs/specs/interface/camera.md, items 1, 2, 9 and 10: the buttons on the pages, and the
/// route that searches a picture only for the staff, and only a picture of the camera.
#[test]
fn the_camera_of_the_phone_reads_for_the_staff_alone() {
    let running = running();
    let send = |session: &str, kind: &str, picture: &[u8]| {
        let head = format!(
            "POST /equipe/camera/codigo HTTP/1.0\r\nHost: localhost\r\n{session}Content-Type: \
             {kind}\r\n"
        );
        String::from_utf8_lossy(&raw(running.address, &head, picture)).into_owned()
    };
    let table = gray_jpeg(640, 480);
    let seen = send(&running.cat, "image/jpeg", &table);
    assert_status(&seen, 200);
    assert!(seen.ends_with("{\"code\":null}"), "{seen}");
    assert!(seen.contains("cache-control: no-store"), "{seen}");
    assert_status(&send("", "image/jpeg", &table), 401);
    // What a form of another site can send.
    assert_status(&send(&running.cat, "text/plain", &table), 415);
    assert_status(&send(&running.cat, "image/jpeg", b"not a picture"), 422);
    assert_status(&send(&running.cat, "image/jpeg", &gray_jpeg(1921, 4)), 413);
    assert_status(
        &send(&running.cat, "image/jpeg", &vec![0; 1024 * 1024 + 1]),
        413,
    );

    let covers = get(
        running.address,
        "/equipe/acervo/instancia/1/capas",
        &running.cat,
    );
    assert!(
        covers.contains("data-camera-photo=\"#cover-image\""),
        "{covers}"
    );
    assert!(covers.contains("data-camera=\"#bar-query\""), "{covers}");
    let inventory = get(running.address, "/equipe/acervo/inventario", &running.cat);
    assert!(
        inventory.contains("data-camera=\"#inventory-barcodes\""),
        "{inventory}"
    );
}
