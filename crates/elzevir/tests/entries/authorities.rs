// SPDX-License-Identifier: GPL-3.0-or-later
//! The top bar's Authorities scope (docs/specs/catalog/authorities.md, items 33 to 41;
//! evolution roadmap item W1-7): the last placeholder of the header gets its screen. Three
//! letters find the headings that begin with them and the authorities with a variant form
//! that does, and `Enter` opens the list. Every name is fictional.

use std::time::{Duration, Instant};

use elzevir_app::authority_merge::{AuthorityMerge, MergedPair};
use elzevir_app::catalog::{
    CatalogCommand, NewContribution, NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::WriteCommand;
use elzevir_domain::catalog::{AgentId, AgentKind, SubjectKind};

use super::{open, request, sign_in, start, status, submit, with_accounts};

fn person(heading: &str) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: Some("aut".to_owned()),
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn topic(heading: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: Some("lcsh".to_owned()),
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn record(
    title: &str,
    contributions: Vec<NewContribution>,
    subjects: Vec<NewSubject>,
) -> WriteCommand {
    WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
        work_title: title.to_owned(),
        work_description: elzevir_domain::statement::Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions,
        subjects,
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            ..NewInstance::default()
        },
    })))
}

/// The accounts of the other tests, and authorities: "Quaresma, Íris" keeps "Quintal,
/// Iris" as a variant form after a merge; "Quarto, Davi" has none; 30 more agents start
/// with "Zanetti"; one subject starts with "Quaresmeiras".
fn with_authorities(data: &std::path::Path) {
    with_accounts(data);
    let store = open(data);
    submit(
        &store,
        record(
            "Cadernos do jardim",
            vec![person("Quaresma, Íris"), person("Quarto, Davi")],
            vec![topic("Quaresmeiras")],
        ),
    );
    submit(
        &store,
        record("Bilhetes", vec![person("Quintal, Iris")], Vec::new()),
    );
    let names = (0..30)
        .map(|n| person(&format!("Zanetti, Autora {n:02}")))
        .collect();
    submit(&store, record("Antologia", names, Vec::new()));
    let agent = |heading: &str| -> (AgentId, i64) {
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT id, row_version FROM agents WHERE heading = ?1",
                    [heading],
                    |row| Ok((AgentId(row.get(0)?), row.get(1)?)),
                )
            })
            .unwrap()
    };
    let (from, from_version) = agent("Quintal, Iris");
    let (into, into_version) = agent("Quaresma, Íris");
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::MergeAuthorities(Box::new(AuthorityMerge {
            pair: MergedPair::Agents { from, into },
            from_version,
            into_version,
        }))),
    );
    store.shutdown().unwrap();
}

/// The main part of a page.
fn main_of(page: &str) -> &str {
    page.split_once("<main").map_or(page, |(_, main)| main)
}

