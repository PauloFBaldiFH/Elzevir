// SPDX-License-Identifier: GPL-3.0-or-later
//! Fields of the publication, notes, values fixed for every copy, rows left
//! out and the tables Elzevir knows (spec `import-recipe.md`, "Fields of the
//! publication" to "Tables Elzevir knows"). Every row is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::convert::Infallible;

use elzevir_app::import::recipe::project::{ProjectedRow, Projector, Window};
use elzevir_app::import::recipe::ready::{self, CopiesAt, Known};
use elzevir_app::import::recipe::{Engine, NoTitle, Recipe, RecipeError, Status, rehearse};
use serde_json::{Value, json};

const HEADER: [&str; 10] = [
    "id", "titulo", "resto", "editora", "ano", "cdd", "cdu", "obs", "tombo", "baixa",
];

fn columns(headers: &[&str]) -> Value {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| json!({"position": index + 1, "header": header}))
        .collect()
}

fn document() -> Value {
    let targets = [
        "preserve",
        "Work.title",
        "Instance.catalog.subtitle",
        "Instance.catalog.publisher",
        "Instance.catalog.date",
        "Work.catalog.ddc",
        "Work.catalog.udc",
        "link",
        "Item.catalog.inventory_number",
        "preserve",
    ];
    let decisions: Value = targets
        .iter()
        .enumerate()
        .map(|(index, target)| json!({"position": index + 1, "target": target}))
        .collect();
    json!({
        "recipe": "elzevir-import",
        "version": 3,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": [
            {"sha256": "1".repeat(64), "reader": "columns-csv",
             "columns": columns(&HEADER), "primary_key": [1]}
        ]},
        "mapping": {
            "subject": 1,
            "columns": decisions,
            "fixed": {
                "Item.catalog.home_branch": "Central",
                "Item.catalog.holding_branch": "Central",
                "Item.catalog.policy": "Livro"
            },
            "leave_out": [10],
            "links": [{"role": "note", "member": 1, "heading": 8, "label": "Obs"}]
        }
    })
}

fn parse(document: &Value) -> Result<Recipe, RecipeError> {
    Recipe::parse(&serde_json::to_vec(document).unwrap())
}

fn rows(cells: &[[&str; 10]]) -> Vec<Result<Vec<String>, Infallible>> {
    std::iter::once(&HEADER)
        .chain(cells)
        .map(|row| Ok(row.iter().map(|cell| (*cell).to_owned()).collect()))
        .collect()
}

fn window(cells: &[[&str; 10]]) -> Window {
    let recipe = parse(&document()).unwrap();
    Projector::new(&recipe)
        .unwrap()
        .window(rows(cells), 0)
        .unwrap()
}

fn one(cells: [&str; 10]) -> ProjectedRow {
    window(&[cells]).rows.pop().unwrap()
}

#[test]
fn plain_columns_give_the_publication_the_subtitle_and_both_classifications() {
    let row = one([
        "1",
        "Iracema",
        "lenda do Ceará",
        "Garnier",
        "[1865?]",
        "869.3",
        "82-3",
        "",
        "",
        "",
    ]);
    let record = row.record;
    assert_eq!(record.work_title, "Iracema");
    assert_eq!(record.instance.title, "Iracema : lenda do Ceará");
    assert_eq!(record.instance.publisher.as_deref(), Some("Garnier"));
    assert_eq!(record.instance.date.as_deref(), Some("[1865?]"));
    assert_eq!(record.classification.as_deref(), Some("869.3"));
    assert_eq!(record.classification_scheme.as_deref(), Some("ddc"));
    let other = &record.work_description.statements;
    assert_eq!(other.len(), 1);
    assert!(
        serde_json::to_string(other)
            .unwrap()
            .contains("ClassificationUdc")
    );

    // With no Dewey number the other is the main one, and nothing is said twice.
    let row = one(["1", "Iracema", "", "", "", "", "82-3", "", "", ""]);
    assert_eq!(row.record.instance.title, "Iracema");
    assert_eq!(row.record.classification.as_deref(), Some("82-3"));
    assert_eq!(row.record.classification_scheme.as_deref(), Some("udc"));
    assert!(row.record.work_description.statements.is_empty());
}

