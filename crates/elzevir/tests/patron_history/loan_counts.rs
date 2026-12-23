// SPDX-License-Identifier: GPL-3.0-or-later
//! The day's loan counts of a patron (docs/specs/circulation/loan-counts.md): reached from
//! the record, counted by the fields the library chose, and logged as an opening.

use super::super::{assert_status, library, open, request, sign_in, start, stock, store_access};
use super::counted;

#[test]
fn the_loan_counts_open_from_the_record_and_are_logged() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let record = request(address, "GET", &format!("/equipe/leitores/{ana}"), &cir, "");
    let counts = format!("/equipe/leitores/{ana}/contagens");
    assert!(record.contains(&format!("href=\"{counts}\"")), "{record}");
    let (_, openings) = counted(data.path(), ana);
    let empty = request(address, "GET", &counts, &cir, "");
    assert_status(&empty, 200);
    assert!(empty.contains("This patron has no loan now"), "{empty}");
    // Ana keeps no reading history: the page says what that leaves out.
    assert!(
        empty.contains("This patron keeps no reading history"),
        "{empty}"
    );
    assert_eq!(counted(data.path(), ana).1, openings + 1);

    let cat = sign_in(address, "cat");
    assert_status(&request(address, "GET", &counts, &cat, ""), 403);
    let unknown = request(
        address,
        "GET",
        "/equipe/leitores/999999/contagens",
        &cir,
        "",
    );
    assert_status(&unknown, 404);
    drop(server);

    let store = open(data.path());
    store_access::lend_first_item(&store, ana, "2026-11-02T10:00:00-03:00");
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cir = sign_in(address, "cir");
    let page = request(address, "GET", &counts, &cir, "");
    drop(server);
    for column in [
        "Location",
        "Circulation policy",
        "Collection",
        "On loan now",
    ] {
        assert!(
            page.contains(&format!("<th scope=\"col\">{column}</th>")),
            "{column}: {page}"
        );
    }
    assert!(
        page.contains(
            "<td>None</td><td>Livros</td><td>None</td><td>1</td><td>0</td><td>0</td><td>1</td>"
        ),
        "{page}"
    );
    // The page names no title.
    assert!(!page.contains("Dom Casmurro"), "{page}");
}
