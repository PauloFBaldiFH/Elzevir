// SPDX-License-Identifier: GPL-3.0-or-later
//! The role given from the list of cords (docs/specs/catalog/cord-list.md, items 15 to
//! 20). Every name is fictional.

use std::net::SocketAddr;
use std::path::Path;

use super::*;

/// The value of the hidden field `name` in the form of the line of `person`.
fn field(page: &str, person: &str, name: &str) -> String {
    let line = page
        .split("<li>")
        .find(|line| line.contains("class=\"cord-line\"") && line.contains(person))
        .unwrap_or_else(|| panic!("no line of {person}: {page}"));
    line.split_once(&format!("name=\"{name}\" value=\""))
        .unwrap_or_else(|| panic!("no {name} in {line}"))
        .1
        .split_once('"')
        .unwrap()
        .0
        .to_owned()
}

/// The form of the line of `person`, with `role` in it, as the dialog or the page sends it.
fn form(page: &str, person: &str, role: &str) -> String {
    let hidden = ["csrf", "obra", "autoridade", "versao", "pagina"]
        .map(|name| format!("{name}={}", field(page, person, name)))
        .join("&");
    format!("papel={}&{hidden}", role.replace(' ', "+"))
}

fn posting(cookie: &str) -> String {
    format!("{cookie}Content-Type: application/x-www-form-urlencoded\r\n")
}

/// The line of `person` as text.
fn line(page: &str, person: &str) -> String {
    let line = main_of(page)
        .split("class=\"cord-line\"")
        .skip(1)
        .find(|line| line.contains(person))
        .unwrap_or_else(|| panic!("no line of {person}: {page}"));
    let line = line.split_once("</a>").unwrap().0;
    let text: String = line
        .split('<')
        .map(|part| part.split_once('>').map_or("", |(_, text)| text))
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn instance_of(data: &Path, work: i64) -> i64 {
    let store = open(data);
    let instance = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM instances WHERE work_id = ?1",
                [work],
                |row| row.get(0),
            )
        })
        .unwrap();
    store.shutdown().unwrap();
    instance
}

fn marc(address: SocketAddr, cookie: &str, instance: i64) -> String {
    let path = format!("/equipe/acervo/instancia/{instance}/marc");
    let bytes = super::super::request_bytes(address, &path, cookie);
    let text = String::from_utf8_lossy(&bytes).into_owned();
    text.split_once("\r\n\r\n").unwrap().1.to_owned()
}

#[test]
fn a_role_is_given_and_changed_from_the_list_and_the_rest_of_the_work_stays() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let work = catalogued(data.path());
    let instance = instance_of(data.path(), work);
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let path = format!("/equipe/acervo/cordas/obra-{work}");
    let before = marc(address, &cat, instance);
    assert!(before.contains("Quadros, Davi") && !before.contains("trl"));

    let page = request(address, "GET", &path, &cat, "");
    assert!(page.contains("Give the role of Quadros, Davi"), "{page}");
    assert!(page.contains("Change the role of Gusmao, Iris"), "{page}");
    let sent = request(
        address,
        "POST",
        &format!("{path}/papel"),
        &posting(&cat),
        &form(&page, "Quadros, Davi", "trl"),
    );
    assert_status(&sent, 303);
    assert!(
        sent.contains(&format!("location: {path}?pagina=1&papel=gravado")),
        "{sent}"
    );
    let page = request(
        address,
        "GET",
        &format!("{path}?pagina=1&papel=gravado"),
        &cat,
        "",
    );
    assert!(page.contains("The role was saved."), "{page}");
    assert_eq!(
        line(&page, "Quadros, Davi"),
        "contribution Quadros, Davi · translator"
    );
    // The other contributors, their order and their roles are as they were.
    assert_eq!(
        line(&page, "Andrade"),
        "written by Andrade, Lucia Ferraz · main entry · author"
    );
    assert_eq!(
        line(&page, "Gusmao"),
        "contribution Gusmao, Iris · illustrator"
    );

    // The exported record gains the role of that name and nothing else of the others.
    let after = marc(address, &cat, instance);
    assert!(after.contains("Quadros, Davi\u{1f}4trl"), "{after}");
    for kept in ["Andrade, Lucia Ferraz", "Gusmao, Iris", "Serra do Mar"] {
        assert_eq!(
            before.matches(kept).count(),
            after.matches(kept).count(),
            "{kept}"
        );
    }

    // From the agent's list, in the dialog: a term gives way to the role chosen.
    let agent = field(&page, "Gusmao", "autoridade");
    let of_agent = format!("/equipe/acervo/cordas/autoridade-{agent}");
    let dialog = request(address, "GET", &format!("{of_agent}?janela=1"), &cat, "");
    let answer = request(
        address,
        "POST",
        &format!("{of_agent}/papel"),
        &posting(&cat),
        &format!("{}&janela=1", form(&dialog, "Caminho da memoria", "edt")),
    );
    assert_status(&answer, 200);
    assert!(
        !answer.contains("<main") && answer.contains("The role was saved."),
        "{answer}"
    );
    assert!(
        answer.contains("· editor") && !answer.contains("illustrator"),
        "{answer}"
    );

    // Each change is in the History of the Work (item 18).
    let history = request(
        address,
        "GET",
        &format!("/equipe/acervo/obra/{work}/historico"),
        &cat,
        "",
    );
    assert_status(&history, 200);
    assert!(
        history.contains("trl") || history.contains("ontribut"),
        "{history}"
    );
    drop(server);
}

