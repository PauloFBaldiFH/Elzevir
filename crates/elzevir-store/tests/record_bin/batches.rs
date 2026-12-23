// SPDX-License-Identifier: GPL-3.0-or-later
//! The batches of records (docs/specs/catalog/record-batches.md) on the record with every
//! property filled, and what becomes of their rows with the bin.

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, StatementReader};
use elzevir_app::entity_image::EntityImage;
use elzevir_app::record_batches::{
    Action, BatchProperty, RecordBatchCommand, RecordChange, SeenRecord, offered, values,
};
use elzevir_app::record_bin::PurgeDeletion;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BatchId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use jiff::Timestamp;

use crate::library::{Library, at};

fn run(library: &Library, command: RecordBatchCommand) -> elzevir_app::record_batches::RecordSlice {
    match library
        .run(CatalogCommand::Batch(Box::new(command)))
        .unwrap()
    {
        CatalogOutput::Batch(slice) => slice,
        other => panic!("expected a batch, got {other:?}"),
    }
}

/// Clears `property` of `block`, in a batch of one record; `None` when it had no value.
fn clear(library: &Library, property: BatchProperty, block: EntityRef) -> Option<BatchId> {
    let table = match block.entity {
        EntityKind::Work => "works",
        _ => "instances",
    };
    let opened = run(
        library,
        RecordBatchCommand::Open {
            asked: 1,
            change: RecordChange::Property {
                property,
                action: Box::new(Action::Set(Vec::new())),
            },
            at: Timestamp::UNIX_EPOCH,
        },
    );
    let slice = run(
        library,
        RecordBatchCommand::Change {
            batch: opened.batch,
            records: vec![SeenRecord {
                id: block.id,
                row_version: library.number_of(&format!(
                    "SELECT row_version FROM {table} WHERE id = {}",
                    block.id
                )),
            }],
            last: true,
            at: Timestamp::UNIX_EPOCH,
        },
    );
    if slice.right == 1 {
        return None;
    }
    assert_eq!(slice.changed, [block], "{property:?}: {slice:?}");
    Some(opened.batch)
}

#[test]
fn every_property_offered_is_changed_alone() {
    let library = Library::new();
    let full = library.full;
    let mut empty = Vec::new();
    for block in [
        at(EntityKind::Work, full.work),
        at(EntityKind::Instance, full.instance),
    ] {
        for property in offered(block.entity) {
            if property.is_title() {
                continue;
            }
            let others = |library: &Library| {
                let mut description = library.store.description(block).unwrap();
                description
                    .statements
                    .retain(|statement| statement.property != property.name());
                if property.name() == "type" {
                    description.classes.clear();
                }
                description
            };
            let before = others(&library);
            let Some(batch) = clear(&library, property, block) else {
                empty.push(property.name());
                continue;
            };
            assert_eq!(others(&library), before, "{property:?} changed another one");
            let (was, is): (String, String) = library
                .connection()
                .query_row(
                    "SELECT before, after FROM record_batch_rows WHERE batch_id = ?1",
                    [batch.0],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            let read = |text: &str| values(property, &EntityImage::decode(text).unwrap());
            assert!(!read(&was).is_empty(), "{property:?}");
            assert!(read(&is).is_empty(), "{property:?}");
        }
    }
    assert_eq!(
        empty,
        ["continues", "partOf", "supplementTo"],
        "the full record is only a translation and an adaptation"
    );
}

#[test]
fn what_a_batch_keeps_of_a_record_goes_with_it_when_it_is_deleted_for_good() {
    let library = Library::new();
    let full = library.full;
    let instance = at(EntityKind::Instance, full.instance);
    let note = BatchProperty::new(EntityKind::Instance, "note").unwrap();
    assert!(clear(&library, note, instance).is_some());
    library.write("INSERT INTO instance_notes (instance_id, position, kind, text) VALUES ({other}, 0, 1, 'Nota do vizinho');");
    assert!(clear(&library, note, at(EntityKind::Instance, full.other)).is_some());
    let rows = "SELECT count(*) FROM record_batch_rows";
    assert_eq!(library.number_of(rows), 2);
    library.delete_full();
    assert_eq!(library.number_of(rows), 2, "it may come back from the bin");
    let staff = library.account("limpa", &[Permission::PurgeBin]);
    library
        .run_as(
            staff,
            CatalogCommand::PurgeDeletion(PurgeDeletion {
                deletion: library.deletion_of(instance),
            }),
        )
        .unwrap();
    assert_eq!(library.number_of(rows), 1);
    assert_eq!(
        library.number_of("SELECT count(*) FROM record_batches"),
        2,
        "the register keeps the batch"
    );
}
