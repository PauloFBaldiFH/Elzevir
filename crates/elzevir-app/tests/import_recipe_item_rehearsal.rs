// SPDX-License-Identifier: GPL-3.0-or-later
//! The rehearsal of a version 2 recipe also counts the rows that describe
//! Items (spec `import-recipe.md`, Checking a recipe, ADR 0018).
use elzevir_app::import::recipe::{
    Column, Decision, Engine, ForeignKey, Format, ItemMapping, Mapping, Member, Orphans, Reader,
    Recipe, Source, Status, VERSION_ITEMS,
    rehearse::{ItemCount, Rehearsal, rehearse},
};
use std::cell::RefCell;

const TITLES: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const COPIES: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

type Table = Vec<Vec<String>>;

fn table(text: &str) -> Table {
    text.lines()
        .map(|line| line.split(',').map(str::to_owned).collect())
        .collect()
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
                trim: false,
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

/// Titles keyed by `id`, and copies whose `obra` points to that key.
fn with_copies(copy_targets: &[&str]) -> Recipe {
    let titles = member(TITLES, &["id", "titulo"], vec![1]);
    let mut copies = member(
        COPIES,
        &["tombo", "obra", "barcode", "preco", "notas"],
        vec![1],
    );
    copies.foreign_keys = Some(vec![ForeignKey {
        columns: vec![2],
        member: 1,
        key: vec![1],
        orphans: None,
        chosen: None,
    }]);
    recipe(
        vec![titles, copies],
        &["preserve", "Work.title"],
        Some(copy_targets),
    )
}

const COPY_TARGETS: [&str; 5] = [
    "Item.catalog.inventory_number",
    "ignore",
    "Item.catalog.barcode",
    "Item.catalog.price",
    "preserve",
];

/// Rehearses and records which members were opened.
#[expect(
    clippy::unwrap_used,
    reason = "every test here rehearses tables that decode"
)]
fn run(recipe: &Recipe, tables: &[Table]) -> (Rehearsal, Vec<usize>) {
    let opened = RefCell::new(Vec::new());
    let report = rehearse(recipe, |n| {
        opened.borrow_mut().push(n);
        tables
            .get(n - 1)
            .map(|t| t.iter().cloned().map(Ok::<_, ()>))
            .ok_or(())
    })
    .unwrap();
    (report, opened.into_inner())
}

fn titles() -> Table {
    table("id,titulo\n1,Dom Casmurro\n2,Iracema")
}

#[test]
fn item_member_rows_are_counted_and_checked_without_the_catalog() {
    let copies = table(
        "tombo,obra,barcode,preco,notas\n\
         T1,1,0001,12.50,\n\
         T2,1,0002,1.234,\n\
         ,,,,\n\
         T3,2,0003,doação,\n\
         T4,2,,,",
    );
    let (report, opened) = run(&with_copies(&COPY_TARGETS), &[titles(), copies]);
    assert_eq!(opened, [1, 2], "each member is read once");
    assert_eq!(report.status, Status::Complete);
    assert_eq!((report.valid, report.invalid), (2, 0));
    // Three decimal places and words are not an amount of money.
    assert_eq!(
        report.items,
        Some(ItemCount {
            member: 2,
            valid: 2,
            invalid: 2,
            first_invalid: Some(3),
            blank: 1,
            left_out: 0,
            copies: None,
        })
    );
    assert!(!report.offerable());
}

#[test]
fn clean_copies_can_be_offered_and_a_missing_title_cannot() {
    let copies = table(
        "tombo,obra,barcode,preco,notas\n\
         T1,1,0001,12.50,\n\
         T2,1,0002,45,primeira edição\n\
         T3,2,,,",
    );
    let (report, _) = run(&with_copies(&COPY_TARGETS), &[titles(), copies]);
    let items = report.items.clone().unwrap();
    assert_eq!((items.valid, items.invalid, items.blank), (3, 0, 0));
    assert!(report.offerable());

    let orphan = table("tombo,obra,barcode,preco,notas\nT1,9,0001,,");
    let (report, _) = run(&with_copies(&COPY_TARGETS), &[titles(), orphan]);
    assert_eq!(report.references[0].unresolved, 1);
    assert!(!report.offerable());
}

#[test]
fn a_list_on_a_single_item_field_is_invalid() {
    let mut recipe = with_copies(&COPY_TARGETS);
    recipe.source.members[1].columns[2].separator = Some('|');
    let copies = table("tombo,obra,barcode,preco,notas\nT1,1,0001|0002,,\nT2,1,0003|,,");
    let (report, _) = run(&recipe, &[titles(), copies]);
    let items = report.items.unwrap();
    assert_eq!((items.valid, items.invalid), (1, 1));
    assert_eq!(items.first_invalid, Some(2));
}

#[test]
fn a_pending_item_decision_counts_blanks_and_checks_nothing() {
    let mut targets = COPY_TARGETS;
    targets[4] = "pending";
    let copies = table("tombo,obra,barcode,preco,notas\nT1,1,0001,doação,\n,,,,");
    let (report, _) = run(&with_copies(&targets), &[titles(), copies]);
    assert_eq!(report.status, Status::Draft);
    let items = report.items.unwrap();
    assert_eq!((items.valid, items.invalid, items.blank), (0, 0, 1));
}