/// B6 of the code audit: a title the cataloger supplied, in brackets, left its row out.
#[test]
fn a_title_in_brackets_is_text() {
    let row = one(["1", "[Cartas]", "", "", "", "", "", "", "", ""]);
    assert_eq!(row.record.work_title, "[Cartas]");
}

#[test]
fn a_note_keeps_its_punctuation_and_says_what_it_is() {
    let row = one([
        "1",
        "Iracema",
        "",
        "",
        "",
        "",
        "",
        "Doação de 1998.",
        "",
        "",
    ]);
    let [note] = row.record.instance.notes.as_slice() else {
        panic!("one note")
    };
    assert_eq!(note.text, "Obs: Doação de 1998.");
    // Without a word on who may read it, only staff do.
    assert_eq!(note.visibility, None);
}

#[test]
fn a_fixed_value_goes_to_each_copy_and_makes_none_by_itself() {
    let row = one(["1", "Iracema", "", "", "", "", "", "", "T-9", ""]);
    let [copy] = row.items.as_slice() else {
        panic!("one copy")
    };
    assert_eq!(copy.fields["inventory_number"], "T-9");
    assert_eq!(copy.fields["home_branch"], "Central");
    assert_eq!(copy.fields["policy"], "Livro");
    let row = one(["1", "Iracema", "", "", "", "", "", "", "", ""]);
    assert!(row.items.is_empty());
}

#[test]
fn a_row_with_a_value_in_a_leave_out_column_is_counted_and_not_written() {
    let cells = [
        ["1", "Iracema", "", "", "", "", "", "", "T-1", ""],
        // It could not be written: the title is missing. It is not asked for.
        ["2", "", "", "", "", "", "", "", "T-2", "2020-05-04"],
        ["3", "Senhora", "", "", "", "", "", "", "", ""],
    ];
    let page = window(&cells);
    assert_eq!(page.left_out, 1);
    assert_eq!(page.end, 3);
    let written: Vec<u64> = page.rows.iter().map(|row| row.row).collect();
    assert_eq!(written, [2, 4]);

    let recipe = parse(&document()).unwrap();
    let report = rehearse::rehearse(&recipe, |_| Ok::<_, Infallible>(rows(&cells))).unwrap();
    assert_eq!((report.valid, report.invalid, report.left_out), (2, 0, 1));
    assert_eq!(report.items.as_ref().unwrap().valid, 1);
    assert!(report.offerable());
}

