// SPDX-License-Identifier: GPL-3.0-or-later
//! The titles of a package without a record, from its form to the public search
//! (docs/specs/acquisitions/electronic-resources.md, section 12).

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use super::*;

const SEARCH: &str = "/search?q=zoologia";
const SECRET: &str = "revistas.example";
const BLOCK: &str = "Also to read online";

/// What an anonymous visitor reads at `path`.
fn visit(all: &Person, path: &str) -> String {
    plain(&super::super::send(all.address, "GET", path, "", ""))
}

/// The page of `path` once it has `said`: the search follows in its own time.
fn once(all: &Person, path: &str, said: &str) -> String {
    let deadline = Instant::now() + Duration::from_mins(1);
    loop {
        let page = visit(all, path);
        if page.contains(said) {
            return page;
        }
        assert!(Instant::now() < deadline, "{said}: {page}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn the_public_search_shows_them_apart_where_the_library_says_so() {
    let data = tempfile::tempdir().unwrap();
    let (server, [all, ..]) = served(data.path());
    assert_status(&all.switch_module("electronic_resources", true), 303);
    let token = all.token();
    all.done(
        &format!("{PLATFORMS}/nova"),
        &format!(
            "csrf={token}&acao=salvar&nome=Revistas+do+Vale\
             &endereco=https%3A%2F%2F{SECRET}%2F&em_uso=1"
        ),
    );
    let package = format!("{PACKAGES}/1");
    let details = "&acao=salvar&nome=Pacote&plataforma=1&conteudo=journals&escolha=whole&em_uso=1";
    all.done(
        &format!("{PACKAGES}/novo"),
        &format!("csrf={token}{details}&publico=todos"),
    );
    let file = format!("{package}/titulos/arquivo");
    let mut rows = format!(
        "publication_title\tonline_identifier\ttitle_url\r\n\
         Zoologia fictícia\t2434-561X\thttps://{SECRET}/z\r\n"
    );
    for number in 1..=6 {
        write!(rows, "Anais {number}\t\thttps://{SECRET}/{number}\r\n").unwrap();
    }
    assert_status(&send_file(&all, &file, &token, &rows), 303);
    all.done(&format!("{file}/1"), &format!("csrf={token}&acao=usar"));
    let change = |more: &str| {
        let version = value_of(&all.get(&package), "versao");
        let form = format!("csrf={token}{details}&versao={version}{more}");
        assert_status(&all.post(&package, &form), 303);
    };

    // The page of health says when the index has them; the box is empty to begin with.
    never(&visit(&all, SEARCH), &[BLOCK, SECRET]);
    change("&publico=todos&na_busca=1");
    let page = once(&all, SEARCH, BLOCK);
    says(
        &page,
        &[
            "Nothing found for",
            "Zoologia fictícia",
            "href=\"https://revistas.example/z\"",
            "Revistas do Vale",
        ],
    );
    never(&page, &["There are others", "/record/"]);
    says(&visit(&all, "/search?q=2434-561X"), &[BLOCK]);
    let many = visit(&all, "/search?q=anais");
    assert_eq!(many.matches("class=\"library-page-title\"").count(), 5);
    says(&many, &["There are others"]);
    for path in [
        "/search?q=zoologia&page=2",
        "/search?q=zoologia&escopo=repositorios",
        "/api/v1/records?q=zoologia",
        "/search.rss?q=zoologia",
    ] {
        never(&visit(&all, path), &[SECRET]);
    }

    // For some: the name and for whom, without the address, and no cache keeps it.
    change("&publico=alguns&publico-biblioteca=1&na_busca=1");
    let page = visit(&all, SEARCH);
    says(
        &page,
        &[BLOCK, "whoever is at a computer of the library", "no-store"],
    );
    never(&page, &[SECRET]);

    // Turning the module off takes them out at once.
    assert_status(&all.switch_module("electronic_resources", false), 303);
    never(&visit(&all, SEARCH), &[BLOCK, "Zoologia"]);
    drop(server);
}
