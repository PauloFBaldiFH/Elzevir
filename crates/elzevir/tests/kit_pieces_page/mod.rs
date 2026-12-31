// SPDX-License-Identifier: GPL-3.0-or-later
//! The pieces of a kit: written by who catalogs, counted by the desk, told at the return and
//! at the next loan (docs/specs/circulation/kits.md).

use std::net::SocketAddr;

use super::{assert_status, csrf, library, request, selected_desk, sign_in, start, stock};

const PAGE: &str = "/equipe/circulacao/pecas";
const KIT: &str = "/equipe/circulacao/pecas?codigo=0001";

const PIECES: &str = "nome=cards&tem=24&nome=board&tem=1";

/// Sends a form of the page about the kit; once done, the page of the kit says it.
fn send(address: SocketAddr, cookie: &str, path: &str, token: &str, fields: &str) -> String {
    let headers = format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n");
    let body = format!("csrf={token}&codigo=0001&{fields}");
    let answer = request(address, "POST", path, &headers, &body);
    if answer.starts_with("HTTP/1.0 303") {
        return request(address, "GET", KIT, cookie, "");
    }
    answer
}

/// The desk does not write the list, who catalogs does, and does not count.
fn the_list_is_written(address: SocketAddr, cir: &str, cat: &str) {
    let post = |cookie: &str, path: &str, token: &str, fields: &str| {
        send(address, cookie, path, token, fields)
    };
    // The desk sees that there is nothing to count, and does not write the list.
    let none = request(address, "GET", KIT, cir, "");
    assert_status(&none, 200);
    assert!(
        none.contains("has no list of pieces") && !none.contains("name=\"lista\""),
        "{none}"
    );
    let desk = csrf(&none).to_owned();
    let list = format!("{PAGE}/lista");
    assert_status(&post(cir, &list, &desk, "versao=1&lista=1+board"), 403);
    let empty = post(cir, PAGE, &desk, "nome=board&tem=1&aqui=1");
    assert_status(&empty, 422);

    // Who catalogs writes it; a line that is no piece is named, and what was typed stays.
    let form = request(address, "GET", KIT, cat, "");
    let catalog = csrf(&form).to_owned();
    let version = form
        .split_once("name=\"versao\" value=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .unwrap()
        .0;
    let wrong = post(cat, &list, &catalog, &format!("versao={version}&lista=24"));
    assert_status(&wrong, 422);
    assert!(
        wrong.contains("line 1 has a number and no name") && wrong.contains(">24</textarea>"),
        "{wrong}"
    );
    let typed = format!("versao={version}&lista=24+cards%0D%0Aboard");
    let saved = post(cat, &list, &catalog, &typed);
    assert_status(&saved, 200);
    assert!(
        saved.contains("List of pieces saved.") && saved.contains(">24 cards\n1 board</textarea>"),
        "{saved}"
    );
    // The old version is refused, with what was typed.
    let stale = post(cat, &list, &catalog, &typed.replace("24", "20"));
    assert_status(&stale, 422);
    assert!(stale.contains("somebody changed this item"), "{stale}");
    // Who only catalogs does not count.
    let not_counted = post(cat, PAGE, &catalog, &format!("{PIECES}&aqui=1&aqui=1"));
    assert_status(&not_counted, 403);
}

/// The count records what is missing, and refuses what cannot be.
fn the_kit_is_counted(address: SocketAddr, cir: &str) {
    let desk = csrf(&request(address, "GET", KIT, cir, "")).to_owned();
    let post = |fields: &str| send(address, cir, PAGE, &desk, fields);
    let more = post(&format!("{PIECES}&aqui=25&aqui=1"));
    assert_status(&more, 422);
    assert!(
        more.contains("25 counted of") && more.contains("value=\"25\""),
        "{more}"
    );
    let no_number = post(&format!("{PIECES}&aqui=&aqui=1"));
    assert!(no_number.contains("is not a whole number"), "{no_number}");
    let counted = post(&format!("{PIECES}&aqui=22&aqui=1"));
    assert_status(&counted, 200);
    assert!(
        counted.contains("2 pieces are missing") && counted.contains("2 since "),
        "{counted}"
    );
    assert_status(&send(address, cir, PAGE, "x", PIECES), 403);

    // The list of every kit, of the branch where it is and of another.
    let every = request(address, "GET", PAGE, cir, "");
    assert!(
        every.contains("1 kit") && every.contains("2 cards, since "),
        "{every}"
    );
    let elsewhere = request(address, "GET", &format!("{PAGE}?biblioteca=1"), cir, "");
    assert!(
        elsewhere.contains("No kit has a piece missing"),
        "{elsewhere}"
    );
    let beyond = request(address, "GET", &format!("{PAGE}?pagina=9"), cir, "");
    assert_status(&beyond, 303);
}

#[test]
fn a_kit_is_listed_counted_and_told_from_one_loan_to_the_next() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let (_server, address) = start(data.path());
    let (cir, cat) = (sign_in(address, "cir"), sign_in(address, "cat"));
    the_list_is_written(address, &cir, &cat);
    the_kit_is_counted(address, &cir);
    let desk = csrf(&request(address, "GET", KIT, &cir, "")).to_owned();

    // The next loan and its return say it, and the return leads to the count.
    let record = request(address, "GET", &format!("/equipe/leitores/{ana}"), &cir, "");
    let branch = selected_desk(&record).to_owned();
    let act = |path: &str, fields: &str| {
        let headers = format!("{cir}Content-Type: application/x-www-form-urlencoded\r\n");
        let body = format!("csrf={desk}&barcode=0001&desk={branch}&{fields}");
        request(address, "POST", path, &headers, &body)
    };
    let lent = act(&format!("/equipe/leitores/{ana}/circulacao"), "op=lend");
    assert!(
        lent.contains("24 cards, 1 board")
            && lent.contains("Already missing before this loan: 2 cards"),
        "{lent}"
    );
    let returned = act("/equipe/circulacao/devolucao", "");
    assert!(
        returned.contains("Already missing before this return: 2 cards")
            && returned.contains(&format!("href=\"{KIT}\"")),
        "{returned}"
    );

    // Everything turned up.
    let all = send(
        address,
        &cir,
        PAGE,
        &desk,
        &format!("{PIECES}&aqui=22&aqui=1&tudo=sim"),
    );
    assert!(all.contains("Every piece is here"), "{all}");
    let history = "/equipe/circulacao/exemplar/1/historico";
    let history = request(address, "GET", history, &cir, "");
    assert!(
        history.contains("how many were missing: 2") && history.contains("every one was there"),
        "{history}"
    );
    let none = request(address, "GET", PAGE, &cir, "");
    assert!(none.contains("No kit has a piece missing"), "{none}");

    // Without either permission, the page says why.
    let lei = sign_in(address, "lei");
    assert_status(&request(address, "GET", PAGE, &lei, ""), 403);
    let unknown = request(address, "GET", &format!("{PAGE}?codigo=nada"), &cir, "");
    assert_status(&unknown, 404);
}
