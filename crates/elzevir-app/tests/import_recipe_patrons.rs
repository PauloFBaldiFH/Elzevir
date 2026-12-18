// SPDX-License-Identifier: GPL-3.0-or-later
//! Executable import recipe, version 4: patrons of one member (ADR 0020).
#![expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::import::recipe::patrons::Field;
use elzevir_app::import::recipe::{
    Document, Engine, Observed, PatronProblem, PatronRecipe, Recipe, RecipeError, Status,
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

const PATRON_HEADERS: [&str; 6] = ["matricula", "cartao", "nome", "cpf", "obs", "tipo"];

fn patron_member() -> Value {
    json!({"sha256": digest('a'), "reader": "columns-csv",
           "columns": columns(&PATRON_HEADERS), "primary_key": [1]})
}

fn patron_mapping(member: usize) -> Value {
    json!({
        "member": member,
        "agency": "cadastro-local",
        "branch": 1,
        "category": {"column": 6, "map": {"A": 2, "I": 3}},
        "enrolled": "2026-01-01",
        "columns": [
            {"position": 1, "target": "ignore"},
            {"position": 2, "target": "cardnumber"},
            {"position": 3, "target": "surname"},
            {"position": 4, "target": "cpf"},
            {"position": 5, "target": "staff_note"},
            {"position": 6, "target": "category"}
        ]
    })
}

/// A set captured for patrons: one member, patrons only.
fn patron_document() -> Value {
    json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [patron_member()]},
        "mapping": {"patrons": patron_mapping(1)}
    })
}

/// A mixed set: titles (1) and patrons (2).
fn mixed_document() -> Value {
    json!({
        "recipe": "elzevir-import",
        "version": 4,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": digest('1'), "reader": "columns-csv",
             "columns": columns(&["Título", "Código"]), "primary_key": [2]},
            patron_member()
        ]},
        "mapping": {
            "subject": 1,
            "columns": [
                {"position": 1, "target": "Work.title"},
                {"position": 2, "target": "ignore"}
            ],
            "patrons": patron_mapping(2)
        }
    })
}

fn bytes(document: &Value) -> Vec<u8> {
    serde_json::to_vec(document).unwrap()
}

fn patrons(document: &Value) -> Result<PatronRecipe, RecipeError> {
    PatronRecipe::parse(&bytes(document))
}

fn mixed(document: &Value) -> Result<Recipe, RecipeError> {
    Recipe::parse(&bytes(document))
}

fn problem(result: Result<PatronRecipe, RecipeError>) -> PatronProblem {
    match result {
        Err(RecipeError::Patrons(problem)) => problem,
        other => panic!("expected a patron problem, got {other:?}"),
    }
}

fn mixed_problem(result: Result<Recipe, RecipeError>) -> PatronProblem {
    match result {
        Err(RecipeError::Patrons(problem)) => problem,
        other => panic!("expected a patron problem, got {other:?}"),
    }
}

fn set(document: &mut Value, pointer: &str, value: Value) {
    *document.pointer_mut(pointer).unwrap() = value;
}

#[test]
fn a_patron_recipe_is_complete_and_canonical() {
    let recipe = patrons(&patron_document()).unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    let canonical = recipe.canonical().unwrap();
    let again = PatronRecipe::parse(&canonical).unwrap();
    assert_eq!(again, recipe);
    assert_eq!(again.canonical().unwrap(), canonical);
    assert_eq!(
        again.recipe_sha256().unwrap(),
        recipe.recipe_sha256().unwrap()
    );
    let text = String::from_utf8(canonical).unwrap();
    assert!(text.contains("\"enrolled\": \"2026-01-01\""), "{text}");
    assert!(!text.contains("\"subject\""), "{text}");
}

#[test]
fn a_document_is_read_as_its_kind() {
    let patron = Document::parse(&bytes(&patron_document())).unwrap();
    assert!(matches!(patron, Document::Patrons(_)));
    assert_eq!(patron.patrons().unwrap().member, 1);
    let catalog = Document::parse(&bytes(&mixed_document())).unwrap();
    assert!(matches!(catalog, Document::Catalog(_)));
    assert_eq!(catalog.patrons().unwrap().member, 2);
    assert_eq!(Document::parse(b"[]"), Err(RecipeError::Malformed));
}

