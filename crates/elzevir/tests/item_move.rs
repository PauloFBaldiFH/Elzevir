// SPDX-License-Identifier: GPL-3.0-or-later
//! An Item moved to another record on the 200 imported records: the destination is found
//! by the dialog's rule, the MARC export and the search follow the Item
//! (docs/specs/catalog/moving.md, items 3, 9 and 11).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod common;

use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogOutput, CatalogReader};
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_app::item_move::{ItemMove, destination};
use elzevir_app::parallelism::Parallelism;
use elzevir_app::search::{IndexOptions, SearchIndex, SearchQuery, SearchScope, index_pending};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_marc::{Limits, MarcReader};
use elzevir_search::TantivyIndex;
use elzevir_store::ElzevirStore;

use common::imported;

/// The raw `952` fields of one exported record.
fn item_fields(store: &ElzevirStore, instance: InstanceId) -> Vec<String> {
    let bytes = export_record(store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    let mut reader = MarcReader::new(bytes.as_slice(), Limits::default());
    let record = reader.next_record().unwrap().unwrap();
    record
        .fields()
        .filter(|field| field.tag().to_string() == "952")
        .map(|field| String::from_utf8_lossy(field.raw()).into_owned())
        .collect()
}

/// The first two Instances with Items, and a barcode of the first one.
fn two_records(store: &ElzevirStore) -> (InstanceId, ItemId, String, InstanceId) {
    let rows: Vec<(i64, i64, String)> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare(
                "SELECT instance_id, id, barcode FROM items WHERE barcode IS NOT NULL
                 ORDER BY instance_id, id",
            )?;
            statement
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    let (source, item, barcode) = rows.first().unwrap().clone();
    let other = rows.iter().find(|row| row.0 != source).unwrap().0;
    (InstanceId(source), ItemId(item), barcode, InstanceId(other))
}

fn found(index: &TantivyIndex, text: &str) -> Vec<InstanceId> {
    index
        .search(&SearchQuery::words(text), SearchScope::Staff, 0, 10)
        .unwrap()
        .hits
        .into_iter()
        .map(|hit| hit.instance)
        .collect()
}

#[test]
fn a_moved_item_exports_and_is_found_with_its_new_record() {
    let (_dir, store) = imported();
    let (source, item, barcode, other) = two_records(&store);
    let other_barcode = store
        .items(other)
        .unwrap()
        .into_iter()
        .find_map(|item| item.barcode)
        .unwrap();

    // The dialog's rule: an Item's barcode names its record, as does a record number.
    assert_eq!(destination(&store, &other_barcode).unwrap(), Some(other));
    assert_eq!(
        destination(&store, &format!("bf:Instance/{}", other.0)).unwrap(),
        Some(other)
    );
    assert_eq!(
        destination(&store, &other.0.to_string()).unwrap(),
        Some(other)
    );
    assert_eq!(destination(&store, "bf:Instance/x").unwrap(), None);
    assert_eq!(destination(&store, "no such code").unwrap(), None);

    let moving = store.moving_item(item).unwrap().unwrap();
    assert_eq!((moving.instance, moving.holds), (source, 0));
    let source_fields = item_fields(&store, source).len();
    let other_fields = item_fields(&store, other).len();
    let output = store
        .apply(
            StaffId(7),
            Edit::MoveItem(ItemMove {
                item,
                version: moving.version,
                to: other,
            }),
        )
        .unwrap();
    assert_eq!(
        output,
        CatalogOutput::ItemMoved {
            item,
            from: source,
            to: other,
            holds: 0,
        }
    );

    // The destination exports one more 952, with the barcode; the source one fewer.
    let moved_to = item_fields(&store, other);
    assert_eq!(moved_to.len(), other_fields + 1);
    assert!(moved_to.iter().any(|field| field.contains(&barcode)));
    let left = item_fields(&store, source);
    assert_eq!(left.len(), source_fields - 1);
    assert!(!left.iter().any(|field| field.contains(&barcode)));

    // Both records were queued again: the barcode now finds the destination.
    let index = TantivyIndex::in_memory(Parallelism::Serial).unwrap();
    let options = IndexOptions {
        parallelism: Parallelism::Serial,
        batch: NonZeroUsize::new(1024).unwrap(),
    };
    index_pending(&store, &store, &index, &options).unwrap();
    assert_eq!(found(&index, &barcode), vec![other]);
}
