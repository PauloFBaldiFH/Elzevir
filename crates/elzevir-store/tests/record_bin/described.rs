// SPDX-License-Identifier: GPL-3.0-or-later
//! What was deleted before the bin kept images comes back from its description
//! (docs/specs/catalog/record-bin.md, section 10).

use elzevir_app::bin_listing::RecordPlace;
use elzevir_app::catalog::CatalogReader;
use elzevir_app::record_bin::{MissingPlace, RestoreRefusal, RestoredItems, Unfit};
use elzevir_domain::catalog::{InstanceId, ItemId, WorkId};
use elzevir_domain::statement::EntityKind;

use crate::library::{Library, at, plain_record};

/// Leaves of everything in the bin what was kept before images were.
fn forget_images(library: &Library) {
    library.write(
        "UPDATE deleted_instances SET image = NULL, audit_seq = NULL;
         UPDATE deleted_items SET image = NULL, audit_seq = NULL;
         DELETE FROM deleted_works; DELETE FROM deleted_hubs;
         DELETE FROM deleted_instance_files;",
    );
}

/// What a record says, as the catalog shows it, without its version.
fn description(library: &Library, instance: i64) -> Vec<String> {
    [
        format!(
            "SELECT i.title || '|' || i.work_id || '|' || coalesce(i.nonsort, '-') || '|'
                    || coalesce(w.nonsort, '-') || '|' || w.sort_key
             FROM instances i JOIN works w ON w.id = i.work_id WHERE i.id = {instance}"
        ),
        format!(
            "SELECT group_concat(kind || ':' || value, '|' ORDER BY position)
             FROM instance_identifiers WHERE instance_id = {instance}"
        ),
        format!(
            "SELECT group_concat(a.id || ':' || a.heading, '|' ORDER BY c.position)
             FROM instances i JOIN contributions c ON c.work_id = i.work_id
             JOIN agents a ON a.id = c.agent_id WHERE i.id = {instance}"
        ),
        format!(
            "SELECT group_concat(s.id || ':' || s.heading, '|' ORDER BY w.position)
             FROM instances i JOIN work_subjects w ON w.work_id = i.work_id
             JOIN subjects s ON s.id = w.subject_id WHERE i.id = {instance}"
        ),
        format!(
            "SELECT group_concat(id || ':' || barcode || ':' || home_branch || ':' || policy_id,
                                 '|' ORDER BY id)
             FROM items WHERE instance_id = {instance}"
        ),
    ]
    .iter()
    .map(|sql| {
        library
            .connection()
            .query_row(sql, [], |row| row.get::<_, Option<String>>(0))
            .unwrap()
            .unwrap_or_default()
    })
    .collect()
}

#[test]
fn a_record_comes_back_from_its_marc_and_its_items_from_their_columns() {
    let library = Library::new();
    let full = library.full;
    let before = description(&library, full.instance);
    assert!(before.iter().all(|part| !part.is_empty()), "{before:?}");
    library.delete_full();
    forget_images(&library);

    let instance = at(EntityKind::Instance, full.instance);
    let restored = library.restore(instance);
    assert_eq!(restored.instances, [InstanceId(full.instance)]);
    assert_eq!(restored.works, [WorkId(full.work)]);
    let mut items = vec![ItemId(full.item), ItemId(full.plain)];
    items.sort_unstable();
    assert_eq!(restored.items, items);
    // The same number, Work, identifiers, authorities and Items.
    assert_eq!(description(&library, full.instance), before);
    // Each says that it came from its description.
    for entity in [
        instance,
        at(EntityKind::Item, full.item),
        at(EntityKind::Item, full.plain),
    ] {
        assert!(
            restored.unfit.contains(&Unfit::FromDescription(entity)),
            "{:?}",
            restored.unfit
        );
    }
    // Above any version it had, so nothing from before passes for it.
    for (table, id) in [
        ("works", full.work),
        ("instances", full.instance),
        ("items", full.item),
    ] {
        let version =
            library.number_of(&format!("SELECT row_version FROM {table} WHERE id = {id}"));
        assert!(version > 1_700_000_000, "{table}: {version}");
    }
    assert_eq!(
        library.number_of(
            "SELECT (SELECT count(*) FROM deleted_instances) + (SELECT count(*) FROM deleted_items)"
        ),
        0
    );
    // An export is not what a library sent.
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM source_records WHERE instance_id = {}",
            full.instance
        )),
        0
    );
    // From now on it is deleted and restored as any other.
    library.delete_full();
    assert_eq!(library.restore(instance).unfit, []);
}