/// The list at `path`, once the server's indexer has caught up with what it should find.
fn listed(address: std::net::SocketAddr, cookie: &str, path: &str, expected: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let page = request(address, "GET", path, cookie, "");
        if page.contains(expected) || Instant::now() > deadline {
            return page;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn three_letters_find_headings_and_variant_forms_and_enter_opens_the_list() {
    let data = tempfile::tempdir().unwrap();
    with_authorities(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    // The scope is a choice like the others, with its shortcut announced.
    let bar = request(address, "GET", "/equipe/barra", &cat, "");
    assert!(
        bar.contains(r#"data-tooltip="Authorities · Alt+A"><input type="radio" name="escopo" value="autoridades" data-shortcut="a""#)
            && !bar.contains("coming soon")
            && !bar.contains(" disabled"),
        "{bar}"
    );
    // Enter in the bar opens the list with what was typed.
    let sent = request(
        address,
        "GET",
        "/equipe/busca?escopo=autoridades&q=qui",
        &cat,
        "",
    );
    assert_eq!(status(&sent), "303", "{sent}");
    assert!(
        sent.contains("location: /equipe/acervo/autoridades?q=qui"),
        "{sent}"
    );
    // "qui" begins no heading: only the variant form kept by the merge holds it.
    let page = listed(
        address,
        &cat,
        "/equipe/acervo/autoridades?q=qui",
        "Quaresma",
    );
    assert_eq!(status(&page), "200", "{page}");
    let main = main_of(&page);
    assert!(main.contains(">Quaresma, Íris</a>"), "{main}");
    assert!(main.contains("Also known as: Quintal, Iris"), "{main}");
    assert!(main.contains("1–1 of 1"), "{main}");
    assert!(
        main.contains(r#"id="authority-query" name="q" value="qui" maxlength="200" autocomplete="off" autofocus"#),
        "{main}"
    );
    // "qua" begins two agent headings and a subject; accents are ignored.
    for typed in ["qua", "QU%C3%81"] {
        let main = main_of(&listed(
            address,
            &cat,
            &format!("/equipe/acervo/autoridades?q={typed}"),
            "Quarto",
        ))
        .to_owned();
        assert!(
            main.contains(">Quaresma, Íris</a>") && main.contains(">Quarto, Davi</a>"),
            "{typed}: {main}"
        );
        assert!(
            main.contains("Agents (2)") && main.contains("Subjects (1)"),
            "{typed}: {main}"
        );
        // "Quarto, Davi" has no variant form and its heading holds the text.
        assert!(!main.contains("Also known as"), "{typed}: {main}");
        // The heading leads to the Works that name it; cataloguers also get its History.
        assert!(
            main.contains(r#"href="/equipe/acervo?f=author%3AQuarto%2C%20Davi""#),
            "{main}"
        );
        assert!(main.contains("/historico\">History</a>"), "{main}");
    }
    let subjects = main_of(&listed(
        address,
        &cat,
        "/equipe/acervo/autoridades?q=qua&classe=assuntos",
        "Quaresmeiras",
    ))
    .to_owned();
    assert!(
        subjects.contains(">Quaresmeiras</a>") && !subjects.contains(">Quarto, Davi</a>"),
        "{subjects}"
    );
    drop(server);
}

#[test]
fn many_matches_come_in_pages_and_nothing_found_says_what_to_try() {
    let data = tempfile::tempdir().unwrap();
    with_authorities(data.path());
    let (server, address) = start(data.path());
    // An account without cataloguing reads the list, without the History links.
    let new = sign_in(address, "new");
    let first = main_of(&listed(
        address,
        &new,
        "/equipe/acervo/autoridades?q=zan",
        "Zanetti",
    ))
    .to_owned();
    assert!(first.contains("1–25 of 30"), "{first}");
    assert_eq!(
        first.matches("class=\"authority-line\"").count(),
        25,
        "{first}"
    );
    assert!(!first.contains("/historico"), "{first}");
    let next = "/equipe/acervo/autoridades?q=zan&#38;classe=agentes&#38;pagina=2";
    assert!(first.contains(next), "{first}");
    let second = main_of(&request(
        address,
        "GET",
        &next.replace("&#38;", "&"),
        &new,
        "",
    ))
    .to_owned();
    assert!(second.contains("26–30 of 30"), "{second}");
    assert_eq!(
        second.matches("class=\"authority-line\"").count(),
        5,
        "{second}"
    );
    let past = main_of(&request(
        address,
        "GET",
        "/equipe/acervo/autoridades?q=zan&pagina=9",
        &new,
        "",
    ))
    .to_owned();
    assert!(
        past.contains("No authority on this page; 30 in all."),
        "{past}"
    );
    let none = main_of(&request(
        address,
        "GET",
        "/equipe/acervo/autoridades?q=xyzzy",
        &new,
        "",
    ))
    .to_owned();
    assert!(
        none.contains("No authority has a name or a variant form that starts with “xyzzy”"),
        "{none}"
    );
    let empty = main_of(&request(
        address,
        "GET",
        "/equipe/acervo/autoridades",
        &new,
        "",
    ))
    .to_owned();
    assert!(empty.contains("Type the start of a name"), "{empty}");
    drop(server);
}
