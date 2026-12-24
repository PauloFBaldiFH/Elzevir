// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the last change through the server (docs/specs/catalog/undo.md, section 5): the
//! offer that goes with the answer to a save, the "Undo…" of a History, the page that undoes,
//! and what each answer says.

use std::net::SocketAddr;
use std::path::Path;

use super::bin_pages::{number, restore};
use crate::{assert_status, csrf, library, request, sign_in, start, stock};

/// Where the answer to a save says the change can be undone.
pub(super) fn offered(answer: &str) -> Option<&str> {
    answer.lines().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        name.eq_ignore_ascii_case("x-elzevir-undo").then_some(value)
    })
}

/// Sends the Work's form with a new title, as the canvas does.
fn rename(address: SocketAddr, session: &str, version: i64, title: &str) -> String {
    let page = request(address, "GET", "/equipe/acervo", session, "");
    let token = page
        .split_once("data-csrf=\"")
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    let headers = format!("{session}Content-Type: application/json\r\nX-Elzevir-Csrf: {token}\r\n");
    let body = format!(r#"{{"version":{version},"changes":[{{"Title":"{title}"}}]}}"#);
    let answer = request(address, "POST", "/equipe/acervo/obra/1", &headers, &body);
    assert_status(&answer, 200);
    answer
}

fn version(data: &Path) -> i64 {
    number(data, "SELECT row_version FROM works WHERE id = 1")
}

fn title(data: &Path) -> String {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT title FROM works WHERE id = 1", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_saved_change_is_offered_undone_from_its_page_and_redone() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let saved = rename(address, &cat, version(data.path()), "Dom Casmuro");
    let page = offered(&saved).expect("the save is offered").to_owned();
    assert!(page.starts_with("/equipe/acervo/desfazer/"), "{page}");

    // The History has "Undo…" on the last change only, and it leads to the same page.
    let history = "/equipe/acervo/obra/1/historico";
    let lines = request(address, "GET", history, &cat, "");
    assert_eq!(
        lines.matches("class=\"history-undo\"").count(),
        1,
        "{lines}"
    );
    assert!(lines.contains(&format!("href=\"{page}\"")), "{lines}");

    let shown = request(address, "GET", &page, &cat, "");
    assert_status(&shown, 200);
    for said in ["Changed by cat on ", "Dom Casmuro", "Undo</button>"] {
        assert!(shown.contains(said), "{said}: {shown}");
    }
    let undone = restore(address, &cat, &page, "");
    assert_status(&undone, 200);
    assert!(undone.contains("Undone. 1 block"), "{undone}");
    let redo = undone
        .split_once("href=\"/equipe/acervo/desfazer/")
        .map(|(_, rest)| rest.split_once('"').unwrap().0)
        .unwrap();
    let redo = format!("/equipe/acervo/desfazer/{redo}");
    assert_ne!(redo, page);

    // The same page again has nothing to undo, and says why without changing anything.
    let twice = request(address, "GET", &page, &cat, "");
    assert_status(&twice, 200);
    assert!(twice.contains("There is nothing to undo here"), "{twice}");
    let redone = restore(address, &cat, &redo, "");
    assert_status(&redone, 200);
    drop(server);
    assert_eq!(title(data.path()), "Dom Casmuro");
}

#[test]
fn undoing_is_refused_with_its_reason_to_who_came_late_and_to_who_may_not() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let first = rename(address, &cat, version(data.path()), "Primeiro");
    let first = offered(&first).unwrap().to_owned();
    // The page was open when another change came.
    let shown = request(address, "GET", &first, &cat, "");
    let token = csrf(&shown).to_owned();
    rename(address, &cat, version(data.path()), "Segundo");
    let form = format!("{cat}Content-Type: application/x-www-form-urlencoded\r\n");
    let late = request(address, "POST", &first, &form, &format!("csrf={token}"));
    assert_status(&late, 409);
    assert!(late.contains("role=\"alert\""), "{late}");
    for said in ["Nothing was undone.", "stays as it is: cat changed it on "] {
        assert!(late.contains(said), "{said}: {late}");
    }

    // Without the token, without the permission, and a change that never was.
    assert_status(&request(address, "POST", &first, &form, "csrf=x"), 403);
    let cir = sign_in(address, "cir");
    let html = format!("{cir}Accept: text/html\r\n");
    let refused = request(address, "GET", &first, &html, "");
    assert_status(&refused, 403);
    assert!(refused.contains("Cataloging"), "{refused}");
    let none = "/equipe/acervo/desfazer/999999";
    assert_status(&request(address, "GET", none, &cat, ""), 404);
    drop(server);
    assert_eq!(title(data.path()), "Segundo");
}
