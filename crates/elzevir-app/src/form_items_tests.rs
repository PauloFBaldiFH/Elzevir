// SPDX-License-Identifier: GPL-3.0-or-later

use std::convert::Infallible;

use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::form_template::{Demand, TemplateSection};

use super::*;
use crate::catalog::ItemStatus;
use crate::items::ReplacementPrice;

fn requiring(properties: &[&str]) -> FormTemplate {
    let field = |property: &&str| TemplateField {
        demand: Demand::Required,
        ..TemplateField::new(FieldName::new(EntityKind::Item, property).unwrap())
    };
    FormTemplate {
        sections: vec![TemplateSection {
            name: "Exemplar".to_owned(),
            folded: false,
            fields: properties.iter().map(field).collect(),
        }],
        ..FormTemplate::default()
    }
}

fn fields(barcode: Option<&str>, call_number: Option<&str>) -> ItemFields {
    ItemFields {
        barcode: barcode.map(str::to_owned),
        inventory_number: None,
        home_branch: BranchId(1),
        holding_branch: BranchId(1),
        policy: PolicyId(1),
        call_number: call_number.map(str::to_owned),
        location: None,
        collection: None,
        copy_number: None,
        price: None,
    }
}

fn sent(id: Option<i64>, fields: ItemFields) -> ItemRow {
    ItemRow {
        id: id.map(ItemId),
        fields,
        replacement_price: ReplacementPrice::default(),
    }
}

fn stored(id: i64, fields: ItemFields) -> GridItem {
    GridItem {
        id: ItemId(id),
        fields,
        replacement_price: None,
        status: ItemStatus::default(),
        courses: Vec::new(),
        taken: Vec::new(),
    }
}

fn told(
    template: &FormTemplate,
    rows: &[ItemRow],
    stored: &[GridItem],
    numbered: bool,
    statements: &[Statement],
) -> Vec<(usize, &'static str, bool)> {
    let read = |_| Ok::<_, Infallible>(statements.to_vec());
    let Ok(cells) = empty_cells(template, rows, stored, numbered, read);
    cells
        .into_iter()
        .map(|cell| (cell.row, cell.column, cell.had))
        .collect()
}

#[test]
fn a_new_copy_lacks_what_the_grid_can_give_it_and_nothing_else() {
    // A note is of the form of the copy, and every copy has a branch.
    let template = requiring(&["identifiedBy", "shelfMark", "sublocation", "note", "heldBy"]);
    let rows = [
        sent(None, fields(Some("1"), Some("869.3"))),
        sent(None, fields(None, None)),
    ];
    let empty = [
        (0, "location", false),
        (1, "barcode", false),
        (1, "call_number", false),
        (1, "location", false),
    ];
    assert_eq!(told(&template, &rows, &[], false, &[]), empty);
    // The save gives the barcode itself.
    let numbered = told(&template, &rows[1..], &[], true, &[]);
    assert_eq!(
        numbered,
        [(0, "call_number", false), (0, "location", false)]
    );
}

#[test]
fn a_stored_copy_is_refused_only_what_it_loses() {
    let template = requiring(&["identifiedBy", "shelfMark"]);
    let before = [
        stored(1, fields(Some("1"), None)),
        stored(2, fields(Some("2"), Some("869.3"))),
    ];
    let rows = [
        sent(Some(1), fields(None, None)),
        sent(Some(2), fields(Some("2"), None)),
        sent(Some(9), fields(None, None)),
    ];
    let lost = [(0, "barcode", true), (1, "call_number", true)];
    assert_eq!(told(&template, &rows, &before, false, &[]), lost);
    // A number in the form of the copy is a number too.
    let number = Statement {
        property: "identifiedBy".to_owned(),
        value: Value::Literal {
            text: "N-7".to_owned(),
            language: None,
        },
    };
    let lost = [(1, "call_number", true)];
    assert_eq!(told(&template, &rows, &before, false, &[number]), lost);
}

#[test]
fn a_template_without_a_field_of_copies_says_nothing_of_them() {
    assert!(speaks_of_copies(&requiring(&["note"])));
    assert!(!speaks_of_copies(&requiring(&[])));
    assert_eq!(property_of("replacement_price"), None);
}
