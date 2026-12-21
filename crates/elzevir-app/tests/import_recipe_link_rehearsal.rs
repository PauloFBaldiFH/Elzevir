// SPDX-License-Identifier: GPL-3.0-or-later
//! Rehearsal of the link mappings of a version 3 recipe (spec
//! `import-recipe.md`, "Writing links", point 8).
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::recipe::Engine;
use elzevir_app::import::recipe::Recipe;
use elzevir_app::import::recipe::rehearse::{
    LeftOutLink, LinkCount, LinkRefusal, RefusedLink, Rehearsal, RehearsalError, rehearse,
    rehearse_with, valid_identifier,
};
use serde_json::{Value, json};

fn digest(byte: char) -> String {
    std::iter::repeat_n(byte, 64).collect()
}

fn columns(headers: &[&str]) -> Value {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header}))
        .collect()
}

/// Titles (1), places (2), authors (3) and a junction from titles to authors
/// (4): headings on the subject, N:1 and N:N.
fn document() -> Value {
    let mut titles = columns(&["Título", "Autores", "Código", "Local", "Assunto"]);
    titles[1]["separator"] = json!("|");
    json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": digest('1'), "reader": "columns-csv", "columns": titles,
             "primary_key": [3],
             "foreign_keys": [{"columns": [4], "member": 2, "key": [1]}]},
            {"sha256": digest('2'), "reader": "columns-csv",
             "columns": columns(&["id", "nome"]), "primary_key": [1]},
            {"sha256": digest('3'), "reader": "columns-csv",
             "columns": columns(&["id", "nome", "tipo", "viaf"]), "primary_key": [1]},
            {"sha256": digest('4'), "reader": "columns-csv",
             "columns": columns(&["obra", "autor", "funcao"]),
             "foreign_keys": [
                 {"columns": [1], "member": 1, "key": [3]},
                 {"columns": [2], "member": 3, "key": [1]}]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "Work.title"},
                {"position": 2, "target": "link"},
                {"position": 3, "target": "ignore"},
                {"position": 4, "target": "ignore"},
                {"position": 5, "target": "link"}
            ],
            "links": [
                {"role": "contribution", "member": 1, "heading": 2, "kind": "person",
                 "relator": "aut", "primary": true},
                {"role": "contribution", "member": 3, "via": 4, "heading": 2,
                 "kind": {"member": 3, "column": 3,
                          "values": {"p": "person", "c": "organization"}},
                 "relator": {"member": 4, "column": 3},
                 "identifier": {"member": 3, "column": 4}},
                {"role": "subject", "member": 1, "heading": 5, "kind": "topic",
                 "thesaurus": "lcsh"},
                {"role": "place", "member": 2, "heading": 2}
            ]
        }
    })
}

type Table = Vec<Vec<String>>;

fn table(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
}

fn titles() -> Table {
    table(
        "Título,Autores,Código,Local,Assunto\n\
         Dom Casmurro,Machado de Assis,1,10,Romance\n\
         Iracema,José de Alencar|Outro Autor,2,10,\n\
         Sem autor,,3,,Poesia\n\
         Perdido,Alguém,4,99,Contos",
    )
}

fn places() -> Table {
    table("id,nome\n10,Rio de Janeiro")
}

fn authors() -> Table {
    table(
        "id,nome,tipo,viaf\n\
         1,Machado de Assis,p,http://viaf.org/viaf/1\n\
         2,Garnier,c,\n\
         3,,p,\n\
         4,Fulano,x,",
    )
}

fn junction() -> Table {
    table("obra,autor,funcao\n1,1,aut\n1,2,pbl\n2,3,\n2,4,\n3,9,\n9,1,\n,1,")
}

fn recipe(document: &Value) -> Recipe {
    Recipe::parse(&serde_json::to_vec(document).unwrap()).unwrap()
}

