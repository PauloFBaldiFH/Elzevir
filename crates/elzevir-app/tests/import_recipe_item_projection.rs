// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows of a version 2 recipe become Items ready to write, before any
//! catalog read (spec `import-recipe.md`, Writing items, point 2).
use elzevir_app::import::recipe::{
    Column, Decision, Engine, ForeignKey, Format, ItemMapping, Mapping, Member, Reader, Recipe,
    Source, VERSION_ITEMS,
    project::{ItemRowProblem, ProjectionError, Projector},
};

const TITLES: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const COPIES: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn cells(line: &str) -> Vec<String> {
    line.split(',').map(str::to_owned).collect()
}

fn member(digest: &str, header: &[&str], primary_key: Vec<usize>) -> Member {
    Member {
        sha256: digest.to_owned(),
        reader: Reader::Csv,
        columns: header
            .iter()
            .enumerate()
            .map(|(index, text)| Column {
                position: index + 1,
                header: (*text).to_owned(),
                null: Vec::new(),
                separator: None,
                trim: true,
                clean: None,
            })
            .collect(),
        primary_key: Some(primary_key),
        foreign_keys: None,
    }
}

fn decisions(targets: &[&str]) -> Vec<Decision> {
    targets
        .iter()
        .enumerate()
        .map(|(index, target)| Decision {
            position: index + 1,
            target: (*target).to_owned(),
        })
        .collect()
}

fn recipe(members: Vec<Member>, subject: &[&str], items: Option<&[&str]>) -> Recipe {
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION_ITEMS,
        engine: Engine::current(),
        source: Source { members },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: decisions(subject),
            items: items.map(|targets| ItemMapping {
                member: 2,
                columns: decisions(targets),
            }),
            links: None,
            patrons: None,
        },
    }
}

/// Titles keyed by `id` and `ano`, and copies whose `obra` and `edicao`
/// point to that key in the other order of their columns.
fn with_copies() -> Recipe {
    let titles = member(TITLES, &["id", "titulo", "ano"], vec![1, 3]);
    let mut copies = member(
        COPIES,
        &["tombo", "edicao", "obra", "barcode", "preco", "notas"],
        vec![1],
    );
    copies.foreign_keys = Some(vec![ForeignKey {
        columns: vec![3, 2],
        member: 1,
        key: vec![1, 3],
        orphans: None,
        chosen: None,
    }]);
    recipe(
        vec![titles, copies],
        &["ignore", "Work.title", "preserve"],
        Some(&[
            "Item.catalog.inventory_number",
            "ignore",
            "ignore",
            "Item.catalog.barcode",
            "Item.catalog.price",
            "preserve",
        ]),
    )
}

/// Titles that each carry one copy in their own row.
fn on_subject() -> Recipe {
    let titles = member(
        TITLES,
        &["id", "titulo", "barcode", "biblioteca", "notas"],
        vec![1],
    );
    recipe(
        vec![titles],
        &[
            "ignore",
            "Work.title",
            "Item.catalog.barcode",
            "Item.catalog.home_branch",
            "preserve",
        ],
        None,
    )
}

#[test]
fn items_on_the_subject_or_in_a_member_of_their_own_are_both_written() {
    let recipe = on_subject();
    let projector = Projector::new(&recipe).ok();
    assert!(projector.is_some_and(|p| p.item_member().is_none()));
    let separate = with_copies();
    let projector = Projector::new(&separate).ok();
    assert!(projector.is_some_and(|p| p.item_member().is_some()));
}

