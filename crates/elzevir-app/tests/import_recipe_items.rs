// SPDX-License-Identifier: GPL-3.0-or-later
//! Import recipe version 2: where the columns of Items go (ADR 0018).

use elzevir_app::import::recipe::{
    Column, Decision, Engine, ForeignKey, Format, ItemMapping, ItemProblem, Mapping,
    MappingProblem, Member, Reader, Recipe, RecipeError, Source, Status, item_targets,
};

const TITLES: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const COPIES: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn columns(headers: &[&str]) -> Vec<Column> {
    headers
        .iter()
        .enumerate()
        .map(|(index, header)| Column {
            position: index + 1,
            header: (*header).into(),
            null: Vec::new(),
            separator: None,
            trim: false,
            clean: None,
        })
        .collect()
}

fn decisions(targets: &[&str]) -> Vec<Decision> {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| Decision {
            position: index + 1,
            target: (*target).into(),
        })
        .collect()
}

/// Titles with their copies in a second member that points to the title key.
fn with_item_member() -> Recipe {
    Recipe {
        recipe: Format::ElzevirImport,
        version: 2,
        engine: Engine::current(),
        source: Source {
            members: vec![
                Member {
                    sha256: TITLES.into(),
                    reader: Reader::Csv,
                    columns: columns(&["Código", "Título"]),
                    primary_key: Some(vec![1]),
                    foreign_keys: None,
                },
                Member {
                    sha256: COPIES.into(),
                    reader: Reader::Csv,
                    columns: columns(&["Tombo", "Obra", "Código de barras", "Notas"]),
                    primary_key: Some(vec![1]),
                    foreign_keys: Some(vec![ForeignKey {
                        columns: vec![2],
                        member: 1,
                        key: vec![1],
                        orphans: None,
                        chosen: None,
                    }]),
                },
            ],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: decisions(&["preserve", "Work.title"]),
            items: Some(ItemMapping {
                member: 2,
                columns: decisions(&[
                    "Item.catalog.inventory_number",
                    "ignore",
                    "Item.catalog.barcode",
                    "preserve",
                ]),
            }),
            links: None,
            patrons: None,
        },
    }
}

/// One copy per title, on the subject's own row.
fn on_subject() -> Recipe {
    let mut recipe = with_item_member();
    recipe.source.members = vec![Member {
        sha256: TITLES.into(),
        reader: Reader::Csv,
        columns: columns(&["Código", "Título", "Código de barras"]),
        primary_key: Some(vec![1]),
        foreign_keys: None,
    }];
    recipe.mapping = Mapping {
        fixed: std::collections::BTreeMap::default(),
        leave_out: Vec::new(),
        untitled: None,
        subject: 1,
        columns: decisions(&["preserve", "Work.title", "Item.catalog.barcode"]),
        items: None,
        links: None,
        patrons: None,
    };
    recipe
}

fn refusal(recipe: &Recipe) -> Option<RecipeError> {
    recipe.validate().err()
}

#[test]
fn both_forms_round_trip_in_canonical_form() {
    for recipe in [with_item_member(), on_subject()] {
        recipe.validate().unwrap();
        assert_eq!(recipe.status(), Status::Complete);
        assert!(recipe.has_items());
        let bytes = recipe.canonical().unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.contains("\"version\": 2,"));
        assert_eq!(
            text.contains("\"items\""),
            recipe.mapping.items.is_some(),
            "items written only when an item member is named"
        );
        let reparsed = Recipe::parse(&bytes).unwrap();
        assert_eq!(reparsed, recipe);
        assert_eq!(reparsed.canonical().unwrap(), bytes);
    }
}

#[test]
fn item_targets_are_the_ten_sheet_fields() {
    let targets = item_targets();
    assert_eq!(targets.len(), 10);
    assert!(targets.iter().all(|t| t.starts_with("Item.catalog.")));
    for target in &targets {
        let mut recipe = on_subject();
        recipe.mapping.columns[2].target.clone_from(target);
        recipe.validate().unwrap();
    }
}

#[test]
fn versions_follow_whether_items_are_mapped() {
    let mut recipe = on_subject();
    recipe.version = 1;
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Mapping(MappingProblem::Target { position: 3 }))
    );

    let mut recipe = with_item_member();
    recipe.version = 1;
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Items(ItemProblem::NeedsVersionTwo))
    );

    let mut recipe = on_subject();
    recipe.mapping.columns[2].target = "preserve".into();
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Items(ItemProblem::NoItems))
    );
    recipe.version = 1;
    recipe.validate().unwrap();
    assert!(!recipe.has_items());
}

