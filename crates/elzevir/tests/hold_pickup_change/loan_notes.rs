// SPDX-License-Identifier: GPL-3.0-or-later
//! The notes patrons write about their loans, on the OPAC, at the desk and through the API
//! (docs/specs/circulation/loan-notes.md; docs/specs/opac/api.md, items 15 and 17b;
//! evolution item W2-26).

use super::*;

const LOANS: &str = "/api/v1/patron/loans";
const NOTE: &str = "/api/v1/patron/loans/{item}/note";
const LIST: &str = "/equipe/circulacao/notas";

/// Ana with `0001`, in a library that takes notes when `on`, and the running server; the
/// Item's id comes last.
fn lent(data: &Path, on: bool) -> (Server, SocketAddr, i64) {
    let ana = library(data);
    stock(data);
    let store = open(data);
    submit(
        &store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(Choice(ChoiceKey::PatronLoanNotes), ChoiceValue::Boolean(on))],
        }),
    );
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
            patron: PatronId(ana),
            barcode: "0001".to_owned(),
            desk: BranchId(1),
            on_site: false,
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            at: jiff::Zoned::now(),
            chosen_due: None,
            automatic_renewal: false,
            later_in_list: false,
        })),
    );
    store.shutdown().unwrap();
    let (server, address) = start_with_password(data, ana);
    let token = api_token(address);
    let loans = api(address, "GET", LOANS, LOANS, Some(&token), "").2;
    let item = loans.pointer("/0/item").and_then(serde_json::Value::as_i64);
    (server, address, item.unwrap())
}

fn page_of(item: i64) -> String {
    format!("/conta/emprestimos/{item}/nota")
}

fn post(address: SocketAddr, who: &str, path: &str, body: &str) -> String {
    let headers = format!("{who}Content-Type: application/x-www-form-urlencoded\r\n");
    request(address, "POST", path, &headers, body)
}

/// The attribute's value that follows `marker` in the page.
fn value_after<'a>(page: &'a str, marker: &str) -> &'a str {
    let (_, rest) = page.split_once(marker).unwrap();
    rest.split_once('"').unwrap().0
}

/// Items 2, 4, 5, 7 and 12: the patron writes, the staff read and mark, and the check-in
/// tells.
#[test]
fn a_note_goes_from_the_patrons_account_to_the_desk() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, item) = lent(data.path(), true);
    let ana = patron_sign_in(address);
    let path = page_of(item);
    let account = request(address, "GET", ACCOUNT, &ana, "");
    assert!(
        account.contains(&format!("<a href=\"{path}\">Write a note</a>")),
        "{account}"
    );
    let page = request(address, "GET", &path, &ana, "");
    assert_status(&page, 200);
    assert!(
        page.to_lowercase().contains("cache-control: no-store")
            && page.contains("Dom Casmurro")
            && page.contains("<code>0001</code>")
            && page.contains("Up to 500 characters"),
        "{page}"
    );
    let token = csrf(&page).to_owned();

    // Too long: the page keeps what was typed, and says why.
    let long = "a".repeat(501);
    let refused = post(address, &ana, &path, &format!("csrf={token}&nota={long}"));
    assert_status(&refused, 422);
    assert!(
        refused.contains(&long) && refused.contains("role=\"alert\""),
        "{refused}"
    );
    assert_status(&post(address, &ana, &path, "csrf=forged&nota=a"), 403);

    let written = format!("csrf={token}&nota=Page+12+is+%3Cb%3Etorn%3C%2Fb%3E.");
    let saved = follow(address, &ana, &post(address, &ana, &path, &written));
    assert!(
        saved.contains("Note saved. The staff will read it.")
            && saved.contains("Page 12 is &#60;b&#62;torn&#60;/b&#62;.")
            && saved.contains("Change the note"),
        "{saved}"
    );

    // The hub counts it, the list has it, and who only edits patrons does not read it.
    let cir = sign_in(address, "cir");
    // The hub counts at the branch of the session, which opens at the annex.
    let hub = request(address, "GET", "/equipe/modulo/circulacao", &cir, "");
    assert!(!hub.contains("on a loan not seen"), "{hub}");
    let body = format!("csrf={}&unidade=1&volta=/equipe", csrf(&hub));
    assert_status(&post(address, &cir, "/equipe/unidade", &body), 303);
    let hub = request(address, "GET", "/equipe/modulo/circulacao", &cir, "");
    assert!(hub.contains("1 patron’s note on a loan not seen"), "{hub}");
    let lei = sign_in(address, "lei");
    assert_status(&request(address, "GET", LIST, &lei, ""), 403);
    let list = request(address, "GET", LIST, &cir, "");
    assert_status(&list, 200);
    assert!(
        list.contains("1 note")
            && list.contains("Page 12 is &#60;b&#62;torn&#60;/b&#62;.")
            && list.contains("href=\"/equipe/leitores/1\"")
            && list.contains("<strong>Not seen</strong>"),
        "{list}"
    );
    let staff = csrf(&list).to_owned();
    let mark = value_after(&list, "name=\"nota\" value=\"").to_owned();
    let nothing = post(address, &cir, LIST, &format!("csrf={staff}&acao=vista"));
    assert_status(&nothing, 422);
    assert!(nothing.contains("Choose at least one note."), "{nothing}");
    for (body, status) in [
        ("csrf=forged&acao=vista".to_owned(), 403),
        (format!("csrf={staff}&acao=outra"), 400),
        (format!("csrf={staff}&acao=vista&nota=x"), 400),
    ] {
        assert_status(&post(address, &cir, LIST, &body), status);
    }
    let body = format!("csrf={staff}&acao=vista&mostrar=todas&nota={mark}");
    let marked = post(address, &cir, LIST, &body);
    let seen = follow(address, &cir, &marked);
    assert!(
        seen.contains("1 note marked.")
            && seen.contains("Mark as not seen")
            && !seen.contains("<strong>Not seen</strong>"),
        "{seen}"
    );
    let empty = request(address, "GET", LIST, &cir, "");
    assert!(empty.contains("No note waits to be seen."), "{empty}");

    // The check-in tells it even so.
    let desk = request(address, "GET", "/equipe/circulacao/devolucao", &cir, "");
    let body = format!("csrf={}&barcode=0001&desk=1", csrf(&desk));
    let back = post(address, &cir, "/equipe/circulacao/devolucao", &body);
    assert!(
        back.contains("Patron’s note of") && back.contains("&#60;b&#62;torn"),
        "{back}"
    );
    let history = request(address, "GET", "/equipe/leitores/1/historico", &cir, "");
    assert!(
        history.contains("Note about the loan written by the patron") && !history.contains("torn"),
        "{history}"
    );
}

