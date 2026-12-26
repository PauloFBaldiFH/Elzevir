// SPDX-License-Identifier: GPL-3.0-or-later
//! The fields a staff account last searched by (docs/specs/catalog/advanced-search.md,
//! items 64 to 67; evolution roadmap item W4-12).

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use super::super::csrf;
use super::{request, sign_in, start, status, with_accounts};

const EMPTY: &str = "/equipe/acervo?advanced=1";

fn page(address: SocketAddr, cookie: &str, path: &str) -> String {
    let page = request(address, "GET", path, cookie, "");
    assert_eq!(status(&page), "200", "{page}");
    page
}

/// The fields the empty panel offers.
fn offered(address: SocketAddr, cookie: &str) -> Option<String> {
    let page = page(address, cookie, EMPTY);
    let (_, rest) = page.split_once("Use the fields of my last search: ")?;
    Some(rest.split('<').next().unwrap_or_default().to_owned())
}

/// Waits for the offer: a search answers before its fields are stored.
fn offers(address: SocketAddr, cookie: &str, fields: &str) {
    let limit = Instant::now() + Duration::from_secs(20);
    loop {
        let now = offered(address, cookie);
        if now.as_deref() == Some(fields) {
            return;
        }
        assert!(Instant::now() < limit, "expected {fields}, got {now:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_empty_panel_offers_the_fields_of_the_accounts_last_search() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let (server, address) = start(data.path());
    let (here, there) = (sign_in(address, "adm"), sign_in(address, "adm"));
    let new = sign_in(address, "new");
    assert_eq!(offered(address, &here), None);

    // The plain box combines nothing, and neither do a page fetched ahead of a click and
    // a search opened by its saved name.
    page(address, &here, "/equipe/acervo?q=atlas&sort=title");
    let ahead = format!("{here}Sec-Fetch-Dest: empty\r\n");
    page(address, &ahead, "/equipe/acervo?q=atlas&in=subject");
    page(address, &here, "/equipe/acervo?q=atlas&in=subject&saved=9");
    page(
        address,
        &here,
        "/equipe/acervo?q=secretword&in=title&m=start&op2=or&in2=author&q2=otherword&sort=date",
    );
    offers(address, &here, "Title, Author");
    // On another computer too, and in no other account.
    offers(address, &there, "Title, Author");
    assert_eq!(offered(address, &new), None);

    // The panel waits for the words, which were not kept.
    let waiting = page(address, &here, "/equipe/acervo?q=&advanced=1&fields=last");
    let (_, panel) = waiting.split_once(r#"id="advanced-form""#).unwrap();
    for chosen in [
        r#"<option value="title" selected>Title</option>"#,
        r#"<option value="start" selected>"#,
        r#"<option value="or" selected>"#,
        r#"<option value="author" selected>Author</option>"#,
        r#"<option value="date" selected>"#,
    ] {
        assert!(panel.contains(chosen), "{chosen}: {panel}");
    }
    assert!(!waiting.contains("secretword") && !waiting.contains("otherword"));
    assert!(!waiting.contains("Use the fields of my last search"));

    // "Back to the standard" forgets them.
    let form = page(address, &here, "/equipe/preferencias");
    let body = format!("csrf={}&revisao=0&padrao=1", csrf(&form));
    let headers = format!("{here}Content-Type: application/x-www-form-urlencoded\r\n");
    let saved = request(address, "POST", "/equipe/preferencias", &headers, &body);
    assert_eq!(status(&saved), "303", "{saved}");
    assert_eq!(offered(address, &here), None);
    drop(server);
}
