// SPDX-License-Identifier: GPL-3.0-or-later
//! The migration of a library that already deleted records: who gets the new permission,
//! which of the deleted records were hidden, and what is there to restore (record-bin.md,
//! items 6, 10 and 17; staff-profiles.md, item 43c).

use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::EntityKind;

use crate::library::{Library, at, plain_record};

/// The version before the bin.
const BEFORE: i64 = 233;

/// The schema as it was: the start of `tests/data/rewind_repository.sql`.
const UNDO: &str = "
    DROP TABLE authority_merge_works;
    DROP TABLE authority_merge_undo;
    DROP TABLE records_apart;
    DROP TABLE record_merges;
    DROP TABLE operation_batches;
    DROP TRIGGER last_saves_hub_deleted;
    DROP TRIGGER last_saves_work_deleted;
    DROP TRIGGER last_saves_instance_deleted;
    DROP TRIGGER last_saves_item_deleted;
    DROP TABLE last_saves;
    DROP TRIGGER last_renamings_agent_deleted;
    DROP TRIGGER last_renamings_subject_deleted;
    DROP TABLE last_renamings;
    DROP INDEX deleted_instances_by_deletion;
    DROP INDEX deleted_items_by_deletion;
    DROP TABLE deleted_instance_files;
    DROP TABLE deleted_works;
    DROP TABLE deleted_hubs;
    DROP INDEX deleted_items_by_instance;
    ALTER TABLE deleted_items DROP COLUMN image;
    ALTER TABLE deleted_items DROP COLUMN audit_seq;
    ALTER TABLE deleted_items DROP COLUMN purged_at;
    ALTER TABLE deleted_instances DROP COLUMN image;
    ALTER TABLE deleted_instances DROP COLUMN audit_seq;
    ALTER TABLE deleted_instances DROP COLUMN was_hidden;
    ALTER TABLE deleted_instances DROP COLUMN purged_at;
    ALTER TABLE catalog_settings DROP COLUMN bin_days;
    ALTER TABLE catalog_settings DROP COLUMN bin_auto_purge;
    DELETE FROM staff_permissions WHERE permission = 'delete_records';";

#[test]
fn a_library_that_deleted_records_before_keeps_what_it_had() {
    let library = Library::new();
    let full = library.full;
    library.write("DELETE FROM subscriptions;");
    library.import(&plain_record("9660007", "Registro à vista", "FICT-P1"));
    let shown = library.number_of("SELECT id FROM instances WHERE title = 'Registro à vista'");
    library.delete(&[library.number_of("SELECT id FROM items WHERE barcode = 'FICT-P1'")]);
    library.delete_full();
    let cataloguer = library.account("so-cataloga", &[Permission::Cataloguing]);
    let items = library.account("so-exemplares", &[Permission::DeleteItems]);

    let library = library.migrated_from(&format!("{UNDO} PRAGMA user_version = {BEFORE};"));

    // Who could delete a record keeps deleting records, and nobody else starts to.
    let holders: Vec<i64> = {
        let connection = library.connection();
        let mut query = connection
            .prepare("SELECT staff_id FROM staff_permissions WHERE permission = 'delete_records'")
            .unwrap();
        let rows = query.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    assert_eq!(holders, [library.staff.0]);
    assert!(!holders.contains(&cataloguer.0) && !holders.contains(&items.0));

    // The record hidden from the OPAC is known by its MARCXML.
    let hidden = |id: i64| {
        library.number_of(&format!(
            "SELECT was_hidden FROM deleted_instances WHERE id = {id}"
        ))
    };
    assert_eq!((hidden(full.instance), hidden(shown)), (1, 0));
    // Only its description was kept, and it comes back from there (section 10).
    for instance in [full.instance, shown] {
        let restored = library.restore(at(EntityKind::Instance, instance));
        assert_eq!(restored.instances, [InstanceId(instance)]);
    }
    assert_eq!(
        library.number_of(&format!(
            "SELECT opac_hidden FROM instances WHERE id = {}",
            full.instance
        )),
        1
    );
    // The bin keeps everything for the default time and purges nothing by itself.
    assert_eq!(
        library.number_of(
            "SELECT count(*) FROM pragma_table_info('catalog_settings')
             WHERE (name = 'bin_days' AND dflt_value IS NULL)
                OR (name = 'bin_auto_purge' AND dflt_value = '0')"
        ),
        2
    );
}
