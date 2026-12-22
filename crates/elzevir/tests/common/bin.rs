// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting one of the imported records and bringing it back, for the tests of what the
//! public servers answer meanwhile (docs/specs/catalog/record-bin.md, items 58 and 59).

use elzevir_app::bin_listing::{BinLine, BinQuery};
use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
use elzevir_app::catalog::CatalogReader;
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::record_bin::RestoreDeletion;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::ElzevirStore;

/// Deletes the first Instance that nothing keeps, with its Items.
pub(crate) fn delete_one(store: &ElzevirStore) -> InstanceId {
    let (instance, preview) = (1..=200)
        .find_map(|id| {
            let block = EntityRef {
                entity: EntityKind::Instance,
                id,
            };
            let preview = store.deletion_preview(block).unwrap()?;
            preview
                .obstacles
                .is_empty()
                .then_some((InstanceId(id), preview))
        })
        .unwrap();
    store
        .apply(
            StaffId(7),
            Edit::DeleteBlock(BlockDeletion {
                block: preview.block,
                read: preview.read,
                with_items: preview.items > 0,
                emptied: (!preview.emptied.is_empty()).then_some(EmptiedAbove::Stay),
            }),
        )
        .unwrap();
    instance
}

/// Brings back everything in the bin.
pub(crate) fn restore_all(store: &ElzevirStore) {
    let rows = store.deletions(&BinQuery::default()).unwrap().rows;
    let deletions: Vec<_> = rows
        .iter()
        .filter_map(|row| match row.line {
            BinLine::Deletion(deletion) => Some(deletion),
            BinLine::DescriptionOnly(_) => None,
        })
        .collect();
    assert_eq!(deletions.len(), rows.len(), "every row keeps its image");
    for deletion in deletions {
        let command = RestoreDeletion {
            deletion,
            records: true,
        };
        store
            .apply(StaffId(7), Edit::RestoreDeletion(command))
            .unwrap();
    }
}