#[test]
fn personal_data_in_an_item_member_preserve_column_is_refused() {
    let copies = table(
        "tombo,obra,barcode,preco,notas\n\
         T1,1,0001,,ana@example.org\n\
         T2,1,0002,,bia@example.org\n\
         T3,2,0003,,",
    );
    let (report, _) = run(&with_copies(&COPY_TARGETS), &[titles(), copies]);
    assert_eq!(report.personal.len(), 1);
    assert_eq!(
        (report.personal[0].member, report.personal[0].position),
        (2, 5)
    );
    assert_eq!(report.personal[0].header, "notas");
    assert!(!report.offerable());
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("example.org"));
}

#[test]
fn items_on_the_subject_are_counted_per_title_row() {
    let titles = member(TITLES, &["id", "titulo", "barcode", "preco"], vec![1]);
    let recipe = recipe(
        vec![titles],
        &[
            "preserve",
            "Work.title",
            "Item.catalog.barcode",
            "Item.catalog.price",
        ],
        None,
    );
    let rows = table(
        "id,titulo,barcode,preco\n\
         1,Dom Casmurro,0001,10\n\
         2,Iracema,,\n\
         3,O Guarani,0003,grátis",
    );
    let (report, opened) = run(&recipe, &[rows]);
    assert_eq!(opened, [1]);
    assert_eq!((report.valid, report.invalid, report.blank), (3, 0, 0));
    assert_eq!(
        report.items,
        Some(ItemCount {
            member: 1,
            valid: 1,
            invalid: 1,
            first_invalid: Some(4),
            blank: 1,
            left_out: 0,
            copies: None,
        })
    );
    assert!(!report.offerable());
}

#[test]
fn a_version_one_report_has_no_item_part() {
    let mut recipe = recipe(
        vec![member(TITLES, &["id", "titulo"], vec![1])],
        &["preserve", "Work.title"],
        None,
    );
    recipe.version = 1;
    let (report, _) = run(&recipe, &[titles()]);
    assert_eq!(report.items, None);
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("\"items\""));
    assert!(report.offerable());
}

/// Twenty titles, and one copy of each whose `obra` is `orphans` of them
/// replaced with keys that reach no title.
fn twenty(orphans: usize) -> (Table, Table) {
    let titles = std::iter::once("id,titulo".to_owned())
        .chain((1..=20).map(|n| format!("{n},Título {n}")))
        .collect::<Vec<_>>()
        .join("\n");
    let copies = std::iter::once("tombo,obra,barcode,preco,notas".to_owned())
        .chain((1..=20).map(|n| {
            let obra = if n <= orphans { 900 + n } else { n };
            format!("T{n},{obra},{n:04},,")
        }))
        .collect::<Vec<_>>()
        .join("\n");
    (table(&titles), table(&copies))
}

fn leaving_out() -> Recipe {
    let mut recipe = with_copies(&COPY_TARGETS);
    let reference = recipe
        .source
        .members
        .get_mut(1)
        .and_then(|copies| copies.foreign_keys.as_mut())
        .and_then(|keys| keys.first_mut());
    if let Some(reference) = reference {
        reference.orphans = Some(Orphans::LeaveOut);
    }
    recipe
}

#[test]
fn orphan_copies_left_out_keep_the_recipe_offerable_inside_the_review_band() {
    let (titles, copies) = twenty(1);
    let (report, _) = run(
        &with_copies(&COPY_TARGETS),
        &[titles.clone(), copies.clone()],
    );
    assert!(
        !report.offerable(),
        "without the confirmation one orphan refuses"
    );
    assert!(
        report
            .items
            .as_ref()
            .is_some_and(|items| items.left_out == 0)
    );

    let (report, _) = run(&leaving_out(), &[titles, copies]);
    let reference = &report.references[0];
    assert_eq!(
        (
            reference.rows,
            reference.distinct,
            reference.unresolved,
            reference.unresolved_values
        ),
        (20, 20, 1, 1)
    );
    assert_eq!(reference.orphans, Some(Orphans::LeaveOut));
    assert!(reference.holds());
    let items = report.items.clone().unwrap();
    assert_eq!((items.valid, items.left_out), (20, 1));
    assert!(report.offerable(), "{report:?}");
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(json["items"]["left_out"], 1);
    assert_eq!(json["references"][0]["orphans"], "leave_out");
}

#[test]
fn orphan_copies_beyond_the_review_band_are_not_offerable_even_confirmed() {
    let (titles, copies) = twenty(2);
    let (report, _) = run(&leaving_out(), &[titles, copies]);
    assert_eq!(report.references[0].unresolved, 2);
    assert!(!report.references[0].holds(), "two rows in twenty is 10%");
    assert_eq!(report.items.clone().unwrap().left_out, 2);
    assert!(!report.offerable());
}

#[test]
fn one_orphan_value_on_many_rows_reads_both_shares() {
    // Ten copies of title 1 and ten that all point to the same missing
    // key: one distinct value in two, half of the rows.
    let titles = titles();
    let copies = table(
        &std::iter::once("tombo,obra,barcode,preco,notas".to_owned())
            .chain((1..=20).map(|n| format!("T{n},{},{n:04},,", if n <= 10 { 1 } else { 99 })))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let (report, _) = run(&leaving_out(), &[titles, copies]);
    let reference = &report.references[0];
    assert_eq!((reference.distinct, reference.unresolved_values), (2, 1));
    assert!(!reference.holds());
    assert!(!report.offerable());
}
