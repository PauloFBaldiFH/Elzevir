// SPDX-License-Identifier: GPL-3.0-or-later
//! A complete recipe projects each subject row into the record the
//! rehearsal checked, with the identity its primary key gives it (spec
//! `import-recipe.md`, Writing a recipe).
use elzevir_app::import::recipe::{
    Column, Decision, Engine, Format, Mapping, Member, Reader, Recipe, Source, VERSION,
    project::{PAGE_ROWS, ProjectionError, Projector, SYSTEM},
};

const DIGESTS: [&str; 2] = [
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
];

fn cells(line: &str) -> Vec<String> {
    line.split(',').map(str::to_owned).collect()
}

fn member(digest: &str, header: &[&str]) -> Member {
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
                trim: false,
                clean: None,
            })
            .collect(),
        primary_key: None,
        foreign_keys: None,
    }
}

fn recipe(members: Vec<Member>, targets: &[&str]) -> Recipe {
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION,
        engine: Engine::current(),
        source: Source { members },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: targets
                .iter()
                .enumerate()
                .map(|(index, target)| Decision {
                    position: index + 1,
                    target: (*target).to_owned(),
                })
                .collect(),
            items: None,
            links: None,
            patrons: None,
        },
    }
}

fn keyed(key: Vec<usize>) -> Recipe {
    let mut subject = member(DIGESTS[0], &["acervo", "id", "titulo", "notas"]);
    subject.primary_key = Some(key);
    for column in subject.columns.iter_mut().skip(1).take(2) {
        column.trim = true;
    }
    recipe(
        vec![subject, member(DIGESTS[1], &["x"])],
        &["preserve", "preserve", "Work.title", "preserve"],
    )
}