fn run(recipe: &Recipe, tables: &[Table]) -> Result<Rehearsal, RehearsalError> {
    rehearse(recipe, |n| {
        tables
            .get(n - 1)
            .map(|t| t.iter().cloned().map(Ok::<_, ()>))
            .ok_or(())
    })
}

fn count(
    index: usize,
    links: u64,
    blank: u64,
    refused: u64,
    first: Option<RefusedLink>,
) -> LinkCount {
    LinkCount {
        index,
        links,
        blank,
        refused,
        first_refused: first,
        left_out: 0,
        first_left_out: None,
    }
}

fn first(member: usize, row: u64, reason: LinkRefusal) -> RefusedLink {
    RefusedLink {
        member,
        row,
        reason,
    }
}

#[test]
fn each_shape_counts_links_blank_headings_and_refused_rows() {
    let report = run(
        &recipe(&document()),
        &[titles(), places(), authors(), junction()],
    )
    .unwrap();
    assert_eq!(
        report.links,
        vec![
            // Two parts in row 3, a blank cell in row 4.
            count(1, 4, 1, 0, None),
            // Rows 2 and 3 link; row 4 reaches a blank heading; row 5 an
            // unknown kind (authors row 5); rows 6 and 7 point to no author
            // and no title; row 8 has a blank reference and links nothing.
            count(2, 2, 1, 3, Some(first(3, 5, LinkRefusal::UnknownKind))),
            count(3, 3, 1, 0, None),
            // Row 4 has no place; row 5 points to a place that is not there.
            count(
                4,
                2,
                0,
                1,
                Some(first(1, 5, LinkRefusal::DanglingReference))
            ),
        ]
    );
    assert!(!report.offerable());
}

fn left_out(mut count: LinkCount, left_out: u64, member: usize, row: u64) -> LinkCount {
    count.left_out = left_out;
    count.first_left_out = Some(LeftOutLink { member, row });
    count
}

#[test]
fn confirmed_orphan_references_leave_link_rows_out_instead_of_refusing() {
    let tables = [titles(), places(), authors(), junction()];
    let mut doc = document();
    // Only the junction's reference to the authors is confirmed: the row
    // that reaches no title is still refused.
    doc["source"]["members"][3]["foreign_keys"][1]["orphans"] = json!("leave_out");
    let report = run(&recipe(&doc), &tables).unwrap();
    assert_eq!(
        report.links[1],
        left_out(
            count(2, 2, 1, 2, Some(first(3, 5, LinkRefusal::UnknownKind))),
            1,
            4,
            6
        )
    );

    doc["source"]["members"][3]["foreign_keys"][0]["orphans"] = json!("leave_out");
    doc["source"]["members"][0]["foreign_keys"][0]["orphans"] = json!("leave_out");
    let report = run(&recipe(&doc), &tables).unwrap();
    assert_eq!(
        report.links[1],
        left_out(
            count(2, 2, 1, 1, Some(first(3, 5, LinkRefusal::UnknownKind))),
            2,
            4,
            6
        ),
        "the junction rows that reach no author and no title"
    );
    assert_eq!(
        report.links[3],
        left_out(count(4, 2, 0, 0, None), 1, 1, 5),
        "the title whose place is not there keeps its row, without the place"
    );
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["links"][3]["left_out"], 1);
    assert_eq!(json["links"][3]["first_left_out"]["row"], 5);
    assert!(json["links"][2].get("left_out").is_none());
    // One place reference in three misses: far outside the review band.
    assert!(!report.offerable());
}

#[test]
fn clean_links_keep_the_recipe_offerable() {
    let titles = table(
        "Título,Autores,Código,Local,Assunto\n\
         Dom Casmurro,Machado de Assis,1,10,Romance\n\
         Iracema,José de Alencar|Outro Autor,2,,",
    );
    let authors = table("id,nome,tipo,viaf\n1,Machado de Assis,p,n79029745\n2,Garnier,c,");
    let junction = table("obra,autor,funcao\n1,1,aut\n1,2,pbl\n2,1,");
    let report = run(&recipe(&document()), &[titles, places(), authors, junction]).unwrap();
    assert_eq!(
        report.links,
        vec![
            count(1, 3, 0, 0, None),
            count(2, 3, 0, 0, None),
            count(3, 1, 1, 0, None),
            count(4, 1, 0, 0, None),
        ]
    );
    assert!(report.offerable(), "{report:?}");
}

