// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of cords through the running server (docs/specs/catalog/cord-list.md;
//! evolution roadmap item W3-07): the page and the dialog, who may
//! open them, and that every cord the canvas draws is a line of the list. Every
//! name is fictional.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, NewContribution, NewInstance, NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::loans::CheckoutRequest;
use elzevir_domain::catalog::{AgentKind, BranchId, SubjectKind};
use elzevir_domain::patron::PatronId;

use super::{
    CirculationCommand, assert_status, library, open, request, sign_in, start, stock, submit,
};

mod role;

fn agent(heading: &str, role_term: Option<&str>, primary: bool) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: None,
        role_term: role_term.map(str::to_owned),
        primary,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

/// A Work by an author, with an illustrator and a contributor of no given role, about a
/// place; and 51 more Works of that author.
fn catalogued(data: &Path) -> i64 {
    let record = |title: &str, contributions, subjects| {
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
    };
    let author = || agent("Andrade, Lucia Ferraz", Some("author"), true);
    let store = open(data);
    let WriteOutput::Catalog(CatalogOutput::Record { work, .. }) = submit(
        &store,
        record(
            "Caminho da memoria",
            vec![
                author(),
                agent("Gusmao, Iris", Some("illustrator"), false),
                agent("Quadros, Davi", None, false),
            ],
            vec![NewSubject {
                kind: SubjectKind::Place,
                heading: "Serra do Mar".to_owned(),
                thesaurus: None,
                uncontrolled: false,
                subdivisions: Vec::new(),
                name_parts: Vec::new(),
                identifiers: Vec::new(),
                authority: None,
            }],
        ),
    ) else {
        panic!("no record");
    };
    for number in 1..=51 {
        submit(
            &store,
            record(&format!("Diario {number:02}"), vec![author()], Vec::new()),
        );
    }
    store.shutdown().unwrap();
    work.0
}

/// The main part of a page, where its own content is.
fn main_of(page: &str) -> &str {
    page.split_once("<main").map_or(page, |(_, main)| main)
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    tag.split_once(&format!(" {name}=\""))?
        .1
        .split_once('"')
        .map(|(value, _)| value)
}

/// The opening tags of `html` that carry `name`.
fn tags<'a>(html: &'a str, name: &str) -> Vec<&'a str> {
    html.split('<')
        .filter_map(|rest| rest.split_once('>').map(|(tag, _)| tag))
        .filter(|tag| attribute(tag, name).is_some())
        .collect()
}