#[test]
fn a_row_becomes_its_record_and_identity() {
    let plan = keyed(vec![1, 2]);
    let projector = Projector::new(&plan).unwrap();
    assert_eq!(SYSTEM, "tabular.key");
    assert_eq!(projector.recipe_sha256(), plan.recipe_sha256().unwrap());
    assert_eq!(projector.preserved_columns(), 3);
    assert_eq!(projector.other_members(), 1);
    projector
        .check_header(&cells("acervo,id,titulo,notas"))
        .unwrap();
    let row = projector
        .project(2, &cells("A, 7 ,Dom Casmurro,frágil"))
        .unwrap()
        .unwrap();
    assert_eq!(row.row, 2);
    assert_eq!(row.external_id, r#"[["acervo","A"],["id","7"]]"#);
    let json = serde_json::to_string(&row.record).unwrap();
    assert!(json.contains("Dom Casmurro"));
    assert!(!json.contains("frágil"), "preserve columns are not written");
    assert_eq!(
        row.preserved,
        vec![
            ["acervo".to_owned(), "A".to_owned()],
            ["id".to_owned(), " 7 ".to_owned()],
            ["notas".to_owned(), "frágil".to_owned()],
        ],
        "preserved cells keep their headers, order and spaces"
    );
    assert_eq!(row.row_sha256.len(), 64);
}

/// Spec `import-recipe.md`, Writing a recipe: an `ignore` column is neither written
/// nor kept, and still counts in the row's digest.
#[test]
fn an_ignored_column_is_neither_written_nor_kept() {
    let mut subject = member(DIGESTS[0], &["id", "titulo", "contato"]);
    subject.primary_key = Some(vec![1]);
    let plan = recipe(vec![subject], &["preserve", "Work.title", "ignore"]);
    plan.validate().unwrap();
    let projector = Projector::new(&plan).unwrap();
    assert_eq!(projector.preserved_columns(), 1);
    assert_eq!(projector.targets(), ["Work.title"]);
    let project = |line: &str| projector.project(2, &cells(line)).unwrap().unwrap();
    let row = project("7,Dom Casmurro,ana@example.org");
    let json = serde_json::to_string(&row.record).unwrap();
    assert!(json.contains("Dom Casmurro"));
    assert!(!json.contains("ana@example.org"));
    assert_eq!(row.preserved, vec![["id".to_owned(), "7".to_owned()]]);
    assert_ne!(
        row.row_sha256,
        project("7,Dom Casmurro,bia@example.org").row_sha256,
        "an ignored cell still counts in the row's digest"
    );
}

#[test]
fn the_row_digest_reads_every_cell_and_blank_preserved_cells_are_left_out() {
    let plan = keyed(vec![1, 2]);
    let projector = Projector::new(&plan).unwrap();
    let project = |line: &str| projector.project(2, &cells(line)).unwrap().unwrap();
    let bare = project("A,7,Dom Casmurro,");
    let spaced = project("A, 7,Dom Casmurro,");
    let noted = project("A,7,Dom Casmurro, ");
    assert_eq!(bare.external_id, spaced.external_id);
    assert_ne!(
        bare.row_sha256, spaced.row_sha256,
        "cells are read untrimmed"
    );
    assert_ne!(bare.row_sha256, noted.row_sha256);
    assert_eq!(bare.row_sha256, project("A,7,Dom Casmurro,").row_sha256);
    assert_eq!(
        noted.preserved,
        vec![
            ["acervo".to_owned(), "A".to_owned()],
            ["id".to_owned(), "7".to_owned()]
        ]
    );
}

#[test]
fn key_order_and_untrimmed_values_shape_the_identity() {
    let plan = keyed(vec![2, 1]);
    let projector = Projector::new(&plan).unwrap();
    let row = projector
        .project(3, &cells(" A , 7 ,Iracema,"))
        .unwrap()
        .unwrap();
    assert_eq!(row.external_id, r#"[["id","7"],["acervo"," A "]]"#);
}

#[test]
fn a_blank_row_is_skipped_and_a_blank_key_refused() {
    let plan = keyed(vec![1, 2]);
    let projector = Projector::new(&plan).unwrap();
    assert!(projector.project(4, &cells(",,,")).unwrap().is_none());
    assert_eq!(
        projector.project(5, &cells("A,,Iracema,")).unwrap_err(),
        ProjectionError::BlankKey { row: 5 }
    );
}

#[test]
fn rows_the_rehearsal_refuses_are_refused() {
    let plan = keyed(vec![1, 2]);
    let projector = Projector::new(&plan).unwrap();
    assert_eq!(
        projector.project(6, &cells("A,8,,nota")).unwrap_err(),
        ProjectionError::Invalid { row: 6 }
    );
    assert_eq!(
        projector.project(7, &cells("A,8,Iracema")).unwrap_err(),
        ProjectionError::Width { row: 7 }
    );
    assert_eq!(
        projector.check_header(&cells("acervo,id,title,notas")),
        Err(ProjectionError::Header)
    );
}

#[test]
fn only_a_complete_recipe_with_a_key_is_projected() {
    let mut plan = keyed(vec![1, 2]);
    plan.source.members[0].primary_key = None;
    assert_eq!(
        Projector::new(&plan).err(),
        Some(ProjectionError::NoPrimaryKey)
    );
    let mut draft = keyed(vec![1, 2]);
    draft.mapping.columns[3].target = "pending".to_owned();
    assert_eq!(Projector::new(&draft).err(), Some(ProjectionError::Draft));
}

/// The header and `count` data rows, the third of them blank.
fn source(count: usize) -> Vec<Result<Vec<String>, String>> {
    let mut rows = vec![Ok(cells("acervo,id,titulo,notas"))];
    rows.extend((1..=count).map(|n| {
        Ok(if n == 3 {
            cells(",,,")
        } else {
            cells(&format!("A,{n},Obra {n},"))
        })
    }));
    rows
}

#[test]
fn a_window_projects_one_page_and_counts_the_whole_member() {
    let plan = keyed(vec![1, 2]);
    let projector = Projector::new(&plan).unwrap();
    let total = PAGE_ROWS + 6;
    let first = projector.window(source(total), 0).unwrap();
    assert_eq!(
        (first.committed, first.end, first.total),
        (0, PAGE_ROWS, total)
    );
    assert_eq!((first.rows.len(), first.blank), (PAGE_ROWS - 1, 1));
    assert_eq!(first.rows[0].row, 2, "the header is row 1");
    let last = projector.window(source(total), PAGE_ROWS).unwrap();
    assert_eq!((last.end, last.rows.len(), last.blank), (total, 6, 0));
    assert_eq!(last.rows[0].row, 1026);
    assert_eq!(
        projector.window(source(total), total).unwrap_err(),
        ProjectionError::Range
    );
    assert_eq!(
        projector.window(source(0), 0).unwrap_err(),
        ProjectionError::Range
    );
}

#[test]
fn a_window_refuses_another_header_and_an_unreadable_row() {
    let plan = keyed(vec![1, 2]);
    let projector = Projector::new(&plan).unwrap();
    let mut renamed = source(2);
    renamed[0] = Ok(cells("acervo,id,title,notas"));
    assert_eq!(
        projector.window(renamed, 0).unwrap_err(),
        ProjectionError::Header
    );
    let mut broken = source(2);
    broken[2] = Err("bad quote".into());
    assert_eq!(
        projector.window(broken, 0).unwrap_err(),
        ProjectionError::Read { row: 3 }
    );
}
