// SPDX-License-Identifier: GPL-3.0-or-later
//! One copy for each number of a cell (spec `import-recipe.md`, "Values for
//! every copy and rows left out", point 4). Every value is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error"
)]

use std::convert::Infallible;

use elzevir_app::import::recipe::project::{
    ItemRowProblem, PAGE_ITEMS, ProjectedItem, ProjectionError, Projector, Window,
};
use elzevir_app::import::recipe::rehearse::{Rehearsal, rehearse};
use elzevir_app::import::recipe::{Engine, Recipe};
use serde_json::{Value, json};

const HEADER: [&str; 5] = ["id", "titulo", "tombo", "barras", "chamada"];

/// A table of titles; each separator is of `tombo` and of `barras`.
fn recipe(tombo: Option<&str>, barras: Option<&str>) -> Recipe {
    let column = |position: usize, separator: Option<&str>| {
        let mut column = json!({"position": position, "header": HEADER[position - 1],
            "trim": true});
        if let Some(separator) = separator {
            column["separator"] = Value::from(separator);
        }
        column
    };
    let document = json!({
        "recipe": "elzevir-import",
        "version": 2,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [{"sha256": "1".repeat(64), "reader": "columns-csv",
            "columns": [column(1, None), column(2, None), column(3, tombo),
                column(4, barras), column(5, None)],
            "primary_key": [1]}]},
        "mapping": {"subject": 1,
            "fixed": {"Item.catalog.home_branch": "Norte",
                "Item.catalog.holding_branch": "Norte", "Item.catalog.policy": "Normal"},
            "columns": [
                {"position": 1, "target": "preserve"},
                {"position": 2, "target": "Work.title"},
                {"position": 3, "target": "Item.catalog.inventory_number"},
                {"position": 4, "target": "Item.catalog.barcode"},
                {"position": 5, "target": "Item.catalog.call_number"}]}
    });
    Recipe::parse(&serde_json::to_vec(&document).unwrap()).unwrap()
}

fn rows(cells: &[[&str; 5]]) -> Vec<Result<Vec<String>, Infallible>> {
    std::iter::once(&HEADER)
        .chain(cells)
        .map(|row| Ok(row.iter().map(|cell| (*cell).to_owned()).collect()))
        .collect()
}

fn window(recipe: &Recipe, cells: &[[&str; 5]]) -> Result<Window, ProjectionError> {
    Projector::new(recipe).unwrap().window(rows(cells), 0)
}

fn rehearsed(recipe: &Recipe, cells: &[[&str; 5]]) -> Rehearsal {
    rehearse(recipe, |_| Ok::<_, Infallible>(rows(cells))).unwrap()
}

fn field<'a>(items: &'a [ProjectedItem], name: &str) -> Vec<Option<&'a str>> {
    let values = items.iter().map(|item| item.fields.get(name));
    values.map(|value| value.map(String::as_str)).collect()
}

#[test]
fn each_number_of_the_cell_is_a_copy_with_the_rest_of_the_row() {
    let recipe = recipe(Some("-"), None);
    let cells = [
        ["1", "Dom Casmurro", "-1511 - 1512 - 1511", "", "869 A"],
        ["2", "Iracema", "77", "", ""],
        ["3", "Sem numero", " - ", "", "869 C"],
        ["4", "Sem exemplar", "", "", ""],
    ];
    let page = window(&recipe, &cells).unwrap();
    let first = &page.rows[0];
    assert_eq!(
        field(&first.items, "inventory_number"),
        [Some("1511"), Some("1512")]
    );
    assert_eq!(field(&first.items, "call_number"), [Some("869 A"); 2]);
    assert_eq!(field(&first.items, "home_branch"), [Some("Norte"); 2]);
    assert_eq!(field(&first.items, "policy"), [Some("Normal"); 2]);
    // The first copy has the identity of its title, as an only copy has.
    assert_eq!(first.items[0].external_id, first.external_id);
    assert_eq!(
        first.items[1].external_id,
        r#"[["id","1"],["tombo","1512"]]"#
    );
    assert_eq!(field(&page.rows[1].items, "inventory_number"), [Some("77")]);
    assert_eq!(field(&page.rows[2].items, "inventory_number"), [None]);
    assert_eq!(field(&page.rows[2].items, "call_number"), [Some("869 C")]);
    assert!(page.rows[3].items.is_empty());

    let report = rehearsed(&recipe, &cells);
    let items = report.items.as_ref().unwrap();
    assert_eq!((items.valid, items.invalid, items.blank), (3, 0, 1));
    assert_eq!(items.copies, Some(4));
    assert!(report.offerable());
    let tombo = report.columns.iter().find(|one| one.position == 3).unwrap();
    assert_eq!((tombo.refused, tombo.several), (None, None));
}