#[test]
fn a_patron_recipe_holds_nothing_of_the_catalog() {
    let mut document = patron_document();
    document["mapping"]["subject"] = json!(1);
    // A subject makes it a catalog recipe, which then lacks its columns.
    assert_eq!(
        Document::parse(&bytes(&document)),
        Err(RecipeError::Malformed)
    );
    let mut document = patron_document();
    document["mapping"]["links"] = json!([]);
    assert_eq!(patrons(&document), Err(RecipeError::Malformed));
}

#[test]
fn a_patron_recipe_is_version_four() {
    let mut document = patron_document();
    set(&mut document, "/version", json!(3));
    assert_eq!(patrons(&document), Err(RecipeError::Version { found: 3 }));
}

#[test]
fn unchosen_values_leave_a_draft() {
    let cases = [
        ("/mapping/patrons/branch", json!("pending")),
        ("/mapping/patrons/category", json!("pending")),
        ("/mapping/patrons/columns/1/target", json!("pending")),
        ("/mapping/patrons/columns/2/target", json!("ignore")),
        ("/mapping/patrons/columns/1/target", json!("first_name")),
    ];
    for (pointer, value) in cases {
        let mut document = patron_document();
        set(&mut document, pointer, value);
        if pointer.ends_with("category") {
            // The map column has no map to read once the category is pending.
            set(
                &mut document,
                "/mapping/patrons/columns/5/target",
                json!("ignore"),
            );
        }
        let recipe = patrons(&document).unwrap_or_else(|error| panic!("{pointer}: {error}"));
        assert_eq!(recipe.status(), Status::Draft, "{pointer}");
    }
    for field in ["agency", "enrolled"] {
        let mut document = patron_document();
        document["mapping"]["patrons"]
            .as_object_mut()
            .unwrap()
            .remove(field);
        let recipe = patrons(&document).unwrap();
        assert_eq!(recipe.status(), Status::Draft, "{field}");
        assert!(
            !String::from_utf8(recipe.canonical().unwrap())
                .unwrap()
                .contains(field),
            "{field}"
        );
    }
}

#[test]
fn the_agency_follows_the_registration_plan() {
    let long = "a".repeat(129);
    for agency in ["", " local", "local ", "lo\ncal", long.as_str()] {
        let mut document = patron_document();
        set(&mut document, "/mapping/patrons/agency", json!(agency));
        assert_eq!(problem(patrons(&document)), PatronProblem::Agency);
    }
    let mut document = patron_document();
    set(
        &mut document,
        "/mapping/patrons/agency",
        json!("a".repeat(128)),
    );
    assert!(patrons(&document).is_ok());
}

#[test]
fn the_patron_member_is_listed_and_keyed() {
    for member in [0, 2] {
        let mut document = patron_document();
        set(&mut document, "/mapping/patrons/member", json!(member));
        assert_eq!(problem(patrons(&document)), PatronProblem::Member);
    }
    let mut document = patron_document();
    document["source"]["members"][0]
        .as_object_mut()
        .unwrap()
        .remove("primary_key");
    assert_eq!(problem(patrons(&document)), PatronProblem::Key);
}

