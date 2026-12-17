// SPDX-License-Identifier: GPL-3.0-or-later
//! Earlier plans become recipe version 1 drafts without losing a decision.

use elzevir_app::import::recipe::convert::{
    Reason, Staged, Unconverted, from_field_plan, from_sheet_profile,
};
use elzevir_app::import::recipe::{Reader, Recipe, RecipeError, Status};
use elzevir_app::import::sheet::{Column, Profile};

const DIGEST: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

fn header() -> Vec<String> {
    ["Título", "ISBN", "Código de barras", "Notas"]
        .map(str::to_owned)
        .to_vec()
}

fn staged(header: &[String]) -> Staged<'_> {
    Staged {
        sha256: DIGEST,
        reader: Reader::Semicolon,
        header,
    }
}

fn targets(recipe: &Recipe) -> Vec<&str> {
    recipe
        .mapping
        .columns
        .iter()
        .map(|d| d.target.as_str())
        .collect()
}

#[test]
fn field_plan_targets_carry_over_one_for_one() {
    let header = header();
    let plan = ["Work.title", "Instance.catalog.issn", "pending", "preserve"].map(str::to_owned);
    let conversion = from_field_plan(&plan, &staged(&header)).unwrap();
    assert!(conversion.unconverted.is_empty());
    assert!(!conversion.subject_assumed);
    let recipe = conversion.recipe;
    assert_eq!(targets(&recipe), plan);
    assert_eq!(recipe.status(), Status::Draft);
    let member = &recipe.source.members[0];
    assert_eq!(member.sha256, DIGEST);
    assert_eq!(member.reader, Reader::Semicolon);
    assert_eq!(member.columns[2].header, "Código de barras");
    let bytes = recipe.canonical().unwrap();
    assert_eq!(Recipe::parse(&bytes).unwrap(), recipe);

    assert_eq!(
        from_field_plan(&plan[..3], &staged(&header)).unwrap_err(),
        RecipeError::Header { member: 1 }
    );
}

fn profile(targets: [&str; 4]) -> Profile {
    Profile {
        version: 1,
        columns: header()
            .into_iter()
            .zip(targets)
            .enumerate()
            .map(|(index, (header, target))| Column {
                position: index + 1,
                header,
                target: target.to_owned(),
                trim: index == 1,
            })
            .collect(),
    }
}

#[test]
fn sheet_profile_moves_trim_and_keeps_item_targets() {
    let header = header();
    let profile = profile([
        "Work.title",
        "Instance.catalog.isbn",
        "Item.catalog.barcode",
        "ignore",
    ]);
    let conversion = from_sheet_profile(&profile, &staged(&header)).unwrap();
    let recipe = &conversion.recipe;
    assert_eq!(
        targets(recipe),
        [
            "Work.title",
            "Instance.catalog.isbn",
            "Item.catalog.barcode",
            "ignore"
        ]
    );
    assert!(conversion.unconverted.is_empty());
    assert_eq!(recipe.version, 2);
    assert!(recipe.has_items());
    let columns = &recipe.source.members[0].columns;
    assert!(columns[1].trim);
    assert!(!columns[0].trim);
    assert_eq!(recipe.status(), Status::Complete);
    let bytes = recipe.canonical().unwrap();
    assert_eq!(&Recipe::parse(&bytes).unwrap(), recipe);
}

#[test]
fn sheet_profile_hub_targets_are_listed() {
    let header = header();
    let profile = profile(["Work.title", "Hub.title", "ignore", "ignore"]);
    let conversion = from_sheet_profile(&profile, &staged(&header)).unwrap();
    assert_eq!(conversion.recipe.version, 1);
    assert_eq!(
        conversion.unconverted,
        [Unconverted {
            position: 2,
            target: "Hub.title".into(),
            reason: Reason::OutsideVersionOne,
        }]
    );
}

#[test]
fn complete_sheet_profile_gives_a_complete_recipe() {
    let header = header();
    let profile = profile(["Work.title", "Instance.catalog.isbn", "ignore", "ignore"]);
    let conversion = from_sheet_profile(&profile, &staged(&header)).unwrap();
    assert!(conversion.unconverted.is_empty());
    assert_eq!(conversion.recipe.status(), Status::Complete);
}

#[test]
fn repeated_targets_become_pending_and_are_listed() {
    let header = header();
    let profile = profile(["Work.title", "Work.title", "ignore", "ignore"]);
    let conversion = from_sheet_profile(&profile, &staged(&header)).unwrap();
    assert_eq!(
        targets(&conversion.recipe),
        ["Work.title", "pending", "ignore", "ignore"]
    );
    assert_eq!(conversion.unconverted[0].reason, Reason::Repeated);
}

#[test]
fn sheet_profile_for_another_header_is_refused() {
    let mut header = header();
    let profile = profile(["Work.title", "ignore", "ignore", "ignore"]);
    header[3] = "Observações".into();
    assert_eq!(
        from_sheet_profile(&profile, &staged(&header)).unwrap_err(),
        RecipeError::Header { member: 1 }
    );
    header.pop();
    assert_eq!(
        from_sheet_profile(&profile, &staged(&header)).unwrap_err(),
        RecipeError::Header { member: 1 }
    );
}
