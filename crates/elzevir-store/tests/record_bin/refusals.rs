// SPDX-License-Identifier: GPL-3.0-or-later
//! What is refused, who may restore, which Items come, and what a restoration tells the
//! History, the index and the harvesters (record-bin.md, items 9, 11 and 15 to 18).

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_bin::{Restore, RestoreRefusal, RestoredItems};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_store::CommandFailed;

use crate::library::{Library, at, plain_record, refusal};

/// How many rows the live tables and the bin have.
fn counts(library: &Library) -> Vec<i64> {
    [
        "works",
        "instances",
        "items",
        "statements",
        "covers",
        "deleted_works",
        "deleted_instances",
        "deleted_items",
        "deleted_instance_files",
        "effect_outbox",
    ]
    .into_iter()
    .map(|table| library.number_of(&format!("SELECT count(*) FROM {table}")))
    .collect()
}

#[test]
fn what_is_not_in_the_bin_is_refused() {
    let library = Library::new();
    let full = library.full;
    for entity in [
        at(EntityKind::Hub, full.hub),
        at(EntityKind::Work, full.work),
        at(EntityKind::Instance, full.instance),
        at(EntityKind::Item, full.item),
        at(EntityKind::Instance, 9_999),
    ] {
        assert_eq!(library.refusal(entity), RestoreRefusal::NotInBin(entity));
    }
    library.delete_full();
    let instance = at(EntityKind::Instance, full.instance);
    library.restore(instance);
    // Someone else restored it first.
    assert_eq!(
        library.refusal(instance),
        RestoreRefusal::NotInBin(instance)
    );
    library.delete_full();
    library.write("UPDATE deleted_instances SET purged_at = '2030-01-01T00:00:00Z';");
    assert_eq!(
        library.refusal(instance),
        RestoreRefusal::NotInBin(instance)
    );
}

#[test]
fn an_image_that_is_missing_or_newer_is_refused_and_nothing_changes() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    let instance = at(EntityKind::Instance, full.instance);
    let work = at(EntityKind::Work, full.work);
    let before = counts(&library);
    // The Instance could come back, and its Work was written by a newer version.
    library.write("UPDATE deleted_works SET image = json_set(image, '$.format', 2);");
    assert_eq!(
        library.refusal(instance),
        RestoreRefusal::NewerImage {
            entity: work,
            format: 2
        }
    );
    library.write("UPDATE deleted_works SET purged_at = '2030-01-01T00:00:00Z';");
    assert!(matches!(
        library.refusal(instance),
        RestoreRefusal::WorkMissing(missing) if missing.0 == full.work
    ));
    // From before the bin kept images, with a record nobody can read.
    library.write(
        "UPDATE deleted_instances SET image = NULL, audit_seq = NULL, marcxml = '<record>';",
    );
    assert_eq!(
        library.refusal(instance),
        RestoreRefusal::Unreadable(instance)
    );
    assert_eq!(
        library.refusal(at(EntityKind::Item, full.item)),
        RestoreRefusal::InstanceMissing(InstanceId(full.instance))
    );
    assert_eq!(counts(&library), before);
}

#[test]
fn the_items_that_come_back_are_chosen() {
    let library = Library::new();
    let full = library.full;
    let instance = at(EntityKind::Instance, full.instance);
    // Two deletions: the Item went before its record.
    library.delete(&[full.item]);
    library.delete(&[full.plain]);
    assert_eq!(library.restore(instance).items, [ItemId(full.plain)]);

    library.delete(&[full.plain]);
    let both = RestoredItems::These(vec![ItemId(full.plain), ItemId(full.item)]);
    assert_eq!(
        library.restore_with(instance, both).items,
        [ItemId(full.item), ItemId(full.plain)]
    );

    library.delete_full();
    assert_eq!(
        library.restore_with(instance, RestoredItems::None).items,
        []
    );
}

#[test]
fn an_item_of_another_record_is_not_brought_back_with_this_one() {
    let library = Library::new();
    let full = library.full;
    library.write("DELETE FROM subscriptions;");
    library.import(&plain_record("9660005", "Registro alheio", "FICT-A1"));
    let alien = library.number_of("SELECT id FROM items WHERE barcode = 'FICT-A1'");
    library.delete(&[alien]);
    library.delete_full();
    let before = counts(&library);
    let entity = at(EntityKind::Item, alien);
    assert_eq!(
        refusal(library.try_restore(
            at(EntityKind::Instance, full.instance),
            RestoredItems::These(vec![ItemId(full.item), ItemId(alien)]),
        )),
        RestoreRefusal::NotInBin(entity)
    );
    assert_eq!(counts(&library), before);
}

