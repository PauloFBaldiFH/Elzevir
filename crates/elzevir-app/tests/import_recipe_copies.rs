// SPDX-License-Identifier: GPL-3.0-or-later
//! The branch and the policy a person chooses for every copy (spec
//! `import-recipe.md`, "Values for every copy and rows left out", point 1).
//! Every name is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::import::recipe::copies::CopyChoices;
use elzevir_app::import::recipe::ready::CopiesAt;
use elzevir_app::import::recipe::{Engine, Recipe};
use serde_json::{Value, json};

/// A table of titles whose third column has this destination.
fn recipe(third: &str, fixed: &Value) -> Recipe {
    let mut mapping = json!({"subject": 1, "columns": [
        {"position": 1, "target": "preserve"},
        {"position": 2, "target": "Work.title"},
        {"position": 3, "target": third},
        {"position": 4, "target": "ignore"}
    ]});
    if !fixed.is_null() {
        mapping
            .as_object_mut()
            .unwrap()
            .insert("fixed".to_owned(), fixed.clone());
    }
    let version = if third.starts_with("Item.") { 2 } else { 1 };
    let document = json!({
        "recipe": "elzevir-import",
        "version": version,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [{"sha256": "1".repeat(64), "reader": "columns-csv",
            "columns": [
                {"position": 1, "header": "id"}, {"position": 2, "header": "titulo"},
                {"position": 3, "header": "tombo"}, {"position": 4, "header": "unidade"}],
            "primary_key": [1]}]},
        "mapping": mapping
    });
    Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap()
}

const TOMBO: &str = "Item.catalog.inventory_number";

fn at(branch: &str, policy: &str) -> CopiesAt {
    CopiesAt {
        branch: branch.to_owned(),
        policy: policy.to_owned(),
    }
}

fn shown(branch: Option<&str>, policy: Option<&str>) -> CopyChoices {
    CopyChoices {
        branch: branch.map(str::to_owned),
        policy: policy.map(str::to_owned),
    }
}

#[test]
fn a_recipe_without_copies_has_nothing_to_choose() {
    let mut plain = recipe("ignore", &Value::Null);
    assert_eq!(plain.copy_choices(), None);
    assert!(!plain.copies_lack_place());
    plain.choose_copies(&at("Norte", "Normal"));
    assert_eq!(plain, recipe("ignore", &Value::Null));
}

#[test]
fn the_choice_is_the_value_written_by_hand() {
    let mut chosen = recipe(TOMBO, &Value::Null);
    assert_eq!(chosen.copy_choices(), Some(shown(Some(""), Some(""))));
    assert!(chosen.copies_lack_place());

    chosen.choose_copies(&at("Norte", ""));
    assert!(chosen.copies_lack_place(), "a policy is still missing");
    chosen.choose_copies(&at("Norte", "Normal"));
    chosen.validate().unwrap();
    assert!(!chosen.copies_lack_place());
    assert_eq!(
        chosen.copy_choices(),
        Some(shown(Some("Norte"), Some("Normal")))
    );
    let by_hand = recipe(
        TOMBO,
        &json!({"Item.catalog.holding_branch": "Norte",
            "Item.catalog.home_branch": "Norte", "Item.catalog.policy": "Normal"}),
    );
    assert_eq!(chosen, by_hand);

    chosen.choose_copies(&at("", ""));
    assert_eq!(chosen, recipe(TOMBO, &Value::Null));
}

#[test]
fn what_is_shown_changes_nothing_when_sent_back() {
    let by_hand = recipe(
        TOMBO,
        &json!({"Item.catalog.holding_branch": "Sul", "Item.catalog.home_branch": "Norte",
            "Item.catalog.location": "Estante", "Item.catalog.policy": "Normal"}),
    );
    let mut again = by_hand.clone();
    again.choose_copies(&at("Norte", "Normal"));
    assert_eq!(again, by_hand);

    // Another branch goes to both, and the location is not touched.
    again.choose_copies(&at("Leste", "Normal"));
    again.validate().unwrap();
    let fixed = &again.mapping.fixed;
    assert_eq!(fixed.get("Item.catalog.home_branch").unwrap(), "Leste");
    assert_eq!(fixed.get("Item.catalog.holding_branch").unwrap(), "Leste");
    assert_eq!(fixed.get("Item.catalog.location").unwrap(), "Estante");
}

#[test]
fn a_column_takes_the_place_of_the_single_value() {
    let mut placed = recipe(TOMBO, &Value::Null);
    placed.choose_copies(&at("Norte", "Normal"));
    let column = |target: &str| BTreeMap::from([(4, target.to_owned())]);

    placed.choose_targets(&column("Item.catalog.policy"));
    assert!(placed.validate().is_err(), "two sources for one field");
    placed.choose_copies(&at("Norte", "Normal"));
    placed.validate().unwrap();
    assert_eq!(placed.copy_choices(), Some(shown(Some("Norte"), None)));

    // With the home branch in a column, the list fills the holding one.
    placed.choose_targets(&column("Item.catalog.home_branch"));
    placed.choose_copies(&at("Sul", "Normal"));
    placed.validate().unwrap();
    let fixed: BTreeMap<&str, &str> = placed
        .mapping
        .fixed
        .iter()
        .map(|(target, name)| (target.as_str(), name.as_str()))
        .collect();
    assert_eq!(
        fixed,
        BTreeMap::from([
            ("Item.catalog.holding_branch", "Sul"),
            ("Item.catalog.policy", "Normal")
        ])
    );

    // Taking the copies away takes their values with them.
    placed.choose_targets(&BTreeMap::from([
        (3, "ignore".to_owned()),
        (4, "ignore".to_owned()),
    ]));
    placed.choose_copies(&at("Sul", "Normal"));
    assert_eq!(placed, recipe("ignore", &Value::Null));
}