#[test]
fn a_role_refused_says_why_and_stores_nothing() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let work = catalogued(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let path = format!("/equipe/acervo/cordas/obra-{work}");
    let page = request(address, "GET", &path, &cat, "");
    let send = |cookie: &str, body: &str| {
        request(
            address,
            "POST",
            &format!("{path}/papel"),
            &posting(cookie),
            body,
        )
    };

    let empty = send(&cat, &form(&page, "Quadros, Davi", "  "));
    assert_status(&empty, 422);
    assert!(empty.contains("because the role is empty"), "{empty}");
    let long = "x".repeat(101);
    let refused = send(&cat, &form(&page, "Quadros, Davi", &long));
    assert_status(&refused, 422);
    // What was typed stays, in the form left open on its line.
    assert!(
        refused.contains("has 101 characters and at most 100 fit")
            && refused.contains(&format!("value=\"{long}\""))
            && refused.contains("class=\"cord-role\" open"),
        "{refused}"
    );

    // Someone else changed the Work after the list was read.
    let stored = send(&cat, &form(&page, "Gusmao, Iris", "ill"));
    assert_status(&stored, 303);
    let stale = send(&cat, &form(&page, "Quadros, Davi", "trl"));
    assert_status(&stale, 409);
    assert!(stale.contains("someone else changed this Work"), "{stale}");
    assert_eq!(
        line(&stale, "Quadros, Davi"),
        "contribution Quadros, Davi · role not given"
    );
    // The list read again carries the version it now has.
    let again = send(&cat, &form(&stale, "Quadros, Davi", "trl"));
    assert_status(&again, 303);

    // A name that is not in the Work.
    let page = request(address, "GET", &path, &cat, "");
    let body = form(&page, "Quadros, Davi", "trl");
    let own = format!("autoridade={}", field(&page, "Quadros, Davi", "autoridade"));
    let gone = send(&cat, &body.replace(&own, "autoridade=999999"));
    assert_status(&gone, 409);
    assert!(
        gone.contains("no longer a contributor of the Work"),
        "{gone}"
    );

    // Without permission there is no action, and the address says what is missing.
    let lei = sign_in(address, "lei");
    let read_only = request(address, "GET", &path, &lei, "");
    assert_status(&read_only, 200);
    assert!(!read_only.contains("cord-role"), "{read_only}");
    assert_status(&send(&lei, &body), 403);
    // A form of another session is refused.
    let token = field(&page, "Quadros, Davi", "csrf");
    assert_status(&send(&cat, &body.replace(&token, "other")), 403);
    drop(server);
}

#[test]
fn a_name_with_two_contributions_is_given_its_roles_in_the_works_form() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let work = catalogued(data.path());
    let store = open(data.path());
    let version: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT row_version FROM works WHERE id = ?1",
                [work],
                |row| row.get(0),
            )
        })
        .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::UpdateWork(Box::new(
            elzevir_app::catalog::WorkUpdate {
                work: elzevir_domain::catalog::WorkId(work),
                row_version: version,
                changes: vec![elzevir_app::catalog::WorkChange::Contributions(vec![
                    agent("Andrade, Lucia Ferraz", Some("author"), true),
                    agent("Gusmao, Iris", Some("illustrator"), false),
                    agent("Gusmao, Iris", Some("translator"), false),
                ])],
            },
        ))),
    );
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let path = format!("/equipe/acervo/cordas/obra-{work}");
    let page = request(address, "GET", &path, &cat, "");
    assert_eq!(
        line(&page, "Gusmao"),
        "contribution Gusmao, Iris · illustrator · translator"
    );
    assert!(!page.contains("role of Gusmao, Iris"), "{page}");
    // A form that names it all the same stores nothing.
    let agent = page
        .split_once("data-to=\"autoridade-")
        .unwrap()
        .1
        .split("data-to=\"autoridade-")
        .nth(1)
        .unwrap()
        .split_once('"')
        .unwrap()
        .0;
    let own = format!("autoridade={}", field(&page, "Andrade", "autoridade"));
    let refused = request(
        address,
        "POST",
        &format!("{path}/papel"),
        &posting(&cat),
        &form(&page, "Andrade", "trl").replace(&own, &format!("autoridade={agent}")),
    );
    assert_status(&refused, 409);
    assert!(
        refused.contains("a contributor of the Work 2 times"),
        "{refused}"
    );
    drop(server);
}
