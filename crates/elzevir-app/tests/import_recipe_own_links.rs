// SPDX-License-Identifier: GPL-3.0-or-later
//! Links a person chooses for one column of the titles' table (spec
//! `import-recipe.md`, "Writing links", point 11). Every name is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::import::recipe::own_links::offered;
use elzevir_app::import::recipe::{Engine, Recipe, Status};
use serde_json::{Value, json};

const HEADER: [&str; 6] = ["id", "titulo", "autor", "outros", "assuntos", "funcoes"];

fn document(version: u8, targets: [&str; 6], links: &Value) -> Value {
    let columns: Value = (1..)
        .zip(HEADER)
        .map(|(position, header): (usize, _)| json!({"position": position, "header": header}))
        .collect();
    let decisions: Value = (1..)
        .zip(targets)
        .map(|(position, target): (usize, _)| json!({"position": position, "target": target}))
        .collect();
    let mut mapping = json!({"subject": 1, "columns": decisions});
    if !links.is_null() {
        let mapping = mapping.as_object_mut().unwrap();
        mapping.insert("links".to_owned(), links.clone());
    }
    json!({
        "recipe": "elzevir-import",
        "version": version,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [{"sha256": "1".repeat(64), "reader": "columns-csv",
            "columns": columns, "primary_key": [1]}]},
        "mapping": mapping
    })
}

fn parse(document: &Value) -> Recipe {
    Recipe::parse(&serde_json::to_vec(document).unwrap()).unwrap()
}

fn plain() -> Recipe {
    parse(&document(
        1,
        [
            "preserve",
            "Work.title",
            "pending",
            "pending",
            "pending",
            "ignore",
        ],
        &Value::Null,
    ))
}

fn chosen(choices: &[(usize, &str)]) -> BTreeMap<usize, String> {
    let choices = choices.iter();
    choices
        .map(|(at, name)| (*at, (*name).to_owned()))
        .collect()
}

/// The choices a page sends back when nothing was changed.
fn shown(recipe: &Recipe) -> BTreeMap<usize, String> {
    (1..=6).map(|at| (at, recipe.shown_target(at))).collect()
}

#[test]
fn a_link_chosen_by_name_is_the_mapping_written_by_hand() {
    let mut recipe = plain();
    recipe.choose_targets(&chosen(&[
        (3, "link.main.person"),
        (4, "link.contribution.organization"),
        (5, "link.subject.topic.uncontrolled"),
    ]));
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    let by_hand = parse(&document(
        3,
        ["preserve", "Work.title", "link", "link", "link", "ignore"],
        &json!([
            {"role": "contribution", "member": 1, "heading": 3, "kind": "person",
             "primary": true},
            {"role": "contribution", "member": 1, "heading": 4, "kind": "organization"},
            {"role": "subject", "member": 1, "heading": 5, "kind": "topic",
             "uncontrolled": true},
        ]),
    ));
    assert_eq!(recipe, by_hand);

    // What the screen shows, sent back, changes nothing.
    let same = shown(&recipe);
    assert_eq!(same.get(&3).unwrap(), "link.main.person");
    assert_eq!(same.get(&2).unwrap(), "Work.title");
    recipe.choose_targets(&same);
    assert_eq!(recipe, by_hand);

    // Taking them all away gives back the recipe there was.
    recipe.choose_targets(&chosen(&[(3, "pending"), (4, "pending"), (5, "pending")]));
    assert_eq!(recipe, plain());
}

#[test]
fn every_link_on_offer_reads_back_as_itself() {
    for link in offered() {
        let name = link.name();
        let mut recipe = plain();
        recipe.choose_targets(&chosen(&[(5, &name)]));
        recipe.validate().unwrap();
        assert_eq!(recipe.named_link(5), Some(link), "{name}");
        assert_eq!(recipe.shown_target(5), name);
        assert_eq!(recipe.version, 3);
    }
}

#[test]
fn a_list_still_to_be_chosen_leaves_a_draft_and_a_code_settles_it() {
    let mut recipe = plain();
    recipe.choose_targets(&chosen(&[
        (3, "ignore"),
        (4, "ignore"),
        (5, "link.subject.topic"),
    ]));
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Draft);
    recipe.choose_targets(&chosen(&[(5, "link.subject.topic.lcsh")]));
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    assert_eq!(recipe.shown_target(5), "link.subject.topic.lcsh");
}

#[test]
fn names_that_say_nothing_are_refused_by_the_recipe() {
    for name in [
        "link",
        "link.main",
        "link.main.topic",
        "link.subject.agent.local",
        "link.place.person",
        "link.subject.topic.local.more",
        "link.subject.topic.not a code",
        "link.subject.topic.",
    ] {
        let mut recipe = plain();
        recipe.choose_targets(&chosen(&[(5, name)]));
        assert!(recipe.validate().is_err(), "{name}");
    }
    // One title has one main entry.
    let mut recipe = plain();
    recipe.choose_targets(&chosen(&[(3, "link.main.person"), (4, "link.main.family")]));
    assert!(recipe.validate().is_err());
}

#[test]
fn a_link_that_says_more_is_kept_and_leaves_no_column_behind_when_replaced() {
    let with_roles = parse(&document(
        3,
        ["preserve", "Work.title", "link", "ignore", "link", "link"],
        &json!([
            {"role": "contribution", "member": 1, "heading": 3, "kind": "person",
             "relator": {"member": 1, "column": 6}},
            {"role": "subject", "member": 1, "heading": 5, "kind": "topic",
             "thesaurus": "local"},
        ]),
    ));
    let mut recipe = with_roles.clone();
    let same = shown(&recipe);
    assert_eq!(same.get(&3).unwrap(), "link");
    recipe.choose_targets(&same);
    assert_eq!(recipe, with_roles);

    // The page sends every column, the one the old link read included.
    let mut choices = same;
    choices.insert(3, "link.main.person".to_owned());
    recipe.choose_targets(&choices);
    recipe.validate().unwrap();
    assert_eq!(recipe.shown_target(3), "link.main.person");
    assert_eq!(recipe.shown_target(5), "link.subject.topic.local");
    assert_eq!(recipe.shown_target(6), "pending");
    assert_eq!(recipe.status(), Status::Draft);
}