#[test]
fn identifiers_and_unpaired_cells_refuse_authority_rows() {
    let mut doc = document();
    doc["source"]["members"][2]["columns"][1]["separator"] = json!("|");
    let authors = table(
        "id,nome,tipo,viaf\n\
         1,Machado de Assis|Bruxo,p,\n\
         2,Garnier,c,http://viaf.org/a b",
    );
    let junction = table("obra,autor,funcao\n1,1,aut\n1,2,");
    let report = run(&recipe(&doc), &[titles(), places(), authors, junction]).unwrap();
    assert_eq!(
        report.links[1],
        count(2, 0, 0, 2, Some(first(3, 2, LinkRefusal::Unpaired)))
    );
    assert!(!report.offerable());
}

#[test]
fn a_subject_column_must_pair_with_the_headings() {
    let mut doc = document();
    doc["source"]["members"][0]["columns"][2]["separator"] = json!("|");
    doc["mapping"]["columns"][2]["target"] = json!("link");
    doc["mapping"]["links"][0]["identifier"] = json!({"member": 1, "column": 3});
    doc["source"]["members"][0]
        .as_object_mut()
        .unwrap()
        .remove("primary_key");
    doc["source"]["members"][3]["foreign_keys"] =
        json!([{"columns": [2], "member": 3, "key": [1]}]);
    // Without a subject key the junction mapping no longer fits: keep the
    // subject and place mappings only.
    let links = doc["mapping"]["links"].as_array_mut().unwrap();
    links.remove(1);
    let titles = table(
        "Título,Autores,Código,Local,Assunto\n\
         Um,A|B,x|y,10,\n\
         Dois,A|B,x,10,\n\
         Três,A|B|C,x|y,10,",
    );
    let report = run(&recipe(&doc), &[titles, places(), authors(), junction()]).unwrap();
    assert_eq!(
        report.links[0],
        count(1, 4, 0, 1, Some(first(1, 4, LinkRefusal::Unpaired)))
    );
}

#[test]
fn authority_rows_count_toward_the_key_bound() {
    let tables = [titles(), places(), authors(), junction()];
    let rehearsed = |bound| {
        rehearse_with(
            &recipe(&document()),
            |n| {
                tables
                    .get(n - 1)
                    .map(|t| t.iter().cloned().map(Ok::<_, ()>))
                    .ok_or(())
            },
            bound,
        )
    };
    assert!(rehearsed(1_000).is_ok());
    assert!(matches!(rehearsed(20), Err(RehearsalError::Budget)));
}

#[test]
fn the_report_names_reasons_and_leaves_links_out_without_mappings() {
    let report = run(
        &recipe(&document()),
        &[titles(), places(), authors(), junction()],
    )
    .unwrap();
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["links"][1]["first_refused"]["reason"], "unknown_kind");
    assert_eq!(
        json["links"][3]["first_refused"]["reason"],
        "dangling_reference"
    );
    let mut without = report;
    without.links.clear();
    let json = serde_json::to_value(&without).unwrap();
    assert!(json.get("links").is_none());
}

#[test]
fn identifiers_are_iris_or_short_control_numbers() {
    assert!(valid_identifier("http://viaf.org/viaf/1"));
    assert!(valid_identifier(
        "https://id.loc.gov/authorities/names/n79029745"
    ));
    assert!(valid_identifier("(OCoLC)12345"));
    assert!(!valid_identifier("https://"));
    assert!(!valid_identifier("https://id.loc.gov/a b"));
    assert!(!valid_identifier(&"1".repeat(65)));
    assert!(valid_identifier(&"1".repeat(64)));
    assert!(!valid_identifier("n79\u{7}029745"));
}