/// The screen proposes no `trim`, and the last number of a cell has no space
/// after it: `18819 - 18819` is one copy.
#[test]
fn the_spaces_around_a_number_are_not_part_of_it() {
    let mut recipe = recipe(Some("-"), None);
    for column in &mut recipe.source.members[0].columns {
        column.trim = false;
    }
    let cells = [["1", "Dom Casmurro", "-1511 - 18819 - 18819", "", ""]];
    let page = window(&recipe, &cells).unwrap();
    let items = &page.rows[0].items;
    assert_eq!(
        field(items, "inventory_number"),
        [Some("1511"), Some("18819")]
    );
    assert_eq!(items[1].external_id, r#"[["id","1"],["tombo","18819"]]"#);
    assert_eq!(rehearsed(&recipe, &cells).items.unwrap().copies, Some(2));
}

#[test]
fn without_a_separator_the_cell_is_one_copy_and_nothing_else_is_counted() {
    let recipe = recipe(None, None);
    let cells = [["1", "Dom Casmurro", "1511 - 1512", "", ""]];
    let page = window(&recipe, &cells).unwrap();
    assert_eq!(
        field(&page.rows[0].items, "inventory_number"),
        [Some("1511 - 1512")]
    );
    assert_eq!(rehearsed(&recipe, &cells).items.unwrap().copies, None);
}

#[test]
fn the_barcode_numbers_the_copies_when_both_have_a_separator() {
    let recipe = recipe(Some("-"), Some("/"));
    let good = [["1", "Dom Casmurro", "1511", "0001/0002", ""]];
    let page = window(&recipe, &good).unwrap();
    assert_eq!(
        field(&page.rows[0].items, "barcode"),
        [Some("0001"), Some("0002")]
    );
    assert_eq!(
        field(&page.rows[0].items, "inventory_number"),
        [Some("1511"); 2]
    );

    // Nothing says which inventory number goes with which barcode.
    let bad = [["1", "Dom Casmurro", "1511-1512", "0001/0002", ""]];
    assert_eq!(
        window(&recipe, &bad).unwrap_err(),
        ProjectionError::Item {
            row: 2,
            problem: ItemRowProblem::Invalid
        }
    );
    let report = rehearsed(&recipe, &bad);
    let items = report.items.as_ref().unwrap();
    assert_eq!((items.invalid, items.first_invalid), (1, Some(2)));
    assert!(!report.offerable());
}

#[test]
fn a_page_ends_before_the_title_that_would_pass_its_copies() {
    let recipe = recipe(Some("-"), None);
    let numbers = |from: usize, count: usize| {
        let numbers: Vec<String> = (from..from + count).map(|one| one.to_string()).collect();
        numbers.join("-")
    };
    let most = numbers(1, PAGE_ITEMS - 1);
    let two = numbers(100_000, 2);
    let many = numbers(200_000, PAGE_ITEMS + 1);
    let cells = [
        ["1", "Muitos", most.as_str(), "", ""],
        ["2", "Dois", two.as_str(), "", ""],
        ["3", "Demais", many.as_str(), "", ""],
    ];
    let page = window(&recipe, &cells).unwrap();
    assert_eq!((page.end, page.rows.len()), (1, 1));
    let rest = Projector::new(&recipe)
        .unwrap()
        .window(rows(&cells), page.end)
        .unwrap();
    assert_eq!((rest.end, rest.rows[0].items.len()), (3, 2));
    assert!(rest.rows[1].too_many_items && rest.rows[1].items.is_empty());
}