#[test]
fn items_are_mapped_in_one_place() {
    let mut recipe = with_item_member();
    recipe.mapping.columns[0].target = "Item.catalog.call_number".into();
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Items(ItemProblem::Both))
    );

    let mut recipe = on_subject();
    recipe.mapping.columns[0].target = "Item.catalog.barcode".into();
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Mapping(MappingProblem::RepeatedTarget {
            position: 3
        }))
    );
}

#[test]
fn the_item_member_is_another_member_keyed_to_the_subject() {
    for member in [0, 1, 3] {
        let mut recipe = with_item_member();
        recipe.mapping.items.as_mut().unwrap().member = member;
        assert_eq!(
            refusal(&recipe),
            Some(RecipeError::Items(ItemProblem::Member)),
            "{member}"
        );
    }

    let mut recipe = with_item_member();
    recipe.source.members[1].primary_key = None;
    assert_eq!(refusal(&recipe), Some(RecipeError::Items(ItemProblem::Key)));

    let mut recipe = with_item_member();
    recipe.source.members[1].foreign_keys = None;
    assert_eq!(refusal(&recipe), Some(RecipeError::Items(ItemProblem::Key)));

    let mut recipe = with_item_member();
    recipe.source.members[0].primary_key = None;
    assert_eq!(refusal(&recipe), Some(RecipeError::Items(ItemProblem::Key)));

    // The reference must name the subject's primary key, not another column.
    let mut recipe = with_item_member();
    recipe.source.members[1].foreign_keys.as_mut().unwrap()[0].key = vec![2];
    assert_eq!(refusal(&recipe), Some(RecipeError::Items(ItemProblem::Key)));

    let mut recipe = with_item_member();
    let second = ForeignKey {
        columns: vec![4],
        member: 1,
        key: vec![1],
        orphans: None,
        chosen: None,
    };
    recipe.source.members[1]
        .foreign_keys
        .as_mut()
        .unwrap()
        .push(second);
    assert_eq!(refusal(&recipe), Some(RecipeError::Items(ItemProblem::Key)));
}

#[test]
fn item_decisions_cover_the_member_with_item_targets() {
    let mut recipe = with_item_member();
    recipe.mapping.items.as_mut().unwrap().columns.pop();
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Items(ItemProblem::Coverage))
    );

    for target in ["Work.title", "Hub.title", "nonsense"] {
        let mut recipe = with_item_member();
        recipe.mapping.items.as_mut().unwrap().columns[3].target = target.into();
        assert_eq!(
            refusal(&recipe),
            Some(RecipeError::Items(ItemProblem::Target { position: 4 })),
            "{target}"
        );
    }

    let mut recipe = with_item_member();
    recipe.mapping.items.as_mut().unwrap().columns[3].target = "Item.catalog.barcode".into();
    assert_eq!(
        refusal(&recipe),
        Some(RecipeError::Items(ItemProblem::RepeatedTarget {
            position: 4
        }))
    );
}

#[test]
fn a_pending_item_decision_keeps_a_draft() {
    let mut recipe = with_item_member();
    recipe.mapping.items.as_mut().unwrap().columns[3].target = "pending".into();
    recipe.validate().unwrap();
    assert_eq!(recipe.status(), Status::Draft);
}

#[test]
fn unknown_fields_in_items_are_refused() {
    let canonical = String::from_utf8(with_item_member().canonical().unwrap()).unwrap();
    let unknown = canonical.replacen("\"member\": 2,", "\"member\": 2,\n      \"secret\": 1,", 1);
    assert_ne!(unknown, canonical);
    let error = Recipe::parse(unknown.as_bytes()).unwrap_err();
    assert_eq!(error, RecipeError::Malformed);
}

#[test]
fn titles_are_written_with_their_items_wherever_they_are_described() {
    use elzevir_app::import::recipe::project::Projector;
    // Items on the subject come with their row; an item member's copies
    // come from the grouping index beside the batch.
    assert!(Projector::new(&with_item_member()).is_ok_and(|p| p.item_member().is_some()));
    assert!(Projector::new(&on_subject()).is_ok_and(|p| p.item_member().is_none()));
}
