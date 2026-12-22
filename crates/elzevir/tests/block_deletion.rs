// SPDX-License-Identifier: GPL-3.0-or-later
//! A block deleted from the 200 imported records leaves the search and the export
//! (docs/specs/catalog/record-bin.md, section 5).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::bin_listing::{BinLine, BinQuery};
use elzevir_app::block_deletion::{BlockDeletion, DeletionPreview, EmptiedAbove};
use elzevir_app::catalog::{CatalogOutput, CatalogReader};
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::record_bin::RestoreDeletion;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::Limits;
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;

use common::imported;

/// The preview of every Instance that is the only one of its Work.
fn alone(store: &ElzevirStore) -> Vec<DeletionPreview> {
    let ids: Vec<i64> = store
        .readers()
        .read(|c| {
            c.prepare(
                "SELECT id FROM instances i
                 WHERE (SELECT count(*) FROM instances o WHERE o.work_id = i.work_id) = 1
                 ORDER BY id",
            )?
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    ids.into_iter()
        .map(|id| {
            store
                .deletion_preview(EntityRef {
                    entity: EntityKind::Instance,
                    id,
                })
                .unwrap()
                .unwrap()
        })
        .collect()
}

/// Whether the words of `title` find `instance`; punctuation is an operator in a query.
fn finds(index: &TantivyIndex, title: &str, instance: InstanceId) -> bool {
    let words: Vec<&str> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    index
        .search(
            &SearchQuery::words(&words.join(" ")),
            SearchScope::Staff,
            0,
            200,
        )
        .unwrap()
        .hits
        .iter()
        .any(|hit| hit.instance == instance)
}

#[test]
fn a_deleted_block_is_neither_found_nor_exported_until_it_is_restored() {
    let (_dir, store) = imported();
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();

    // The first that nothing keeps and that has Items; its Work goes too.
    let preview = alone(&store)
        .into_iter()
        .find(|preview| {
            preview.obstacles.is_empty()
                && preview.items > 0
                && preview
                    .emptied
                    .first()
                    .is_some_and(|work| work.kept_by.is_none())
        })
        .unwrap();
    let instance = InstanceId(preview.block.id);
    assert!(finds(&index, &preview.title, instance), "{}", preview.title);

    let exported =
        export_record(&store, instance, RecordFormat::Marc21, &Limits::default()).unwrap();
    assert!(exported.is_some());
    let output = store
        .apply(
            StaffId(7),
            Edit::DeleteBlock(BlockDeletion {
                block: preview.block,
                read: preview.read.clone(),
                with_items: true,
                emptied: Some(EmptiedAbove::Work),
            }),
        )
        .unwrap();
    let CatalogOutput::BlockDeleted(deleted) = output else {
        panic!("expected the deletion, got {output:?}");
    };
    assert_eq!(deleted.instances, [instance]);
    assert_eq!(deleted.items.len(), preview.items);
    assert_eq!(deleted.works.len(), 1);

    index_pending(&store, &store, &index, &options).unwrap();
    assert!(!finds(&index, &preview.title, instance));
    assert!(store.instance(instance).unwrap().is_none());
    assert!(
        export_record(&store, instance, RecordFormat::Marc21, &Limits::default())
            .unwrap()
            .is_none()
    );
    assert_eq!(store.work_title(deleted.works[0]).unwrap(), None::<String>);

    // Back from the bin, it is found and exported again (item 15).
    let deletion = match store
        .deletions(&BinQuery::default())
        .unwrap()
        .rows
        .as_slice()
    {
        [row] => match row.line {
            BinLine::Deletion(deletion) => deletion,
            BinLine::DescriptionOnly(block) => panic!("no image of {block:?}"),
        },
        other => panic!("expected one deletion, got {other:?}"),
    };
    store
        .apply(
            StaffId(7),
            Edit::RestoreDeletion(RestoreDeletion {
                deletion,
                records: true,
            }),
        )
        .unwrap();
    index_pending(&store, &store, &index, &options).unwrap();
    assert!(finds(&index, &preview.title, instance));
    assert_eq!(
        export_record(&store, instance, RecordFormat::Marc21, &Limits::default()).unwrap(),
        exported
    );
}
