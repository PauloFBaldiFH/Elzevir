// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of a receipt on the patron's record, and the receipt that goes to the printer
//! by itself (docs/specs/circulation/receipts.md, items 7 to 13; evolution roadmap item
//! W7-02).

use super::{
    assert_status, csrf, late_return, library, request, request_bytes, selected_desk, sign_in,
    start, stock, value_of,
};

const AT_ONCE: &str = "data-print-slip=\"payment\" data-print-pdf";

/// The library's choices, as the page of the policy choices keeps them.
fn choose(data: &std::path::Path, sql: &str) {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

#[test]
fn a_payment_takes_the_next_number_and_its_receipt_goes_to_the_printer_once() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    choose(
        data.path(),
        "UPDATE circulation_settings
            SET receipt_numbering = 'annual', open_receipt_after_payment = 1",
    );
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    assert!(!page.contains(AT_ONCE), "{page}");
    let (token, desk) = (csrf(&page).to_owned(), selected_desk(&page).to_owned());
    let post = |send: &str, body: &str| {
        request(
            address,
            "POST",
            &format!("{record}/conta"),
            &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
            &format!("csrf={token}&desk={desk}&send={send}&{body}"),
        )
    };

    let send = value_of(&page, "send");
    let paid = post(&send, "op=pay&amount=2");
    assert_status(&paid, 200);
    let year = jiff::Zoned::now().year();
    assert!(
        paid.contains(&format!(">Receipt {year}-0001</a>")) && paid.contains(AT_ONCE),
        "{paid}"
    );
    // The payment recorded already is not sent to the printer again, nor numbered again.
    let again = post(&send, "op=pay&amount=2");
    assert!(
        again.contains("Already recorded: 2.00")
            && again.contains("Open the receipt")
            && !again.contains(AT_ONCE)
            && !again.contains(&format!("{year}-0002")),
        "{again}"
    );
    // A write-off is no payment: no number of its own by default, and nothing printed.
    let written = post(&value_of(&again, "send"), "op=writeoff&amount=1");
    assert_status(&written, 200);
    assert!(
        written.contains(">Receipt</a>") && !written.contains(AT_ONCE),
        "{written}"
    );
    let next = post(&value_of(&written, "send"), "op=pay&amount=1");
    assert!(
        next.contains(&format!(">Receipt {year}-0002</a>")),
        "{next}"
    );
    // Only the pages of the library itself may show the receipt in a frame.
    let credit = next
        .split_once("class=\"account-receipt-offer\"><a href=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let pdf = String::from_utf8_lossy(&request_bytes(address, credit, &cir)).to_lowercase();
    let head = pdf.split_once("\r\n\r\n").unwrap().0;
    assert!(
        head.contains("application/pdf") && head.contains("frame-ancestors 'self'"),
        "{head}"
    );
}

#[test]
fn a_library_that_chose_nothing_sees_what_it_saw() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    late_return(data.path(), ana);
    let (_server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = format!("/equipe/leitores/{ana}");
    let page = request(address, "GET", &record, &cir, "");
    let paid = request(
        address,
        "POST",
        &format!("{record}/conta"),
        &format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n"),
        &format!(
            "csrf={}&desk={}&send={}&op=pay&amount=2",
            csrf(&page),
            selected_desk(&page),
            value_of(&page, "send")
        ),
    );
    assert!(
        paid.contains(">Receipt</a>")
            && paid.contains("Open the receipt")
            && !paid.contains(AT_ONCE),
        "{paid}"
    );
}