#[test]
fn who_may_delete_may_restore() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    let cataloguer = library.account("so-cataloga", &[Permission::Cataloguing]);
    let items = library.account("so-exemplares", &[Permission::DeleteItems]);
    let records = library.account("so-registros", &[Permission::DeleteRecords]);
    let restore = |staff, entity: EntityRef| {
        library.run_as(
            staff,
            CatalogCommand::Restore(Restore {
                entity,
                items: RestoredItems::None,
            }),
        )
    };
    let instance = at(EntityKind::Instance, full.instance);
    let item = at(EntityKind::Item, full.item);
    for (staff, entity, lacks) in [
        (cataloguer, instance, Permission::DeleteRecords),
        (items, instance, Permission::DeleteRecords),
        (records, item, Permission::DeleteItems),
    ] {
        match restore(staff, entity) {
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(lacking))) => {
                assert_eq!(lacking, lacks);
            }
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
    // Someone else deleted them (ADR 0026, choice 2).
    restore(records, instance).unwrap();
    restore(items, item).unwrap();
}

#[test]
fn numbers_are_never_given_again() {
    let library = Library::new();
    let full = library.full;
    library.write("DELETE FROM subscriptions;");
    // Everything in the catalog goes, so the next number is one above nothing live.
    library.delete(&[
        full.item,
        full.plain,
        library.number_of("SELECT id FROM items WHERE barcode = 'FICT-V1'"),
    ]);
    library.write(
        "INSERT INTO deleted_hubs (id, title, deleted_at)
             SELECT id, title, '2026-12-21T00:00:00Z' FROM hubs;
         DELETE FROM saved_list_families; DELETE FROM statements; DELETE FROM hubs;",
    );
    library.import(&plain_record("9660006", "Registro seguinte", "FICT-N1"));
    let CatalogOutput::Hub(hub) = library
        .run(CatalogCommand::CreateHub {
            title: "Hub seguinte".to_owned(),
        })
        .unwrap()
    else {
        panic!("no hub")
    };
    assert!(hub.0 > full.hub);
    for (table, bin) in [
        ("works", "deleted_works"),
        ("instances", "deleted_instances"),
        ("items", "deleted_items"),
    ] {
        assert_eq!(
            library.number_of(&format!(
                "SELECT (SELECT min(id) FROM {table}) > (SELECT max(id) FROM {bin})"
            )),
            1,
            "{table}"
        );
    }
}

#[test]
fn the_history_the_index_and_the_harvesters_hear_of_it() {
    let library = Library::new();
    let full = library.full;
    library.delete(&[full.item]);
    library.restore(at(EntityKind::Item, full.item));
    library.delete_full();
    library.write("UPDATE instance_datestamps SET changed_at = '2000-01-01T00:00:00Z' WHERE instance_id = {instance};");
    let effects = library.number_of("SELECT coalesce(max(id), 0) FROM effect_outbox");
    library.restore(at(EntityKind::Instance, full.instance));

    let newest = |entity: EntityRef| {
        let logged = library.store.history(entity, 10).unwrap();
        assert_eq!(logged[0].actor.as_deref(), Some("catalogo"));
        logged.into_iter().map(|logged| entry(logged).change)
    };
    assert_eq!(
        newest(at(EntityKind::Work, full.work)).next(),
        Some(Change::Restored)
    );
    let record: Vec<Change> = newest(at(EntityKind::Instance, full.instance))
        .take(4)
        .collect();
    let gone = |barcodes: &[&str]| {
        Change::ItemsDeleted(barcodes.iter().map(ToString::to_string).collect())
    };
    // The Items a record lost stay named after they return.
    assert_eq!(
        record,
        [
            Change::Restored,
            gone(&["FICT-W1", "FICT-W2"]),
            Change::ItemRestored,
            gone(&["FICT-W1"]),
        ]
    );
    assert!(
        library.number_of(&format!(
            "SELECT count(*) FROM effect_outbox WHERE id > {effects} AND kind = 'catalog.reindex_instance'
               AND json_extract(payload, '$.instance') = {}",
            full.instance
        )) > 0
    );
    assert_eq!(
        library.number_of(&library.numbered(
            "SELECT changed_at > '2001' FROM instance_datestamps WHERE instance_id = {instance}"
        )),
        1
    );
}
