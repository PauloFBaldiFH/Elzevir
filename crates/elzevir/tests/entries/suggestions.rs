// SPDX-License-Identifier: GPL-3.0-or-later
//! What the top bar suggests while someone types
//! (docs/specs/interface/bar-suggestions.md; evolution roadmap item W4-20): titles, agents
//! and controlled subjects, and never a patron. Every name is fictional.

use elzevir_app::catalog::NewSubject;

use super::authorities::{listed, person, record, topic};
use super::{open, request, sign_in, start, status, submit, with_accounts};

const PATH: &str = "/equipe/barra/sugestoes";

#[test]
fn the_bar_suggests_titles_and_authorities_and_never_a_patron() {
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let store = open(data.path());
    let only_for_searching = NewSubject {
        thesaurus: None,
        uncontrolled: true,
        ..topic("Quintais soltos")
    };
    submit(
        &store,
        record(
            "Águas do quintal",
            vec![person("Quintela, Íris")],
            vec![topic("Quintais"), only_for_searching],
        ),
    );
    // A fictional patron whose name begins with the same letters.
    store.shutdown().unwrap();
    rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO patrons (cardnumber, surname, first_name, branch_id, category_id, enrolled, expires)
             SELECT 'Q-1', 'Quintanilha', 'Leitora', branch_id, category_id, enrolled, expires
             FROM patrons LIMIT 1",
            [],
        )
        .unwrap();
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    let ask = |scope: &str, typed: &str| {
        let path = format!("{PATH}?escopo={scope}&q={typed}");
        request(address, "GET", &path, &new, "")
    };

    // The last word is unfinished and has no accent, and the title still answers, with its
    // agent after it. The subject belongs to the other scope.
    let catalog = listed(
        address,
        &new,
        &format!("{PATH}?escopo=acervo&q=aguas+qui"),
        "Águas do quintal",
    );
    assert_eq!(status(&catalog), "200", "{catalog}");
    assert!(catalog.contains(r#"href="/equipe/acervo?at="#), "{catalog}");
    let catalog = listed(
        address,
        &new,
        &format!("{PATH}?escopo=acervo&q=qui"),
        "Quintela",
    );
    let place = |text: &str| catalog.find(text).unwrap_or_else(|| panic!("{catalog}"));
    assert!(place("Águas do quintal") < place("Quintela, Íris"));
    assert!(!catalog.contains("Quintais"), "{catalog}");
    assert!(
        catalog.contains("2 suggestions. The down arrow chooses one."),
        "{catalog}"
    );

    let authorities = listed(
        address,
        &new,
        &format!("{PATH}?escopo=autoridades&q=qui"),
        "Quintais",
    );
    for expected in [
        "Quintela, Íris",
        "f=author%3AQuintela%2C%20%C3%8Dris",
        "f=subject%3AQuintais",
        "1 Work",
    ] {
        assert!(authorities.contains(expected), "{expected}: {authorities}");
    }
    // A term only for searching and the titles stay out (authorities.md, item 63).
    assert!(!authorities.contains("soltos"), "{authorities}");
    assert!(!authorities.contains("Águas"), "{authorities}");
    for page in [&catalog, &authorities] {
        assert!(!page.contains("Quintanilha"), "{page}");
    }

    // The other scopes, a code and two letters suggest nothing, also for whoever may do
    // everything.
    let adm = sign_in(address, "adm");
    for scope in ["leitores", "devolucao", "renovacao", "repositorios", ""] {
        let path = format!("{PATH}?escopo={scope}&q=quintanilha");
        assert_eq!(status(&request(address, "GET", &path, &adm, "")), "204");
    }
    for typed in ["qu", "0001234", "xyzzy"] {
        assert_eq!(status(&ask("acervo", typed)), "204", "{typed}");
    }
    let nobody = request(
        address,
        "GET",
        &format!("{PATH}?escopo=acervo&q=qui"),
        "",
        "",
    );
    assert_eq!(status(&nobody), "401", "{nobody}");
    drop(server);
}

/// The OPAC suggests to anyone, and only what the public's search finds
/// (bar-suggestions.md, items 12 to 15).
#[test]
fn the_opac_suggests_what_the_public_finds_and_nothing_hidden() {
    const ASKED: &str = "/search/sugestoes?q=";
    let data = tempfile::tempdir().unwrap();
    with_accounts(data.path());
    let store = open(data.path());
    let only_for_searching = NewSubject {
        thesaurus: None,
        uncontrolled: true,
        ..topic("Quintais soltos")
    };
    submit(
        &store,
        record(
            "Águas do quintal",
            vec![person("Quintela, Íris")],
            vec![topic("Quintais"), only_for_searching],
        ),
    );
    submit(
        &store,
        record(
            "Quintal secreto",
            vec![person("Quintela, Oculta")],
            vec![topic("Quintas veladas"), topic("Quintais")],
        ),
    );
    store.shutdown().unwrap();
    let hidden = rusqlite::Connection::open(data.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE instances SET opac_hidden = 1 WHERE id = (SELECT MAX(id) FROM instances)",
            [],
        )
        .unwrap();
    assert_eq!(hidden, 1);
    let (server, address) = start(data.path());

    let found = listed(address, "", &format!("{ASKED}qui"), "Quintais");
    assert_eq!(status(&found), "200", "{found}");
    let place = |text: &str| found.find(text).unwrap_or_else(|| panic!("{found}"));
    // Titles, then agents, then subjects, each said in words.
    assert!(place("Águas do quintal") < place("Quintela, Íris"));
    assert!(place("Quintela, Íris") < place(">Quintais<"));
    for expected in [
        "href=\"/record/",
        "href=\"/search?f=author%3AQuintela%2C%20%C3%8Dris\"",
        "href=\"/search?f=subject%3AQuintais\"",
        ">Author<",
        ">Subject<",
    ] {
        assert!(found.contains(expected), "{expected}: {found}");
    }
    // The hidden record, who wrote it and what only it is about; and a term for searching.
    for kept in ["secreto", "Oculta", "veladas", "soltos", "/equipe"] {
        assert!(!found.contains(kept), "{kept}: {found}");
    }
    // The staff see the hidden record in their bar.
    let staff = listed(
        address,
        &sign_in(address, "new"),
        &format!("{PATH}?escopo=acervo&q=secr"),
        "Quintal secreto",
    );
    assert_eq!(status(&staff), "200", "{staff}");

    for typed in [
        "secreto",
        "qu",
        "9788535902775",
        "xyzzy",
        "qui&escopo=repositorios",
    ] {
        let answer = request(address, "GET", &format!("{ASKED}{typed}"), "", "");
        assert_eq!(status(&answer), "204", "{typed}: {answer}");
    }
    let home = request(address, "GET", "/", "", "");
    assert!(
        home.contains(r#"data-suggest="/search/sugestoes""#),
        "{home}"
    );
    drop(server);
}
