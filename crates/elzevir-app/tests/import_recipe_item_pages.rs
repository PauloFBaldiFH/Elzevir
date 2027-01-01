// SPDX-License-Identifier: GPL-3.0-or-later
//! A page of a recipe whose Items are on a member of their own carries each
//! title's copies and stops before passing 8,192 Items (spec
//! `import-recipe.md`, Writing items, point 4).
#![expect(
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]
use elzevir_app::import::recipe::{
    Column, Decision, Engine, ForeignKey, Format, ItemMapping, Mapping, Member, Reader, Recipe,
    Source, VERSION, VERSION_ITEMS,
    project::{Copies, ItemRow, PAGE_ITEMS, ProjectionError, Projector},
    write::{Choice, Earlier, OnMatch, Outcome, Refusal, Seen, classify},
};

fn member(digest: char, header: &[&str], primary_key: Vec<usize>) -> Member {
    Member {
        sha256: digest.to_string().repeat(64),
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

/// Titles keyed by `id`, and copies keyed by `tombo` whose `obra` points to
/// their title.
fn recipe() -> Recipe {
    let titles = member('a', &["id", "titulo"], vec![1]);
    let mut copies = member('b', &["tombo", "obra", "barcode"], vec![1]);
    copies.foreign_keys = Some(vec![ForeignKey {
        columns: vec![2],
        member: 1,
        key: vec![1],
        orphans: None,
        chosen: None,
    }]);
    Recipe {
        recipe: Format::ElzevirImport,
        version: VERSION_ITEMS,
        engine: Engine::current(),
        source: Source {
            members: vec![titles, copies],
        },
        mapping: Mapping {
            fixed: std::collections::BTreeMap::default(),
            leave_out: Vec::new(),
            untitled: None,
            subject: 1,
            columns: decisions(&["ignore", "Work.title"]),
            items: Some(ItemMapping {
                member: 2,
                columns: decisions(&["ignore", "ignore", "Item.catalog.barcode"]),
            }),
            links: None,
            patrons: None,
        },
    }
}

/// The header and one row per title, `id` 1 to `titles`.
fn subject(titles: usize) -> Vec<Result<Vec<String>, ()>> {
    std::iter::once(vec!["id".to_owned(), "titulo".to_owned()])
        .chain((1..=titles).map(|id| vec![id.to_string(), format!("Título {id}")]))
        .map(Ok)
        .collect()
}

/// `count` copies of title `id`, as the index gives them.
fn copies(projector: &Projector<'_>, title: usize, count: usize) -> Vec<ItemRow> {
    let Some(items) = projector.item_member() else {
        panic!("the recipe has an item member");
    };
    (0..count)
        .map(|copy| {
            let cells = [
                format!("T{title}-{copy}"),
                title.to_string(),
                format!("{title}-{copy}"),
            ];
            let Ok(Some(row)) = items.project(2, &cells) else {
                panic!("the copy projects");
            };
            row
        })
        .collect()
}

#[test]
fn a_page_carries_every_copy_and_ends_before_passing_the_item_limit() {
    let plan = recipe();
    let Ok(projector) = Projector::new(&plan) else {
        panic!("the recipe compiles");
    };
    let counts = [5000, 3000, 500, 10];
    let mut asked = Vec::new();
    let window = projector
        .window_with(subject(4), 0, |index, _| {
            asked.push(index);
            Ok(Copies::Rows(copies(&projector, index + 1, counts[index])))
        })
        .unwrap();
    // The third title's 500 copies would pass 8,192, so it opens the next page.
    assert_eq!((window.end, window.total, window.rows.len()), (2, 4, 2));
    assert_eq!(asked, [0, 1, 2]);
    let carried: Vec<usize> = window.rows.iter().map(|row| row.items.len()).collect();
    assert_eq!(carried, [5000, 3000]);
    let first = &window.rows[0].items[0];
    assert_eq!(first.external_id, r#"[["tombo","T1-0"]]"#);
    assert!(first.lineage.is_some(), "a copy keeps its source row");

    let next = projector
        .window_with(subject(4), 2, |index, _| {
            Ok(Copies::Rows(copies(&projector, index + 1, counts[index])))
        })
        .unwrap();
    assert_eq!((next.committed, next.end, next.rows.len()), (2, 4, 2));
    assert_eq!(next.rows[0].items.len() + next.rows[1].items.len(), 510);
}

#[test]
fn a_title_with_more_copies_than_a_page_is_refused_alone() {
    let plan = recipe();
    let Ok(projector) = Projector::new(&plan) else {
        panic!("the recipe compiles");
    };
    let counts = [PAGE_ITEMS + 1, 2];
    let window = projector
        .window_with(subject(2), 0, |index, _| {
            Ok(Copies::Rows(copies(&projector, index + 1, counts[index])))
        })
        .unwrap();
    assert_eq!((window.end, window.rows.len()), (2, 2));
    let crowded = &window.rows[0];
    assert!(crowded.too_many_items);
    assert!(crowded.items.is_empty(), "none of its copies is carried");
    assert_eq!(window.rows[1].items.len(), 2);
    let choice = Choice {
        rule: None,
        on_match: OnMatch::Keep,
    };
    let unbound = Seen::Unbound {
        candidates: Vec::new(),
    };
    assert_eq!(
        classify(
            crowded,
            &unbound,
            choice,
            projector.targets(),
            &Earlier::default()
        ),
        Outcome::Refused {
            reason: Refusal::TooManyCopies,
            link: None,
        }
    );
    assert_eq!(
        classify(
            &window.rows[1],
            &unbound,
            choice,
            projector.targets(),
            &Earlier::default()
        ),
        Outcome::New
    );
}

#[test]
fn a_page_of_exactly_the_item_limit_keeps_its_last_title() {
    let plan = recipe();
    let Ok(projector) = Projector::new(&plan) else {
        panic!("the recipe compiles");
    };
    let counts = [PAGE_ITEMS - 1, 1, 1];
    let window = projector
        .window_with(subject(3), 0, |index, _| {
            Ok(Copies::Rows(copies(&projector, index + 1, counts[index])))
        })
        .unwrap();
    assert_eq!((window.end, window.rows.len()), (2, 2));
}

#[test]
fn copies_of_another_title_refuse_the_page() {
    let plan = recipe();
    let Ok(projector) = Projector::new(&plan) else {
        panic!("the recipe compiles");
    };
    let refused = projector
        .window_with(subject(2), 0, |index, _| {
            // A stale index gives the second title's copies to the first.
            Ok(Copies::Rows(copies(&projector, index + 2, 1)))
        })
        .err();
    assert_eq!(refused, Some(ProjectionError::ItemIndex { row: 2 }));
}

#[test]
fn titles_on_the_subject_ask_for_no_copies() {
    let mut plan = recipe();
    plan.version = VERSION;
    plan.mapping.items = None;
    plan.source.members.truncate(1);
    let Ok(projector) = Projector::new(&plan) else {
        panic!("the recipe compiles");
    };
    let window = projector
        .window_with(subject(3), 0, |_, _| -> Result<Copies, ProjectionError> {
            panic!("a recipe without an item member reads no copies")
        })
        .unwrap();
    assert_eq!(window.rows.len(), 3);
}
