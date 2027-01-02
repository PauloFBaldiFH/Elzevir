// SPDX-License-Identifier: GPL-3.0-or-later
//! The page of a name or a subject in the OPAC (docs/specs/catalog/authorities.md, items
//! 125 to 131). Every name is fictional.

use super::*;

/// The agent of `heading` that titles name.
fn agent(data: &Path, heading: &str) -> i64 {
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM agents WHERE heading = ?1",
            [heading],
            |row| row.get(0),
        )
        .unwrap()
}

/// The life, the occupation and a note for the staff of `agent`, as the library writes them.
fn described(data: &Path, agent: i64) {
    let database = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    for (position, (kind, text)) in [
        ("biography", "Nasceu na serra."),
        ("occupation", "Escritora"),
        ("source", "Orelha do livro"),
        ("staff", "Conferir a data"),
    ]
    .into_iter()
    .enumerate()
    {
        database
            .execute(
                "INSERT INTO agent_notes (agent_id, position, kind, text) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![agent, i64::try_from(position).unwrap(), kind, text],
            )
            .unwrap();
    }
}

#[test]
fn the_page_of_a_name_tells_only_what_the_library_marked_and_lists_its_titles() {
    let data = tempfile::tempdir().unwrap();
    library(
        data.path(),
        &[
            ("Diário da serra", Some("Lagoa, Iara"), "Aves"),
            ("Cartas do rio", Some("Lagoa, Iara"), "Aves"),
        ],
    );
    let iara = agent(data.path(), "Lagoa, Iara");
    described(data.path(), iara);
    let (_server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    let path = format!("/author/{iara}");

    let page = once(address, &path, "Diário da serra");
    for text in ["Lagoa, Iara</h1>", "2 titles", "Cartas do rio", "noindex"] {
        assert!(page.contains(text), "{text}: {page}");
    }
    // A name nobody writes of has one list; and nothing of the person without a mark.
    for text in [
        "opac-authority-about",
        "Nasceu",
        "Escritora",
        "Orelha",
        "Conferir",
    ] {
        assert!(!page.contains(text), "{text}: {page}");
    }
    assert!(
        page.to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "{page}"
    );

    let marked = ["biography"];
    mark(
        address,
        &session,
        &csrf,
        "opac.portal.author_information",
        &marked,
    );
    let page = request(address, "GET", &path, "", "");
    assert!(
        page.contains("Life or history") && page.contains("Nasceu na serra."),
        "{page}"
    );
    for text in ["Escritora", "Orelha", "Conferir"] {
        assert!(!page.contains(text), "{text}: {page}");
    }
    // The record and the filtered results lead to it.
    let link = format!("href=\"{path}\"");
    let record = request(address, "GET", "/record/1", "", "");
    assert_eq!(record.matches(&link).count(), 2, "{record}");
    let results = request(address, "GET", "/search?f=author:Lagoa%2C+Iara", "", "");
    assert!(results.contains(&link), "{results}");

    for unknown in ["/author/999999", "/author/iara", "/subject/999999"] {
        let answer = request(address, "GET", unknown, "", "");
        assert!(answer.starts_with("HTTP/1.0 404 "), "{unknown}: {answer}");
    }
}

#[test]
fn the_page_of_a_subject_leads_to_the_terms_around_it_that_have_titles() {
    let data = tempfile::tempdir().unwrap();
    library(
        data.path(),
        &[
            ("Ninhos", None, "Aves"),
            ("Bichos do quintal", None, "Animais"),
        ],
    );
    let (_server, address) = start(data.path());
    let (session, csrf) = sign_in(address, "chefe", PASSWORD);
    link(address, &session, &csrf);
    let path = format!("/subject/{}", subject(data.path(), "Animais"));
    let page = once(address, &path, "Bichos do quintal");
    assert!(page.contains("Titles on this subject"), "{page}");
    assert!(
        !page.contains("Narrower") && !page.contains("Ninhos"),
        "{page}"
    );

    let choice = "technical.cataloging.authority_hierarchy";
    turn_on(address, &session, &csrf, choice);
    let page = request(address, "GET", &path, "", "");
    let birds = format!(
        "href=\"/subject/{}\">Aves</a>",
        subject(data.path(), "Aves")
    );
    assert!(page.contains("Narrower") && page.contains(&birds), "{page}");
    // Living beings have no title, so neither a line nor a page.
    assert!(!page.contains("Broader"), "{page}");
}
