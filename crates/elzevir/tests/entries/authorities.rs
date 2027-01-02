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

pub(super) fn person(heading: &str) -> NewContribution {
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

pub(super) fn topic(heading: &str) -> NewSubject {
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

pub(super) fn record(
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
pub(super) fn listed(
    address: std::net::SocketAddr,
    cookie: &str,
    path: &str,
    expected: &str,
) -> String {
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
    // To its page, and to a new one with what was typed (authorities.md, items 105 and 106).
    assert!(main.contains("/ficha\""), "{main}");
    assert!(
        main.contains(r#"href="/equipe/acervo/autoridades/nova?nome=qui""#),
        "{main}"
    );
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

/// The body of an answer, after its headers.
fn body_of(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").map_or("", |(_, body)| body)
}

const FILE: &str = "/equipe/acervo/autoridades/exportar/arquivo";

/// Authority export, items 25 to 28: the hub and the list lead to the form, which exports
/// every authority, some classes, or what the search found.
#[test]
fn the_authorities_go_out_whole_by_class_or_as_a_search_found_them() {
    let data = tempfile::tempdir().unwrap();
    with_authorities(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let get = |path: &str| request(address, "GET", path, &cat, "");
    let hub = get("/equipe/modulo/autoridades");
    assert!(
        hub.contains(r#"href="/equipe/acervo/autoridades/exportar""#),
        "{hub}"
    );
    let form = main_of(&get("/equipe/acervo/autoridades/exportar")).to_owned();
    assert_eq!(form.matches(r#"name="tipo""#).count(), 9, "{form}");
    assert_eq!(form.matches(" checked").count(), 10, "{form}");
    assert!(
        form.contains(r#"value="person" checked autofocus"#),
        "{form}"
    );
    assert!(form.contains(r#"name="codigo" value="Elzevir""#), "{form}");

    // One class, as RDF, named after the host asked.
    let people = get(&format!("{FILE}?tipo=person&formato=turtle"));
    assert_eq!(status(&people), "200", "{people}");
    let head = people.to_ascii_lowercase();
    assert!(head.contains("content-type: text/turtle"), "{people}");
    assert!(
        head.contains("content-disposition: attachment; filename=\"elzevir-authorities-20")
            && head.contains(".ttl\""),
        "{people}"
    );
    let resources = |answer: &str| body_of(answer).matches("madsrdf:Authority ;").count();
    // The two people of the first record, the merged one inside its successor, and the 30.
    assert_eq!(resources(&people), 32, "{people}");
    assert!(people.contains("madsrdf:variantLabel \"Quintal, Iris\""));
    assert!(!people.contains("Quaresmeiras"));
    let topics = get(&format!("{FILE}?tipo=topic&formato=turtle"));
    assert_eq!(resources(&topics), 1, "{topics}");

    // What a search found: more than a page of the list, numbered by the code given.
    let list = listed(address, &cat, "/equipe/acervo/autoridades?q=zan", "Zanetti");
    let link = "/equipe/acervo/autoridades/exportar?q=zan&#38;classe=agentes";
    assert!(list.contains(link), "{list}");
    let found = main_of(&get(&link.replace("&#38;", "&"))).to_owned();
    assert!(found.contains("The 30 agents that “zan” finds."), "{found}");
    assert!(!found.contains(r#"name="tipo""#), "{found}");
    let records = get(&format!(
        "{FILE}?q=zan&classe=agentes&formato=marcxml&codigo=BR-Exemplo"
    ));
    let xml = body_of(&records);
    assert_eq!(xml.matches("<record>").count(), 30, "{xml}");
    let code = "<controlfield tag=\"003\">BR-Exemplo</controlfield>";
    assert_eq!(xml.matches(code).count(), 30, "{xml}");
    let subjects = get(&format!("{FILE}?q=qua&classe=assuntos&formato=marcxml"));
    assert_eq!(body_of(&subjects).matches("<record>").count(), 1);
    assert!(subjects.contains("Quaresmeiras"), "{subjects}");
    drop(server);
}

/// Items 25 and 29: who may not catalogue gets the refusal page, and what cannot be
/// exported is said on the form, with what was typed.
#[test]
fn an_export_that_cannot_be_made_says_why_before_any_file() {
    let data = tempfile::tempdir().unwrap();
    with_authorities(data.path());
    let (server, address) = start(data.path());
    let new = sign_in(address, "new");
    let list = listed(address, &new, "/equipe/acervo/autoridades?q=zan", "Zanetti");
    assert!(!list.contains("autoridades/exportar"), "{list}");
    for path in ["/equipe/acervo/autoridades/exportar", FILE] {
        let refused = request(address, "GET", path, &new, "");
        assert_eq!(status(&refused), "403", "{refused}");
        assert!(
            refused.contains("Cataloguing") || refused.contains("Cataloging"),
            "{refused}"
        );
        let anonymous = request(address, "GET", path, "", "");
        assert_eq!(status(&anonymous), "303", "{anonymous}");
    }
    let cat = sign_in(address, "cat");
    for (asked, said) in [
        ("formato=marc21", "No class is chosen"),
        (
            "tipo=topic&codigo=%28BR%29",
            "“(BR)” cannot be an organization code",
        ),
        ("tipo=topic&codigo=", "“” cannot be an organization code"),
        ("tipo=meeting", "no authority of what was chosen"),
        ("q=xyzzy&classe=agentes", "no authority of what was chosen"),
    ] {
        let answer = request(address, "GET", &format!("{FILE}?{asked}"), &cat, "");
        assert_eq!(status(&answer), "422", "{asked}: {answer}");
        let main = main_of(&answer);
        assert!(main.contains(said), "{asked}: {main}");
        assert!(main.contains(r#"role="alert""#), "{asked}: {main}");
    }
    // The form keeps what was chosen.
    let kept = request(
        address,
        "GET",
        &format!("{FILE}?tipo=topic&formato=rdfxml&codigo=%28BR%29"),
        &cat,
        "",
    );
    let main = main_of(&kept);
    assert_eq!(main.matches(" checked").count(), 2, "{main}");
    assert!(main.contains(r#"value="topic" checked"#), "{main}");
    assert!(main.contains(r#"value="rdfxml" checked"#), "{main}");
    // The focus goes to what has to be corrected.
    assert!(
        main.contains(r#"aria-invalid="true" autofocus"#) && main.matches("autofocus").count() == 1,
        "{main}"
    );
    drop(server);
}

/// Item 29: a record whose stored original cannot be read is named before the file, and
/// the others go out once that was seen; RDF does not need the original.
#[test]
fn what_cannot_go_out_is_named_before_the_others_are_exported() {
    let data = tempfile::tempdir().unwrap();
    with_authorities(data.path());
    let database = data.path().join("elzevir.db");
    rusqlite::Connection::open(database)
        .unwrap()
        .execute_batch(
            "INSERT INTO authority_documents(sha256, original) VALUES('d', x'00');
             INSERT INTO authority_nodes(id, origin, agency, external_id, subject_id,
                                         projection, subject_version)
             SELECT 1, 'file', 'ORG', '7', id, '', row_version FROM subjects;
             INSERT INTO authority_evidence VALUES(1, 'd', '', 0, 99, 'utf-8', '');",
        )
        .unwrap();
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let get = |asked: &str| request(address, "GET", &format!("{FILE}?{asked}"), &cat, "");
    let answer = get("tipo=topic&tipo=person&formato=marc21");
    assert_eq!(status(&answer), "422", "{answer}");
    let main = main_of(&answer);
    assert!(
        main.contains("One authority cannot go out in this format:"),
        "{main}"
    );
    assert!(main.contains("<li>(ORG)7: "), "{main}");
    assert!(
        main.contains(r#"name="parcial" value="1">Export the other 32</button>"#),
        "{main}"
    );
    let others = get("tipo=topic&tipo=person&formato=marcxml&parcial=1");
    assert_eq!(status(&others), "200", "{others}");
    assert_eq!(body_of(&others).matches("<record>").count(), 32);
    // Nothing else to export: no button that would send an empty file.
    let alone = get("tipo=topic&formato=marc21");
    assert!(!alone.contains("parcial"), "{alone}");
    let rdf = get("tipo=topic&formato=turtle");
    assert_eq!(status(&rdf), "200", "{rdf}");
    assert!(rdf.contains("\"Quaresmeiras\""), "{rdf}");
    drop(server);
}
