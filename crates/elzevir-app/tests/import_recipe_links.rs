// SPDX-License-Identifier: GPL-3.0-or-later
//! Executable import recipe, version 3: link mappings (ADR 0019).
#![expect(
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::recipe::project::{ProjectionError, Projector};
use elzevir_app::import::recipe::{Engine, LinkProblem, Recipe, RecipeError, Status};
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
/// (4), with one mapping of each shape.
fn document() -> Value {
    json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": digest('1'), "reader": "columns-csv",
             "columns": columns(&["Título", "Autores", "Código", "Local", "Assunto"]),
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

fn parse(document: &Value) -> Result<Recipe, RecipeError> {
    Recipe::parse(&serde_json::to_vec(document).unwrap())
}

fn link(document: &mut Value, index: usize) -> &mut Value {
    &mut document["mapping"]["links"][index]
}

fn refused(document: &Value) -> LinkProblem {
    match parse(document) {
        Err(RecipeError::Links(problem)) => problem,
        other => panic!("expected a link problem, got {other:?}"),
    }
}

#[test]
fn a_recipe_with_each_shape_is_complete_and_canonical() {
    let recipe = parse(&document()).unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    assert_eq!(recipe.links().len(), 4);
    assert!(!recipe.has_items());
    let canonical = recipe.canonical().unwrap();
    let again = Recipe::parse(&canonical).unwrap();
    assert_eq!(again.canonical().unwrap(), canonical);
    let text = String::from_utf8(canonical).unwrap();
    let c = text.find("\"c\": \"organization\"").unwrap();
    let p = text.find("\"p\": \"person\"").unwrap();
    assert!(c < p, "the kind map is written in byte order");
    assert!(!text.contains("\"uncontrolled\""));
    assert!(!text.contains("\"via\": null"));
}

#[test]
fn links_need_version_three_and_version_three_needs_links() {
    let mut without = document();
    without["mapping"].as_object_mut().unwrap().remove("links");
    for position in [2, 5] {
        without["mapping"]["columns"][position - 1]["target"] = json!("ignore");
    }
    assert_eq!(refused(&without), LinkProblem::Count);
    let mut older = document();
    older["version"] = json!(2);
    assert!(parse(&older).is_err());
    let mut empty = document();
    empty["mapping"]["links"] = json!([]);
    assert_eq!(refused(&empty), LinkProblem::Count);
}

#[test]
fn a_subject_mapping_without_a_thesaurus_keeps_the_recipe_a_draft() {
    let mut doc = document();
    link(&mut doc, 2)
        .as_object_mut()
        .unwrap()
        .remove("thesaurus");
    assert_eq!(parse(&doc).unwrap().status(), Status::Draft);
    link(&mut doc, 2)["uncontrolled"] = json!(true);
    assert_eq!(parse(&doc).unwrap().status(), Status::Complete);
    link(&mut doc, 2)["thesaurus"] = json!("lcsh");
    assert_eq!(refused(&doc), LinkProblem::Thesaurus { index: 3 });
    let mut bad = document();
    link(&mut bad, 2)["thesaurus"] = json!("lc sh");
    assert_eq!(refused(&bad), LinkProblem::Thesaurus { index: 3 });
}

#[test]
fn link_decisions_and_subject_mappings_agree() {
    let mut unnamed = document();
    unnamed["mapping"]["columns"][2]["target"] = json!("link");
    assert_eq!(refused(&unnamed), LinkProblem::Decision { position: 3 });
    let mut unmarked = document();
    unmarked["mapping"]["columns"][1]["target"] = json!("preserve");
    assert_eq!(refused(&unmarked), LinkProblem::Decision { position: 2 });
    let mut twice = document();
    link(&mut twice, 2)["heading"] = json!(2);
    assert_eq!(refused(&twice), LinkProblem::Column { index: 3 });
}

#[test]
fn each_role_takes_only_its_own_fields() {
    let mut place_kind = document();
    link(&mut place_kind, 3)["kind"] = json!("topic");
    assert_eq!(refused(&place_kind), LinkProblem::Role { index: 4 });
    let mut subject_relator = document();
    link(&mut subject_relator, 2)["relator"] = json!("aut");
    assert_eq!(refused(&subject_relator), LinkProblem::Role { index: 3 });
    let mut no_kind = document();
    link(&mut no_kind, 0)
        .as_object_mut()
        .unwrap()
        .remove("kind");
    assert_eq!(refused(&no_kind), LinkProblem::Role { index: 1 });
}

#[test]
fn kinds_come_from_the_catalog_lists() {
    let mut unknown = document();
    link(&mut unknown, 0)["kind"] = json!("author");
    assert_eq!(refused(&unknown), LinkProblem::Kind { index: 1 });
    let mut alias = document();
    link(&mut alias, 2)["kind"] = json!("agent");
    assert_eq!(refused(&alias), LinkProblem::Kind { index: 3 });
    let mut subject_column = document();
    link(&mut subject_column, 2)["kind"] =
        json!({"member": 1, "column": 5, "values": {"t": "person"}});
    assert_eq!(refused(&subject_column), LinkProblem::Kind { index: 3 });
    let mut blank_value = document();
    link(&mut blank_value, 1)["kind"]["values"] = json!({" ": "person"});
    assert_eq!(refused(&blank_value), LinkProblem::Kind { index: 2 });
    let mut genre = document();
    link(&mut genre, 2)["kind"] = json!("genre_form");
    assert!(parse(&genre).is_ok());
}

#[test]
fn a_fixed_relator_is_on_the_lc_list_and_one_mapping_is_primary() {
    let mut relator = document();
    link(&mut relator, 0)["relator"] = json!("autor");
    assert_eq!(refused(&relator), LinkProblem::Relator { index: 1 });
    let mut primary = document();
    link(&mut primary, 1)["primary"] = json!(true);
    assert_eq!(refused(&primary), LinkProblem::Primary { index: 2 });
}

#[test]
fn members_and_keys_fit_one_shape() {
    let mut no_key = document();
    no_key["source"]["members"][0]
        .as_object_mut()
        .unwrap()
        .remove("foreign_keys");
    assert_eq!(refused(&no_key), LinkProblem::Shape { index: 4 });
    let mut via_subject = document();
    link(&mut via_subject, 1)["via"] = json!(1);
    assert_eq!(refused(&via_subject), LinkProblem::Shape { index: 2 });
    let mut subject_via = document();
    link(&mut subject_via, 0)["via"] = json!(4);
    assert_eq!(refused(&subject_via), LinkProblem::Shape { index: 1 });
    let mut far = document();
    link(&mut far, 1)["relator"] = json!({"member": 1, "column": 2});
    assert_eq!(refused(&far), LinkProblem::Column { index: 2 });
    let mut out = document();
    link(&mut out, 3)["heading"] = json!(3);
    assert_eq!(refused(&out), LinkProblem::Column { index: 4 });
}

#[test]
fn a_recipe_with_links_is_not_written_by_this_build() {
    let recipe = parse(&document()).unwrap();
    assert_eq!(
        Projector::new(&recipe).err(),
        Some(ProjectionError::LinksNotWritten)
    );
}
