// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of possible duplicates through the server (docs/specs/catalog/record-merge.md,
//! section 11): who sees it, what it offers, the line of the hub, and what was told apart.

use std::net::SocketAddr;

use elzevir_domain::catalog::InstanceId;

use super::merge_pages::{merger, numbered};
use crate::{assert_status, csrf, library, open, request, sign_in, start, stock};

const LIST: &str = "/equipe/acervo/duplicados";
const ISBN: &str = "978-85-7326-000-7";

/// The form that tells `one` apart from `other`, or lists the two again.
fn tell(
    address: SocketAddr,
    who: &str,
    token: &str,
    (one, other): (i64, i64),
    join: bool,
) -> String {
    let join = if join { "&juntar=1" } else { "" };
    let body = format!("csrf={token}&one={one}&others={other}{join}");
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", LIST, &headers, &body)
}

#[test]
fn records_with_one_number_are_listed_until_they_are_told_apart() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let InstanceId(one) = numbered(data.path(), "0002", &[ISBN]);
    let InstanceId(other) = numbered(data.path(), "0003", &["85-7326-000-9"]);
    merger(data.path());
    let (server, address) = start(data.path());
    let une = sign_in(address, "une");

    let hub = request(address, "GET", "/equipe/modulo/catalogo", &une, "");
    assert!(hub.contains("1 group of records that may be one"), "{hub}");
    let page = request(address, "GET", LIST, &une, "");
    assert_status(&page, 200);
    let merge = format!(
        "data-merge=\"/equipe/acervo/instancia/{other}/fundir\" data-choose=\"bf:Instance/{one}\""
    );
    for said in [
        "Same ISBN 9788573260007",
        "1 group",
        "those with the most copies first",
        "Garnier · 1 Item · Instance ",
        merge.as_str(),
        "Most Items",
    ] {
        assert!(page.contains(said), "{said}: {page}");
    }
    // The dialog it opens has the first one chosen.
    let dialog = format!("/equipe/acervo/instancia/{other}/fundir?para=bf%3AInstance%2F{one}");
    let dialog = request(address, "GET", &dialog, &une, "");
    assert!(dialog.contains(&format!("data-to=\"{one}\"")), "{dialog}");

    // A cataloguer who may not merge is told what is missing, and the hub has no line.
    let cat = sign_in(address, "cat");
    let html = format!("{cat}Accept: text/html\r\n");
    assert_status(&request(address, "GET", LIST, &html, ""), 403);
    let hub = request(address, "GET", "/equipe/modulo/catalogo", &cat, "");
    assert!(!hub.contains("records that may be one"), "{hub}");

    let token = csrf(&page);
    assert_status(&tell(address, &une, "outro", (other, one), false), 403);
    assert_status(&tell(address, &une, token, (other, other), false), 422);
    let gone = tell(address, &une, token, (other, 99_999), false);
    assert_status(&gone, 409);
    assert!(
        gone.contains("Instance 99999 is no longer in the catalog"),
        "{gone}"
    );
    let told = tell(address, &une, token, (other, one), false);
    assert_status(&told, 303);
    assert!(
        told.contains("location: /equipe/acervo/duplicados?feito=1"),
        "{told}"
    );

    let page = request(address, "GET", &format!("{LIST}?feito=1"), &une, "");
    for said in ["Marked. It is in", "No two records share an ISBN"] {
        assert!(page.contains(said), "{said}: {page}");
    }
    let history = format!("/equipe/acervo/instancia/{other}/historico");
    let lines = request(address, "GET", &history, &une, "");
    assert!(lines.contains("Marked as not the same record"), "{lines}");

    let apart = request(address, "GET", &format!("{LIST}?ver=separados"), &une, "");
    for said in ["1 pair", "the newest first", "List again", "Dom Casmurro"] {
        assert!(apart.contains(said), "{said}: {apart}");
    }
    let again = tell(address, &une, token, (one, other), true);
    assert!(
        again.contains("location: /equipe/acervo/duplicados?ver=separados&feito=1"),
        "{again}"
    );
    let page = request(address, "GET", LIST, &une, "");
    assert!(page.contains("1 group"), "{page}");
    drop(server);
    open(data.path()).shutdown().unwrap();
}
