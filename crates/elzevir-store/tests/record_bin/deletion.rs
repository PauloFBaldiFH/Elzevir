// SPDX-License-Identifier: GPL-3.0-or-later
//! Restoring a whole deletion, with the links its blocks had to each other
//! (record-bin.md, items 36 and 37).

use std::collections::BTreeMap;

use elzevir_app::bin_listing::{BinLine, BinPage, BinQuery};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_bin::{MissingPlace, RestoreRefusal, Restored, Unfit};
use elzevir_domain::catalog::{HubId, InstanceId, ItemId, WorkId};
use elzevir_domain::statement::{EntityKind, Statement, Value};
use rusqlite::types::Value as Cell;

use crate::block::{Family, delete, deleted, family};
use crate::library::{Library, at, refusal};

/// The tables that say what a family is and how its blocks are linked, each with the
/// columns that vary left out (a number of the store's own, or a version).
const TABLES: [(&str, &str); 14] = [
    ("hubs", "SELECT id, title, sort_key FROM hubs"),
    ("works", "SELECT id, title, hub_id, sort_key FROM works"),
    (
        "instances",
        "SELECT id, work_id, title, publisher, date, opac_hidden FROM instances",
    ),
    (
        "items",
        "SELECT id, instance_id, barcode, home_branch, policy_id FROM items",
    ),
    ("contributions", "SELECT * FROM contributions"),
    ("work_subjects", "SELECT * FROM work_subjects"),
    ("work_relations", "SELECT * FROM work_relations"),
    ("instance_hosts", "SELECT * FROM instance_hosts"),
    (
        "statements",
        "SELECT subject_kind, subject_id, position, property, literal, entity_kind, entity_id
         FROM statements",
    ),
    ("entity_classes", "SELECT * FROM entity_classes"),
    ("saved_list_families", "SELECT * FROM saved_list_families"),
    ("record_list_entries", "SELECT * FROM record_list_entries"),
    ("control_numbers", "SELECT * FROM control_numbers"),
    ("identifiers", "SELECT * FROM instance_identifiers"),
];

/// Every row of [`TABLES`], sorted.
fn rows(library: &Library) -> BTreeMap<&'static str, Vec<String>> {
    let connection = library.connection();
    TABLES
        .into_iter()
        .map(|(table, sql)| {
            let mut query = connection.prepare(sql).unwrap();
            let columns = query.column_count();
            let mut rows: Vec<String> = query
                .query_map([], |row| {
                    let cells: Vec<Cell> = (0..columns)
                        .map(|at| row.get(at))
                        .collect::<Result<_, _>>()?;
                    Ok(format!("{cells:?}"))
                })
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            rows.sort();
            (table, rows)
        })
        .collect()
}

/// The blocks of `family` name each other in every way they can: the translation relates to
/// its original (as [`family`] leaves it) and the original back to it, a statement of each
/// Work names the other, and one of the first edition names the translated one.
fn linked(library: &Library) -> Family {
    let family = family(library);
    let names = |other| Statement {
        property: "relatedTo".to_owned(),
        value: Value::Entity(other),
    };
    library.describe(family.original, vec![names(family.translation)]);
    library.describe(family.translation, vec![names(family.original)]);
    library.describe(family.hub, vec![names(family.original)]);
    library.describe(family.first, vec![names(family.translated)]);
    library.write(&format!(
        "INSERT INTO work_relations (work_id, position, kind, related_work_id)
         VALUES ({}, 0, 1, {});",
        family.original.id, family.translation.id
    ));
    family
}