#[test]
fn a_work_still_in_the_catalog_stays_as_it_is() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    forget_images(&library);
    library.write(&format!(
        "INSERT INTO works (id, title, sort_key) VALUES ({}, 'Obra corrigida', 'obra corrigida');",
        full.work
    ));
    let restored =
        library.restore_with(at(EntityKind::Instance, full.instance), RestoredItems::None);
    assert_eq!((restored.works, restored.items), (vec![], vec![]));
    assert_eq!(
        library.number_of(&format!(
            "SELECT count(*) FROM works w JOIN instances i ON i.work_id = w.id
             WHERE i.id = {} AND w.title = 'Obra corrigida' AND w.row_version = 1",
            full.instance
        )),
        1
    );
}

#[test]
fn the_items_deleted_with_the_record_are_the_ones_chosen() {
    let library = Library::new();
    let full = library.full;
    library.delete_full();
    forget_images(&library);
    // One went the day before.
    library.write(&format!(
        "UPDATE deleted_items
         SET deleted_at = strftime('%Y-%m-%dT%H:%M:%SZ', deleted_at, '-1 day') WHERE id = {};",
        full.item
    ));
    let instance = at(EntityKind::Instance, full.instance);
    let page = library.store.described(instance).unwrap().unwrap();
    assert_eq!(page.block.title, "O registro inteiro");
    assert_eq!(page.record, None);
    let chosen: Vec<_> = page
        .items
        .iter()
        .map(|item| (item.block.entity.id, item.with_record))
        .collect();
    let mut expected = vec![(full.item, false), (full.plain, true)];
    expected.sort_unstable();
    assert_eq!(chosen, expected);
    assert_eq!(library.restore(instance).items, [ItemId(full.plain)]);

    // The other comes back later, by itself.
    let item = at(EntityKind::Item, full.item);
    let page = library.store.described(item).unwrap().unwrap();
    assert_eq!(page.record, Some(RecordPlace::Catalog));
    let restored = library.restore(item);
    assert_eq!(restored.items, [ItemId(full.item)]);
    assert_eq!(restored.unfit, [Unfit::FromDescription(item)]);
    assert_eq!(library.store.described(item).unwrap(), None);
}

#[test]
fn an_item_waits_for_its_record_and_for_its_places() {
    let library = Library::new();
    let full = library.full;
    library.delete(&[full.item]);
    library.delete(&[full.plain]);
    let deletion = library.deletion_of(at(EntityKind::Instance, full.instance));
    library.write(&format!(
        "UPDATE deleted_items SET image = NULL, audit_seq = NULL WHERE id = {};",
        full.item
    ));
    let item = at(EntityKind::Item, full.item);
    let place = |library: &Library| library.store.described(item).unwrap().unwrap().record;
    assert_eq!(place(&library), Some(RecordPlace::Deletion(deletion)));
    assert_eq!(
        library.refusal(item),
        RestoreRefusal::InstanceMissing(InstanceId(full.instance))
    );
    // It comes along with a record that kept its image, when chosen.
    let both = RestoredItems::These(vec![ItemId(full.plain), ItemId(full.item)]);
    let restored = library.restore_with(at(EntityKind::Instance, full.instance), both);
    assert_eq!(restored.items.len(), 2);
    assert_eq!(restored.unfit, [Unfit::FromDescription(item)]);

    library.delete(&[full.item]);
    library.write("UPDATE deleted_items SET image = NULL, audit_seq = NULL, home_branch = 990;");
    // Its name was not kept.
    assert_eq!(
        library.refusal(item),
        RestoreRefusal::PlaceMissing(MissingPlace::Branch("#990".to_owned()))
    );
}

#[test]
fn only_what_has_no_image_has_a_page_of_its_own() {
    let library = Library::new();
    library.import(&plain_record("9660011", "Com imagem", "FICT-I1"));
    let instance = library.number_of("SELECT id FROM instances WHERE title = 'Com imagem'");
    let item = library.number_of("SELECT id FROM items WHERE barcode = 'FICT-I1'");
    for block in [
        at(EntityKind::Instance, instance),
        at(EntityKind::Item, item),
        at(EntityKind::Work, 1),
    ] {
        assert_eq!(library.store.described(block).unwrap(), None);
    }
    library.delete(&[item]);
    assert_eq!(
        library
            .store
            .described(at(EntityKind::Instance, instance))
            .unwrap(),
        None
    );
}