#[test]
fn decisions_cover_each_column_with_a_patron_target() {
    let mut document = patron_document();
    document["mapping"]["patrons"]["columns"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert_eq!(problem(patrons(&document)), PatronProblem::Coverage);

    for target in [
        "Work.title",
        "preserve",
        "link",
        "password",
        "Item.catalog.barcode",
    ] {
        let mut document = patron_document();
        set(
            &mut document,
            "/mapping/patrons/columns/4/target",
            json!(target),
        );
        assert_eq!(
            problem(patrons(&document)),
            PatronProblem::Target { position: 5 },
            "{target}"
        );
    }

    let mut document = patron_document();
    set(
        &mut document,
        "/mapping/patrons/columns/4/target",
        json!("cardnumber"),
    );
    assert_eq!(
        problem(patrons(&document)),
        PatronProblem::RepeatedTarget { position: 5 }
    );
}

#[test]
fn branch_and_category_are_ids_or_maps_of_their_own_column() {
    let branch = PatronProblem::Choice {
        field: Field::Branch,
    };
    let category = PatronProblem::Choice {
        field: Field::Category,
    };
    let long = "x".repeat(65);
    let cases = [
        ("/mapping/patrons/branch", json!(0), branch),
        ("/mapping/patrons/branch", json!(-3), branch),
        // A map of column 6, whose decision is `category`, not `branch`.
        (
            "/mapping/patrons/branch",
            json!({"column": 6, "map": {"A": 1}}),
            branch,
        ),
        (
            "/mapping/patrons/category",
            json!({"column": 6, "map": {}}),
            category,
        ),
        (
            "/mapping/patrons/category",
            json!({"column": 6, "map": {"A": 0}}),
            category,
        ),
        (
            "/mapping/patrons/category",
            json!({"column": 6, "map": {" ": 2}}),
            category,
        ),
        (
            "/mapping/patrons/category",
            json!({"column": 6, "map": {long: 2}}),
            category,
        ),
        (
            "/mapping/patrons/category",
            json!({"column": 7, "map": {"A": 2}}),
            category,
        ),
        // Column 6 says `category` but the category is chosen once.
        ("/mapping/patrons/category", json!(4), category),
    ];
    for (pointer, value, expected) in cases {
        let mut document = patron_document();
        set(&mut document, pointer, value.clone());
        assert_eq!(problem(patrons(&document)), expected, "{pointer} {value}");
    }

    let mut document = patron_document();
    let values: serde_json::Map<String, Value> = (0..257)
        .map(|value| (value.to_string(), json!(2)))
        .collect();
    set(
        &mut document,
        "/mapping/patrons/category/map",
        Value::Object(values),
    );
    assert_eq!(problem(patrons(&document)), category);

    let mut document = patron_document();
    set(&mut document, "/mapping/patrons/branch", json!("main"));
    assert_eq!(patrons(&document), Err(RecipeError::Malformed));
}

#[test]
fn a_patron_recipe_checks_engine_and_headers() {
    let recipe = patrons(&patron_document()).unwrap();
    let header: Vec<String> = PATRON_HEADERS.iter().map(|&text| text.to_owned()).collect();
    let sha256 = digest('a');
    let observed = [Observed {
        sha256: &sha256,
        header: &header,
    }];
    assert_eq!(recipe.check(&observed), Ok(()));
    let changed: Vec<String> = header.iter().rev().cloned().collect();
    let observed = [Observed {
        sha256: &sha256,
        header: &changed,
    }];
    assert_eq!(
        recipe.check(&observed),
        Err(RecipeError::Header { member: 1 })
    );
    let mut stale = recipe;
    stale.engine.thesaurus += 1;
    assert_eq!(stale.check(&[]), Err(RecipeError::Engine));
}

#[test]
fn a_mixed_recipe_adds_patrons_to_the_catalog() {
    let recipe = mixed(&mixed_document()).unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    let canonical = recipe.canonical().unwrap();
    assert_eq!(Recipe::parse(&canonical).unwrap(), recipe);

    let mut document = mixed_document();
    set(&mut document, "/mapping/patrons/branch", json!("pending"));
    assert_eq!(mixed(&document).unwrap().status(), Status::Draft);
}

#[test]
fn patrons_and_version_four_go_together() {
    for version in [1, 2, 3] {
        let mut document = mixed_document();
        set(&mut document, "/version", json!(version));
        let result = mixed(&document);
        // Version 2 and 3 also miss their Items or links; patrons come first
        // only where nothing else is wrong.
        if version == 1 {
            assert_eq!(mixed_problem(result), PatronProblem::NeedsVersionFour);
        } else {
            assert!(result.is_err(), "{version}");
        }
    }
    let mut document = mixed_document();
    document["mapping"]
        .as_object_mut()
        .unwrap()
        .remove("patrons");
    assert_eq!(mixed_problem(mixed(&document)), PatronProblem::NoPatrons);
}

#[test]
fn the_patron_member_is_not_read_by_the_catalog() {
    let mut document = mixed_document();
    set(&mut document, "/mapping/patrons/member", json!(1));
    assert_eq!(mixed_problem(mixed(&document)), PatronProblem::Member);
}

#[test]
fn a_link_decision_needs_a_link_mapping_in_version_four_too() {
    let mut document = mixed_document();
    set(&mut document, "/mapping/columns/1/target", json!("link"));
    assert!(matches!(mixed(&document), Err(RecipeError::Links(_))));
}