/// The blocks the lines of the list at `block` lead to.
fn targets(address: SocketAddr, cookie: &str, block: &str) -> Vec<String> {
    let page = request(
        address,
        "GET",
        &format!("/equipe/acervo/cordas/{block}"),
        cookie,
        "",
    );
    assert_status(&page, 200);
    tags(&page, "data-to")
        .into_iter()
        .filter_map(|tag| attribute(tag, "data-to"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_cord_of_the_canvas_is_a_line_of_the_list_of_both_its_blocks() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    stock(data.path());
    catalogued(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let canvas = request(address, "GET", "/equipe/acervo", &cat, "");
    assert_status(&canvas, 200);
    let blocks = tags(&canvas, "data-block");
    let mut cords = 0;
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // A node's name is unique in its family only: an authority is numbered in each.
    for family in canvas.split("<li class=\"family\"").skip(1).take(4) {
        let blocks = tags(family, "data-block");
        let named: BTreeMap<&str, &str> = blocks
            .iter()
            .filter_map(|tag| Some((attribute(tag, "data-node")?, attribute(tag, "data-block")?)))
            .collect();
        for tag in &blocks {
            let own = attribute(tag, "data-block").unwrap();
            for parent in attribute(tag, "data-parent")
                .unwrap_or("")
                .split_whitespace()
            {
                let other = named[parent];
                for (from, to) in [(own, other), (other, own)] {
                    let list = lists
                        .entry(from.to_owned())
                        .or_insert_with(|| targets(address, &cat, from));
                    // The author has more Works than a page of the list shows.
                    let all = if from.starts_with("autoridade-") && !list.iter().any(|t| t == to) {
                        let next = request(
                            address,
                            "GET",
                            &format!("/equipe/acervo/cordas/{from}?pagina=2"),
                            &cat,
                            "",
                        );
                        next.contains(&format!("data-to=\"{to}\""))
                    } else {
                        list.iter().any(|t| t == to)
                    };
                    assert!(all, "{from} does not list {to}: {list:?}");
                    cords += 1;
                }
            }
        }
    }
    assert!(cords >= 14, "{cords} cords in {} blocks", blocks.len());
    drop(server);
}

#[test]
fn the_list_says_each_relation_its_role_and_a_role_that_was_not_given() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let work = catalogued(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let path = format!("/equipe/acervo/cordas/obra-{work}");
    let page = request(address, "GET", &path, &cat, "");
    let lines = |page: &str| -> Vec<String> {
        main_of(page)
            .split("class=\"cord-line\"")
            .skip(1)
            .map(|line| {
                let line = line.split_once("</a>").unwrap().0;
                let text: String = line
                    .split('<')
                    .map(|part| part.split_once('>').map_or("", |(_, text)| text))
                    .collect();
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            })
            .collect()
    };
    assert_eq!(
        lines(&page),
        [
            "written by Andrade, Lucia Ferraz · main entry · author",
            "contribution Gusmao, Iris · illustrator",
            "contribution Quadros, Davi · role not given",
            "about Serra do Mar · place",
            "edition Caminho da memoria",
        ]
    );
    assert!(main_of(&page).contains("5 relationships"), "{page}");
    // The way back is the family with the focus on the block (item 13).
    assert!(
        main_of(&page).contains(&format!("#f-w{work}/obra-{work}\">Back to the family")),
        "{page}"
    );

    // The dialog has the same lines, without the page around them.
    let dialog = request(address, "GET", &format!("{path}?janela=1"), &cat, "");
    assert_status(&dialog, 200);
    assert!(
        !dialog.contains("<main") && dialog.contains("cords-form"),
        "{dialog}"
    );
    assert_eq!(dialog.matches("class=\"cord-line\"").count(), 5);
    drop(server);
}

#[test]
fn a_long_list_has_pages_and_a_page_past_the_end_is_the_last() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let work = catalogued(data.path());
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let of_work = targets(address, &cat, &format!("obra-{work}"));
    let author = format!("/equipe/acervo/cordas/{}", of_work[0]);
    let first = request(address, "GET", &author, &cat, "");
    assert!(first.contains("52 relationships, page 1 of 2"), "{first}");
    assert_eq!(first.matches("class=\"cord-line\"").count(), 50);
    assert!(first.contains("?pagina=2\" rel=\"next\"") && !first.contains("rel=\"prev\""));
    for page in ["2", "9"] {
        let last = request(address, "GET", &format!("{author}?pagina={page}"), &cat, "");
        assert!(last.contains("page 2 of 2"), "{last}");
        assert_eq!(last.matches("class=\"cord-line\"").count(), 2);
        assert!(last.contains("main entry of"), "{last}");
    }
    drop(server);
}

#[test]
fn the_list_stays_on_the_catalogs_side_and_unknown_blocks_are_explained() {
    let data = tempfile::tempdir().unwrap();
    let ana = library(data.path());
    stock(data.path());
    let store = open(data.path());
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
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at: "2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })),
    );
    let instance: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT instance_id FROM items WHERE barcode = '0001'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let path = format!("/equipe/acervo/cordas/instancia-{instance}");
    // Whoever may see patrons gets the same list: it names the Item, never who has it.
    for login in ["cat", "lei", "cir"] {
        let page = request(address, "GET", &path, &sign_in(address, login), "");
        assert_status(&page, 200);
        let main = main_of(&page);
        assert!(main.contains("0001") && main.contains("On loan"), "{main}");
        assert!(
            !main.contains("Silva") && !main.contains("/equipe/leitores"),
            "{main}"
        );
    }
    let unsigned = request(address, "GET", &path, "", "");
    assert_status(&unsigned, 303);
    assert!(unsigned.contains("location: /equipe/login"), "{unsigned}");
    let cat = format!("{}Accept: text/html\r\n", sign_in(address, "cat"));
    for block in ["obra-999999", "obra", "leitor-1", "obra-1x"] {
        let page = request(
            address,
            "GET",
            &format!("/equipe/acervo/cordas/{block}"),
            &cat,
            "",
        );
        assert_status(&page, 404);
        assert!(page.contains("<main"), "{block} answers a bare 404: {page}");
    }
    drop(server);
}

/// A linking entry is a line with its relationship and goes to the record it names; the
/// other record has the line the other way round (linking-entries.md, item 16).
#[test]
fn the_list_of_a_serial_goes_to_the_title_that_continued_it() {
    let data = tempfile::tempdir().unwrap();
    library(data.path());
    let store = open(data.path());
    let serial = |number: &str, title: &str, entry: &str| {
        format!(
            "<record xmlns=\"http://www.loc.gov/MARC21/slim\">\
             <leader>00000nas a2200000 a 4500</leader>\
             <controlfield tag=\"001\">{number}</controlfield>\
             <controlfield tag=\"003\">XX-Ficticia</controlfield>\
             <datafield tag=\"245\" ind1=\"0\" ind2=\"0\"><subfield code=\"a\">{title}</subfield></datafield>\
             {entry}</record>"
        )
    };
    let entry = "<datafield tag=\"785\" ind1=\"0\" ind2=\"0\"><subfield code=\"t\">Revista da Costa</subfield>\
         <subfield code=\"w\">(XX-Ficticia)2</subfield></datafield>\
         <datafield tag=\"770\" ind1=\"0\" ind2=\" \"><subfield code=\"t\">Caderno das Marés</subfield></datafield>";
    let file = format!(
        "<collection xmlns=\"http://www.loc.gov/MARC21/slim\">{}{}</collection>",
        serial("1", "Boletim do Farol", entry),
        serial("2", "Revista da Costa", "")
    );
    elzevir_app::import::import_marcxml(
        file.as_bytes(),
        &store,
        &elzevir_app::import::ImportOptions::default(),
    )
    .unwrap();
    store.shutdown().unwrap();
    let (server, address) = start(data.path());
    let cat = sign_in(address, "cat");
    let list = |block: &str| {
        let path = format!("/equipe/acervo/cordas/{block}");
        request(address, "GET", &path, &cat, "")
    };
    let first = list("obra-1");
    let line = |page: &str, words: &str| -> String {
        main_of(page)
            .split("class=\"cord-line\"")
            .find(|line| line.contains(words))
            .unwrap()
            .to_owned()
    };
    let continued = line(&first, "continued by");
    assert!(continued.contains("data-to=\"obra-2\""), "{continued}");
    // What is not in the catalog is its title, with nowhere to go.
    let supplement = line(&first, "Caderno das Marés");
    assert!(!supplement.contains("data-to"), "{supplement}");
    let second = line(&list("obra-2"), "continuation of");
    assert!(second.contains("data-to=\"obra-1\""), "{second}");
    drop(server);
}