/// Items 3 and 11: an Item the patron does not have, and a library that takes no notes.
#[test]
fn a_note_needs_a_loan_and_the_librarys_choice() {
    let data = tempfile::tempdir().unwrap();
    let (server, address, item) = lent(data.path(), true);
    let ana = patron_sign_in(address);
    let account = request(address, "GET", ACCOUNT, &ana, "");
    let token = csrf(&account);
    let missing = page_of(item + 1);
    for answer in [
        request(address, "GET", &missing, &ana, ""),
        post(address, &ana, &missing, &format!("csrf={token}&nota=a")),
    ] {
        assert_status(&answer, 303);
        assert!(answer.contains("location: /conta\r\n"), "{answer}");
    }
    let nobody = request(address, "GET", &page_of(item), "", "");
    assert!(nobody.contains("location: /conta/entrar"), "{nobody}");
    drop(server);

    let data = tempfile::tempdir().unwrap();
    let (_server, address, item) = lent(data.path(), false);
    let ana = patron_sign_in(address);
    let account = request(address, "GET", ACCOUNT, &ana, "");
    assert!(!account.contains("/nota\""), "{account}");
    let body = format!("csrf={}&nota=a", csrf(&account));
    let off = follow(address, &ana, &post(address, &ana, &page_of(item), &body));
    assert!(
        off.contains("The library does not take notes about loans on the account."),
        "{off}"
    );
    let cir = sign_in(address, "cir");
    let list = request(address, "GET", LIST, &cir, "");
    assert!(
        list.contains("The library does not take notes about loans now."),
        "{list}"
    );
    let token = api_token(address);
    let me = Some(token.as_str());
    let uri = format!("{LOANS}/{item}/note");
    let (status, _, answer) = api(address, "PUT", &uri, NOTE, me, r#"{"text": "a"}"#);
    assert_eq!((status, &answer["reason"]), (409, &"not_allowed".into()));
}

/// Item 10: the same rules for an application.
#[test]
fn an_application_writes_the_note_through_the_api() {
    let data = tempfile::tempdir().unwrap();
    let (_server, address, item) = lent(data.path(), true);
    let token = api_token(address);
    let me = Some(token.as_str());
    let uri = format!("{LOANS}/{item}/note");
    let put = |uri: &str, me: Option<&str>, body: &str| {
        let (status, _, answer) = api(address, "PUT", uri, NOTE, me, body);
        (status, answer)
    };
    let note = || api(address, "GET", LOANS, LOANS, me, "").2[0]["note"].clone();
    assert!(note().is_null());
    assert_eq!(put(&uri, None, r#"{"text": "a"}"#).0, 401);
    assert_eq!(put(&uri, me, r#"{"note": "a"}"#).0, 400);
    let long = format!(r#"{{"text": "{}"}}"#, "a".repeat(501));
    let (status, answer) = put(&uri, me, &long);
    assert_eq!((status, &answer["reason"]), (409, &"too_long".into()));
    let gone = format!("{LOANS}/{}/note", item + 1);
    assert_eq!(put(&gone, me, r#"{"text": "a"}"#).0, 404);
    assert_eq!(put(&uri, me, r#"{"text": " Torn. "}"#).0, 204);
    assert_eq!(note()["text"], "Torn.");
    assert!(note()["written_at"].is_string());
    assert_eq!(put(&uri, me, r#"{"text": ""}"#).0, 204);
    assert!(note().is_null());
}
