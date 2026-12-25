// SPDX-License-Identifier: GPL-3.0-or-later
//! The rules of a column model (docs/specs/acquisitions/order-sheets.md, items 3 and 7).

use std::collections::BTreeSet;

use super::*;

fn column(column: SheetColumn, heading: Option<&str>) -> ModelColumn {
    ModelColumn {
        column,
        heading: heading.map(str::to_owned),
    }
}

fn model(columns: Vec<ModelColumn>) -> SheetModel {
    SheetModel {
        name: "  Setor de compras ".to_owned(),
        format: SheetFormat::Xlsx,
        columns,
    }
}

#[test]
fn every_column_has_a_name_of_its_own_and_is_found_by_it() {
    let names: BTreeSet<_> = SheetColumn::ALL.iter().map(|c| c.as_str()).collect();
    assert_eq!(names.len(), SheetColumn::ALL.len());
    for column in SheetColumn::ALL {
        assert_eq!(SheetColumn::from_name(column.as_str()), Some(*column));
        let kept = serde_json::to_string(column).unwrap();
        assert_eq!(kept, format!("\"{}\"", column.as_str()));
    }
    assert_eq!(SheetColumn::from_name("sort1"), None);
    for format in SheetFormat::ALL {
        assert_eq!(SheetFormat::from_name(format.as_str()), Some(format));
    }
}

#[test]
fn the_standard_columns_are_a_model_that_brings_a_line_back() {
    let columns = SheetColumn::STANDARD
        .iter()
        .map(|c| column(*c, None))
        .collect();
    let checked = model(columns).checked().unwrap();
    assert_eq!(checked.name, "Setor de compras");
    for needed in [
        SheetColumn::Line,
        SheetColumn::Quantity,
        SheetColumn::ListPrice,
        SheetColumn::Currency,
        SheetColumn::Discount,
        SheetColumn::TaxRate,
        SheetColumn::Replacement,
        SheetColumn::Unit,
        SheetColumn::Fund,
        SheetColumn::Uncertain,
        SheetColumn::Expected,
        SheetColumn::Note,
        SheetColumn::VendorNote,
    ] {
        assert!(SheetColumn::STANDARD.contains(&needed), "{needed:?}");
    }
}

#[test]
fn a_model_that_does_not_fit_is_refused_with_its_column() {
    assert_eq!(model(vec![]).checked(), Err(SheetModelRefusal::NoColumns));
    let nameless = SheetModel {
        name: " ".to_owned(),
        ..model(vec![column(SheetColumn::Line, None)])
    };
    assert_eq!(nameless.checked(), Err(SheetModelRefusal::BadName));
    let twice = model(vec![
        column(SheetColumn::Title, None),
        column(SheetColumn::Title, Some("Obra")),
    ]);
    assert_eq!(
        twice.checked(),
        Err(SheetModelRefusal::RepeatedColumn(SheetColumn::Title))
    );
    let long = "x".repeat(MAX_SHEET_NAME + 1);
    for heading in [long.as_str(), "a\nb"] {
        let refused = model(vec![column(SheetColumn::Isbn, Some(heading))]).checked();
        assert_eq!(
            refused,
            Err(SheetModelRefusal::BadHeading(SheetColumn::Isbn))
        );
    }
    let blank = model(vec![column(SheetColumn::Isbn, Some("  "))]);
    assert_eq!(blank.checked().unwrap().columns[0].heading, None);
}

#[test]
fn two_columns_never_share_a_heading() {
    let english = |column: SheetColumn| column.as_str().to_owned();
    let portuguese = |column: SheetColumn| format!("pt {}", column.as_str());
    let own = model(vec![
        column(SheetColumn::Title, None),
        column(SheetColumn::Author, Some("PT Title")),
    ]);
    assert_eq!(own.repeated_heading(english), None);
    assert_eq!(own.repeated_heading(portuguese), Some(SheetColumn::Author));
    assert_eq!(own.headings(english), ["title", "PT Title"]);
}