/// Three rows without a usable title among two good ones, a wholly blank one
/// and one a `leave_out` column takes out.
fn with_untitled() -> [[&'static str; 10]; 7] {
    [
        ["1", "Iracema", "", "", "", "", "", "", "T-1", ""],
        ["2", " ", "", "", "", "", "", "", "T-2", ""],
        ["3", "<br /><b>Warning</b>", "", "", "", "", "", "", "", ""],
        ["", "", "", "", "", "", "", "", "", ""],
        ["5", "", "", "", "", "", "", "", "", "2020-05-04"],
        ["6", "", "", "", "", "", "", "", "", ""],
        ["7", "Senhora", "", "", "", "", "", "", "", ""],
    ]
}

fn leaving_untitled() -> Value {
    let mut document = document();
    let mapping = document.pointer_mut("/mapping").unwrap();
    let mapping = mapping.as_object_mut().unwrap();
    mapping.insert("untitled".to_owned(), json!("leave_out"));
    document
}

#[test]
fn rows_without_a_usable_title_stop_the_recipe_until_it_leaves_them_out() {
    let cells = with_untitled();
    let rehearsed = |document: &Value| {
        let recipe = parse(document).unwrap();
        rehearse::rehearse(&recipe, |_| Ok::<_, Infallible>(rows(&cells))).unwrap()
    };
    let report = rehearsed(&document());
    assert_eq!((report.valid, report.invalid, report.left_out), (2, 3, 1));
    let found = report.untitled.unwrap();
    assert_eq!((found.blank, found.refused, found.first), (2, 1, 3));
    assert_eq!(found.rows(), 3);
    assert!(!report.offerable());

    let report = rehearsed(&leaving_untitled());
    assert_eq!((report.valid, report.invalid, report.left_out), (2, 0, 4));
    assert_eq!(report.untitled, Some(found));
    assert_eq!(report.items.as_ref().unwrap().valid, 1);

    // The wholly blank row has no key either, which is another problem.
    let mut cells = cells.to_vec();
    cells.remove(3);
    let recipe = parse(&leaving_untitled()).unwrap();
    let report = rehearse::rehearse(&recipe, |_| Ok::<_, Infallible>(rows(&cells))).unwrap();
    assert!(report.offerable());
}

#[test]
fn a_page_lists_each_untitled_row_with_its_reason_and_writes_the_rest() {
    let recipe = parse(&leaving_untitled()).unwrap();
    let projector = Projector::new(&recipe).unwrap();
    let page = projector.window(rows(&with_untitled()), 0).unwrap();
    let written: Vec<u64> = page.rows.iter().map(|row| row.row).collect();
    assert_eq!(written, [2, 8]);
    assert_eq!((page.left_out, page.blank, page.end), (4, 1, 7));
    let listed: Vec<_> = page
        .untitled
        .iter()
        .map(|one| (one.row, one.reason))
        .collect();
    assert_eq!(
        listed,
        [
            (3, NoTitle::Blank),
            (4, NoTitle::Refused),
            (7, NoTitle::Blank)
        ]
    );
}

#[test]
fn another_refused_value_still_stops_a_recipe_that_leaves_untitled_rows_out() {
    let mut document = leaving_untitled();
    document["mapping"]["columns"][4]["target"] = json!("Instance.catalog.issn");
    let recipe = parse(&document).unwrap();
    let mut cells = with_untitled().to_vec();
    cells.remove(3);
    cells[0][4] = "not an ISSN";
    let report = rehearse::rehearse(&recipe, |_| Ok::<_, Infallible>(rows(&cells))).unwrap();
    assert_eq!((report.invalid, report.first_invalid), (1, Some(2)));
    assert!(!report.offerable());
}

#[test]
fn the_choice_about_untitled_rows_leaves_the_other_recipes_as_they_were() {
    let without = parse(&document()).unwrap();
    let text = String::from_utf8(without.canonical().unwrap()).unwrap();
    assert!(!text.contains("untitled"));
    let with = parse(&leaving_untitled()).unwrap();
    assert_ne!(
        with.recipe_sha256().unwrap(),
        without.recipe_sha256().unwrap()
    );
    assert_eq!(Recipe::parse(&with.canonical().unwrap()).unwrap(), with);
    let mut wrong = leaving_untitled();
    wrong["mapping"]["untitled"] = json!("write");
    assert!(parse(&wrong).is_err());
}

#[test]
fn fixed_values_and_left_out_columns_are_checked() {
    let changed = |path: &str, value: Value| {
        let mut document = document();
        *document.pointer_mut(path).unwrap() = value;
        parse(&document).is_err()
    };
    assert!(!changed("/mapping/leave_out", json!([5, 10])));
    // Not a column, out of order, repeated, the key and the title.
    for wrong in [
        json!([11]),
        json!([10, 5]),
        json!([10, 10]),
        json!([1]),
        json!([2]),
    ] {
        assert!(changed("/mapping/leave_out", wrong));
    }
    for wrong in [
        json!({"Item.catalog.home_branch": " "}),
        json!({"Item.catalog.barcode": "1"}),
        json!({"Work.title": "x"}),
    ] {
        assert!(changed("/mapping/fixed", wrong));
    }
    // A column already gives the field, and a recipe with no copy takes none.
    assert!(changed(
        "/mapping/columns/9/target",
        json!("Item.catalog.policy")
    ));
    assert!(changed("/mapping/columns/8/target", json!("preserve")));
    // A label goes with a note alone.
    assert!(changed("/mapping/links/0/role", json!("publisher")));
    assert!(changed("/mapping/links/0/label", json!("")));
}

/// Tables of Biblioteca Fácil with some of their columns and the keys their
/// backup declares.
fn known_tables() -> Value {
    json!([
        {"sha256": "1".repeat(64), "reader": "columns-csv", "primary_key": [1],
         "columns": columns(&["T06_NUMEDITORA", "T06_EDITORA", "T06_LOCALIZACAO"])},
        {"sha256": "2".repeat(64), "reader": "columns-csv", "primary_key": [1],
         "columns": columns(&["T09_NUMACERVO", "T09_TITULO", "T09_NUMEDITORA", "T09_EXCLUSAO",
                              "T09_BAIXA", "T09_PALAVRAS1", "T09_OBS1", "T09_TOMBO", "T09_ISBN"]),
         "foreign_keys": [{"columns": [3], "member": 1, "key": [1]}]},
        {"sha256": "3".repeat(64), "reader": "columns-csv", "primary_key": [1],
         "columns": columns(&["T05_NUMAUTOR", "T05_AUTOR"])}
    ])
}

fn draft() -> Recipe {
    let decisions: Value = (1..=9)
        .map(|position| json!({"position": position, "target": "pending"}))
        .collect();
    parse(&json!({
        "recipe": "elzevir-import",
        "version": 1,
        "engine": serde_json::to_value(Engine::current()).unwrap(),
        "source": {"members": known_tables()},
        "mapping": {"subject": 2, "columns": decisions}
    }))
    .unwrap()
}

#[test]
fn the_tables_of_biblioteca_facil_are_known_by_their_columns() {
    let recipe = draft();
    let headers: Vec<Vec<String>> = recipe
        .source
        .members
        .iter()
        .map(|member| member.columns.iter().map(|c| c.header.clone()).collect())
        .collect();
    let headers: Vec<&[String]> = headers.iter().map(Vec::as_slice).collect();
    assert_eq!(ready::known(&headers), Some((Known::BibliotecaFacil, 2)));
    assert_eq!(ready::known(&headers[..1]), None);
}

#[test]
fn the_ready_recipe_is_complete_and_leaves_out_what_the_set_does_not_have() {
    let mut recipe = draft();
    let copies = CopiesAt {
        branch: "Central".to_owned(),
        policy: "Livro".to_owned(),
    };
    ready::biblioteca_facil(&mut recipe, Some(&copies));
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    let written: Value = serde_json::from_slice(&recipe.canonical().unwrap()).unwrap();
    let mapping = &written["mapping"];
    assert_eq!(mapping["leave_out"], json!([4, 5]));
    assert_eq!(mapping["fixed"]["Item.catalog.home_branch"], "Central");
    assert_eq!(
        mapping["columns"][7]["target"],
        "Item.catalog.inventory_number"
    );
    assert_eq!(mapping["columns"][0]["target"], "preserve");
    // The table that joins titles and authors is not in the set.
    let roles: Vec<&str> = mapping["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|link| link["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["place", "publisher", "subject", "note"]);

    // Without a branch there is no copy, and its columns are kept.
    let mut recipe = draft();
    ready::biblioteca_facil(&mut recipe, None);
    recipe.validate().unwrap();
    assert!(!recipe.has_items());
    assert_eq!(recipe.mapping.columns[7].target, "preserve");
}

/// A set of titles alone, with no table beside it, no keyword and no remark.
#[test]
fn the_ready_recipe_without_a_link_is_still_a_recipe() {
    let mut recipe = draft();
    for member in &mut recipe.source.members {
        member.foreign_keys = None;
        for column in &mut member.columns {
            if column.header.starts_with("T09_PALAVRAS") || column.header.starts_with("T09_OBS") {
                column.header = format!("X{}", column.position);
            }
        }
    }
    let copies = CopiesAt {
        branch: "Central".to_owned(),
        policy: "Livro".to_owned(),
    };
    ready::biblioteca_facil(&mut recipe, Some(&copies));
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Complete);
    assert_eq!(recipe.mapping.links, None);
    assert!(recipe.has_items());
}