#[test]
fn a_family_comes_back_with_the_links_its_blocks_had_to_each_other() {
    let library = Library::new();
    let family = linked(&library);
    let before = rows(&library);
    assert_eq!(before["work_relations"].len() - after_deletion(&library), 2);

    let gone = deleted(delete(&library, family.hub, None));
    assert_ne!(rows(&library), before);
    let deletion = library.deletion_of(family.hub);

    let back = library.restore_deletion(deletion, true);
    assert_eq!(back.unfit, []);
    assert_eq!(back.hubs, [HubId(family.hub.id)]);
    let sorted = |mut works: Vec<WorkId>| {
        works.sort_unstable();
        works
    };
    assert_eq!(sorted(back.works), sorted(gone.works));
    assert_eq!(back.instances.len(), gone.instances.len());
    assert_eq!(back.items.len(), gone.items.len());
    assert_eq!(back.records, []);
    let after = rows(&library);
    for (table, was) in &before {
        assert_eq!(&after[table], was, "{table}");
    }

    // Every one of them says so in its History, over the deletion.
    for block in [family.hub, family.translation, family.second] {
        let changes: Vec<Change> = library
            .store
            .history(block, 10)
            .unwrap()
            .into_iter()
            .map(|logged| entry(logged).change)
            .collect();
        assert_eq!(
            changes[..2],
            [Change::DeletionRestored, Change::BlockDeleted(family.hub)]
        );
    }
    // Nothing of it is left to restore.
    assert_eq!(
        refusal(library.try_restore_deletion(deletion, true)),
        RestoreRefusal::DeletionGone(deletion)
    );
}

/// How many relations the Works outside the family have.
fn after_deletion(library: &Library) -> usize {
    usize::try_from(library.number_of(
        "SELECT count(*) FROM work_relations r JOIN works w ON w.id = r.work_id
         WHERE w.hub_id IS NOT 90",
    ))
    .unwrap()
}

#[test]
fn what_came_back_alone_keeps_its_place_when_the_rest_follows() {
    let library = Library::new();
    let family = linked(&library);
    delete(&library, family.hub, None).unwrap();
    let deletion = library.deletion_of(family.hub);

    // The original comes back first, with its Hub, and loses what named the translation.
    let first = library.restore(family.original);
    assert_eq!(first.hubs, [HubId(family.hub.id)]);
    assert_eq!(
        first.unfit,
        [
            Unfit::RelatedWorkMissing(WorkId(family.translation.id)),
            Unfit::StatementDropped("relatedTo".to_owned()),
        ]
    );
    let rest = library.restore_deletion(deletion, true);
    assert_eq!(rest.hubs, []);
    assert_eq!(rest.works, [WorkId(family.translation.id)]);
    assert_eq!(rest.instances.len(), 3);
    assert_eq!(rest.items.len(), 2);
    assert_eq!(rest.unfit, []);
}

#[test]
fn a_deletion_of_items_comes_back_without_the_ones_whose_record_went_later() {
    let library = Library::new();
    let family = family(&library);
    library.write(&format!(
        "INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT 900, instance_id, 'FICT-O3', home_branch, holding_branch, policy_id
             FROM items WHERE instance_id = {};
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id)
             SELECT 901, instance_id, 'FICT-T2', home_branch, holding_branch, policy_id
             FROM items WHERE instance_id = {};",
        family.first.id, family.translated.id
    ));
    library.delete(&[900, 901]);
    let deletion = library.deletion_of(at(EntityKind::Item, 900));
    delete(&library, family.translation, None).unwrap();

    let back = library.restore_deletion(deletion, false);
    assert_eq!(
        back,
        Restored {
            records: vec![InstanceId(family.first.id)],
            items: vec![ItemId(900)],
            unfit: vec![Unfit::ItemKept {
                item: ItemId(901),
                label: "FICT-T2".to_owned(),
                missing: MissingPlace::Record("Tradução".to_owned()),
            }],
            ..Restored::default()
        }
    );
    // It waits in the bin, and comes back when its record does.
    library.restore(family.translated);
    let back = library.restore_deletion(deletion, false);
    assert_eq!(back.items, [ItemId(901)]);
    assert_eq!(back.unfit, []);
}

