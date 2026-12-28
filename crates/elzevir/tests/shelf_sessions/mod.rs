// SPDX-License-Identifier: GPL-3.0-or-later
//! The live inventory at the shelf through the running server.

use super::{assert_status, csrf, library, request, sign_in, start, stock};

/// docs/specs/catalog/inventory.md, section 6: a session at the shelf answers each reading,
/// to the script with a line alone and without it with the page.
#[test]
fn a_session_at_the_shelf_answers_each_reading() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let path = "/equipe/acervo/inventario/estante";
    let cir = sign_in(address, "cir");
    assert_status(&request(address, "GET", path, &cir, ""), 403);
    let from = request(address, "GET", "/equipe/acervo/inventario", &cat, "");
    assert!(from.contains(&format!("href=\"{path}\"")), "{from}");
    let page = request(address, "GET", path, &cat, "");
    assert_status(&page, 200);
    let token = csrf(&page).to_owned();
    let form = format!("{cat}Content-Type: application/x-www-form-urlencoded\r\n");
    let post = |path: &str, body: &str| {
        let body = format!("csrf={token}&{body}");
        request(address, "POST", path, &form, &body)
    };
    let backwards = post(path, "ordem=ddc&call_number_from=900&call_number_to=100");
    assert_status(&backwards, 422);
    assert!(
        backwards.contains("ends before it starts") && backwards.contains("value=\"900\""),
        "{backwards}"
    );
    let opened = post(path, "ordem=ddc");
    assert_status(&opened, 303);
    let session = format!("{path}/1");
    assert!(opened.contains(&format!("location: {session}")), "{opened}");
    let shown = request(address, "GET", &session, &cat, "");
    assert_status(&shown, 200);
    assert!(shown.contains("Whole collection · Dewey (CDD)"), "{shown}");
    let reading = format!("{session}/leitura");
    let line = post(&reading, "key=a&barcode=0001&parte=1");
    assert_status(&line, 200);
    assert!(
        line.contains("x-elzevir-read: 1\r\n")
            && line.contains("x-elzevir-attention: 0\r\n")
            && line.contains("In place")
            && !line.contains("<html"),
        "{line}"
    );
    assert_status(&post(&reading, "key=b&barcode=&parte=1"), 422);
    // The reading is in the History of its Item.
    let item: i64 = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT id FROM items WHERE barcode = '0001'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let history = format!("/equipe/circulacao/exemplar/{item}/historico");
    let history = request(address, "GET", &history, &cat, "");
    assert!(history.contains("Read at the shelf"), "{history}");
    // Without the script the page comes back with the line on top. The barcode is looked for
    // in its own element: the form's random token may have the same digits.
    let read = post(&reading, "key=c&barcode=ZZZ");
    assert_status(&read, 200);
    assert!(
        read.contains("Books read: 2 · Need attention: 1")
            && read.find(">ZZZ<").unwrap() < read.find(">0001<").unwrap(),
        "{read}"
    );
    // Signed out, the script is told so and keeps the reading; a forged one is refused.
    let signed_out = "Content-Type: application/x-www-form-urlencoded\r\n";
    let body = "csrf=x&key=d&barcode=0001&parte=1";
    assert_status(&request(address, "POST", &reading, signed_out, body), 401);
    assert_status(&request(address, "POST", &reading, &form, body), 403);
    // What is missing and what needs attention, as a page and as a file.
    let needs = request(address, "GET", &format!("{session}/atencao"), &cat, "");
    assert!(
        needs.contains("One reading")
            && needs.contains("<td>ZZZ</td>")
            && !needs.contains(">0001<"),
        "{needs}"
    );
    let missing = request(address, "GET", &format!("{session}/faltantes"), &cat, "");
    assert_status(&missing, 200);
    assert!(!missing.contains(">0001<"), "{missing}");
    let file = format!("{session}/atencao?formato=csv");
    let file = request(address, "GET", &file, &cat, "");
    assert!(
        file.contains("content-type: text/csv") && file.contains("\r\nZZZ,,,no Item has this"),
        "{file}"
    );
    assert_status(
        &request(address, "GET", &format!("{session}/atencao"), &cir, ""),
        403,
    );
    let ended = post(&format!("{session}/encerrar"), "");
    assert_status(&ended, 303);
    let late = post(&reading, "key=e&barcode=0001&parte=1");
    assert_status(&late, 409);
    assert!(late.contains("This session ended on"), "{late}");
    let shown = request(address, "GET", &session, &cat, "");
    assert!(
        !shown.contains("shelf-form") && shown.contains("ended on"),
        "{shown}"
    );
    drop(server);
}

/// A session that is gone is told in the frame of the staff, and not on the public page of an
/// address of nothing.
#[test]
fn a_session_that_is_gone_is_told_in_the_frame_of_the_staff() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let path = "/equipe/acervo/inventario/estante";
    let token = csrf(&request(address, "GET", path, &cat, "")).to_owned();
    let reader = format!("{cat}Accept: text/html\r\n");
    for page in ["99", "99/faltantes"] {
        let gone = request(address, "GET", &format!("{path}/{page}"), &reader, "");
        assert_status(&gone, 404);
        assert!(gone.contains("id=\"bar-query\""), "{gone}");
    }
    let form = format!("{reader}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}");
    let ended = request(
        address,
        "POST",
        &format!("{path}/99/encerrar"),
        &form,
        &body,
    );
    assert_status(&ended, 404);
    assert!(ended.contains("no longer exists"), "{ended}");
    drop(server);
}