#[test]
fn a_subject_row_carries_its_copy_under_the_title_identity() {
    let recipe = on_subject();
    let Ok(projector) = Projector::new(&recipe) else {
        panic!("the recipe compiles");
    };
    // Item targets are read as Items, never as description targets.
    assert_eq!(projector.targets(), ["Work.title"]);
    assert_eq!(projector.item_fields(), ["barcode", "home_branch"]);
    let Ok(Some(row)) = projector.project(2, &cells("7,Iracema, 0001 ,Central,doação")) else {
        panic!("the row projects");
    };
    assert_eq!(row.preserved, [["notas".to_owned(), "doação".to_owned()]]);
    let [item] = &row.items[..] else {
        panic!("the row has one copy");
    };
    let item = item.clone();
    assert_eq!(item.row, 2);
    assert_eq!(item.external_id, row.external_id);
    assert_eq!(item.external_id, r#"[["id","7"]]"#);
    // The library's words are kept for the write preview to resolve.
    assert_eq!(
        item.fields.into_iter().collect::<Vec<_>>(),
        [
            ("barcode", "0001".to_owned()),
            ("home_branch", "Central".to_owned())
        ]
    );
}

#[test]
fn a_subject_row_without_item_cells_has_no_copy() {
    let recipe = on_subject();
    let Ok(projector) = Projector::new(&recipe) else {
        panic!("the recipe compiles");
    };
    let Ok(Some(row)) = projector.project(3, &cells("8,Ubirajara,,  ,")) else {
        panic!("the row projects");
    };
    assert_eq!(row.items, []);
}

#[test]
fn item_member_rows_point_to_their_title() {
    let recipe = with_copies();
    let Ok(projector) = Projector::new(&recipe) else {
        panic!("the recipe compiles");
    };
    let Some(items) = projector.item_member() else {
        panic!("the recipe has an item member");
    };
    assert_eq!(items.number(), 2);
    assert_eq!(
        projector.item_fields(),
        ["inventory_number", "barcode", "price"]
    );
    assert_eq!(items.preserved_headers(), ["notas"]);
    assert_eq!(
        items.check_header(&cells("tombo,edicao,obra,barcode,preco,notas")),
        Ok(())
    );
    assert_eq!(
        items.check_header(&cells("tombo,obra,edicao,barcode,preco,notas")),
        Err(ProjectionError::ItemHeader)
    );
    let Ok(Some(copy)) = items.project(2, &cells("T1,1899,7,0001,12.50,estante 3")) else {
        panic!("the row projects");
    };
    let Ok(Some(title)) = projector.project(2, &cells("7,Dom Casmurro,1899")) else {
        panic!("the title projects");
    };
    // The reference reads the subject's headers in the subject key's order.
    assert_eq!(copy.title, title.external_id);
    assert_eq!(copy.title, r#"[["id","7"],["ano","1899"]]"#);
    assert_eq!(copy.item.external_id, r#"[["tombo","T1"]]"#);
    assert_eq!(copy.item.row, 2);
    let Some(lineage) = &copy.item.lineage else {
        panic!("a copy of the item member keeps its source row");
    };
    assert_eq!(
        lineage.preserved,
        [["notas".to_owned(), "estante 3".to_owned()]]
    );
    assert_eq!(lineage.row_sha256.len(), 64);
    assert_eq!(
        copy.item.fields.into_iter().collect::<Vec<_>>(),
        [
            ("barcode", "0001".to_owned()),
            ("inventory_number", "T1".to_owned()),
            ("price", "12.50".to_owned())
        ]
    );
    assert_eq!(title.items, [], "copies come only from the item member");
}

#[test]
fn item_member_refusals_name_the_row() {
    let recipe = with_copies();
    let Ok(projector) = Projector::new(&recipe) else {
        panic!("the recipe compiles");
    };
    let Some(items) = projector.item_member() else {
        panic!("the recipe has an item member");
    };
    assert_eq!(items.project(2, &cells(" , , , , , ")), Ok(None));
    let refusal = |row, line: &str| items.project(row, &cells(line)).err();
    let item = |row, problem| Some(ProjectionError::Item { row, problem });
    assert_eq!(
        refusal(3, ",1899,7,0002,,"),
        item(3, ItemRowProblem::BlankKey)
    );
    assert_eq!(
        refusal(4, "T3,,7,0003,,"),
        item(4, ItemRowProblem::BlankTitle)
    );
    assert_eq!(
        refusal(5, "T4,1899,7,0004,1.234,"),
        item(5, ItemRowProblem::Invalid)
    );
    assert_eq!(refusal(6, "T5,1899,7"), item(6, ItemRowProblem::Width));
}

/// Only the number of a copy may be a list, one copy for each (spec
/// `import-recipe.md`, "Values for every copy and rows left out", point 4);
/// two branches are still a refusal.
#[test]
fn an_invalid_copy_refuses_its_subject_row() {
    let mut recipe = on_subject();
    if let Some(column) = recipe
        .source
        .members
        .first_mut()
        .and_then(|titles| titles.columns.get_mut(3))
    {
        column.separator = Some('|');
    }
    let Ok(projector) = Projector::new(&recipe) else {
        panic!("the recipe compiles");
    };
    assert_eq!(
        projector
            .project(4, &cells("9,Lucíola,0001,Central|Norte,"))
            .err(),
        Some(ProjectionError::Item {
            row: 4,
            problem: ItemRowProblem::Invalid
        })
    );
}