#[test]
fn a_deletion_of_records_is_not_restored_as_one_of_items() {
    let library = Library::new();
    let family = family(&library);
    delete(&library, family.hub, None).unwrap();
    let deletion = library.deletion_of(family.hub);
    assert_eq!(
        refusal(library.try_restore_deletion(deletion, false)),
        RestoreRefusal::DeletionOfRecords(deletion)
    );
    assert_eq!(
        refusal(library.try_restore_deletion(deletion + 1_000, true)),
        RestoreRefusal::DeletionGone(deletion + 1_000)
    );
    // The whole of it waits as it was.
    assert_eq!(library.restore_deletion(deletion, true).instances.len(), 3);
}

fn listed(library: &Library, text: &str) -> BinPage {
    library
        .store
        .deletions(&BinQuery {
            text: text.to_owned(),
            ..BinQuery::default()
        })
        .unwrap()
}

#[test]
fn the_bin_lists_deletions_with_what_is_left_of_each() {
    let library = Library::new();
    let family = family(&library);
    assert_eq!(listed(&library, "").total, 0);
    delete(&library, family.translation, None).unwrap();
    let first = library.deletion_of(family.translation);
    delete(&library, family.hub, None).unwrap();
    let second = library.deletion_of(family.hub);
    // Deleted before images were kept.
    library.write(
        "INSERT INTO deleted_works (id, title, deleted_at)
         VALUES (800, 'Obra sem imagem', '2020-01-02T03:04:05Z');",
    );

    let page = listed(&library, "");
    assert_eq!((page.total, page.page), (3, 1));
    let lines: Vec<_> = page
        .rows
        .iter()
        .map(|row| (row.line.clone(), row.title.as_str(), row.kind))
        .collect();
    assert_eq!(
        lines,
        [
            (
                BinLine::Deletion(second),
                "Família fictícia",
                EntityKind::Hub
            ),
            (BinLine::Deletion(first), "Tradução", EntityKind::Work),
            (
                BinLine::DescriptionOnly(at(EntityKind::Work, 800)),
                "Obra sem imagem",
                EntityKind::Work
            ),
        ]
    );
    let counts = page.rows[0].counts;
    assert_eq!(
        [
            EntityKind::Hub,
            EntityKind::Work,
            EntityKind::Instance,
            EntityKind::Item
        ]
        .map(|kind| counts.of(kind)),
        [1, 1, 2, 1]
    );
    assert!(page.rows[0].by.is_some());
    assert_eq!(page.rows[2].by, None);

    // Anything in the deletion finds it: the barcode of an Item, a title under the Hub.
    let found = |text: &str| -> Vec<BinLine> {
        listed(&library, text)
            .rows
            .into_iter()
            .map(|row| row.line)
            .collect()
    };
    assert_eq!(found("fict-o1"), [BinLine::Deletion(second)]);
    assert_eq!(found("segunda edicao"), [BinLine::Deletion(second)]);
    assert_eq!(found("traducao"), [BinLine::Deletion(first)]);
    assert_eq!(found("800").len(), 1);
    assert_eq!(found("nada disso"), []);
    let old = library
        .store
        .deletions(&BinQuery {
            to: Some("2020-12-31".parse().unwrap()),
            page: 9,
            ..BinQuery::default()
        })
        .unwrap();
    assert_eq!((old.total, old.page), (1, 1));

    // One deletion, as the family it was.
    let hub = library.store.deletion(second).unwrap().unwrap();
    assert_eq!(
        hub.family()
            .into_iter()
            .map(|(depth, block)| (depth, block.entity.entity))
            .collect::<Vec<_>>(),
        [
            (0, EntityKind::Hub),
            (1, EntityKind::Work),
            (2, EntityKind::Instance),
            (3, EntityKind::Item),
            (2, EntityKind::Instance),
        ]
    );
    assert_eq!(hub.blocks[4].code.as_deref(), Some("FICT-O1"));
    assert_eq!(hub.records, []);

    // What came back is not listed any more.
    library.restore(family.first);
    let left = listed(&library, "");
    assert_eq!(left.rows[0].title, "Original, segunda edição");
    library.restore_deletion(second, true);
    assert_eq!(library.store.deletion(second).unwrap(), None);
    assert_eq!(listed(&library, "").total, 2);
}
