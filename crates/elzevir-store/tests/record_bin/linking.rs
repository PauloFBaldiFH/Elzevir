// SPDX-License-Identifier: GPL-3.0-or-later
//! The linking entries of a record that was in the bin when the model began to read them
//! (record-bin.md, item 13a; linking-entries.md, item 11).

use elzevir_app::catalog::{CatalogReader, StatementReader};
use elzevir_app::export::{RecordFormat, export_record};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::statement::{EntityKind, EntityRef, Statement};
use elzevir_marc::Limits;

use crate::library::{Library, at, renamed_record};

/// The images as a version that did not read the entries wrote them.
const OLDER: &str = "
    UPDATE deleted_works SET image = json_set(image, '$.entity.work.description.statements',
        json((SELECT json_group_array(json(value))
              FROM json_each(image, '$.entity.work.description.statements')
              WHERE value ->> '$.property' <> 'relation')));
    UPDATE deleted_instances
    SET image = json_remove(image, '$.entity.instance.linking_entries_read');";

/// The record in the bin: its Work, its Instance, and its MARC21 export before it went.
fn deleted(library: &Library) -> (EntityRef, EntityRef, Vec<u8>) {
    library.import(&renamed_record("9660008", "Revista da Costa", "FICT-R1"));
    let row = |column: &str| {
        library.number_of(&format!(
            "SELECT {column} FROM instances WHERE title = 'Revista da Costa'"
        ))
    };
    let (work, instance) = (row("work_id"), row("id"));
    (
        at(EntityKind::Work, work),
        at(EntityKind::Instance, instance),
        exported(library, instance),
    )
}

fn send_to_bin(library: &Library) {
    library.delete(&[library.number_of("SELECT id FROM items WHERE barcode = 'FICT-R1'")]);
}

fn exported(library: &Library, instance: i64) -> Vec<u8> {
    export_record(
        &library.store,
        InstanceId(instance),
        RecordFormat::Marc21,
        &Limits::default(),
    )
    .unwrap()
    .unwrap()
}

fn chain(library: &Library, instance: i64) -> Vec<String> {
    let view = library.store.instance(InstanceId(instance));
    view.unwrap().unwrap().chain_titles
}

#[test]
fn a_record_deleted_before_the_entries_were_read_reads_them_as_it_comes_back() {
    let library = Library::new();
    let (_, instance, before) = deleted(&library);
    assert_eq!(chain(&library, instance.id), ["Boletim do Farol"]);
    send_to_bin(&library);
    library.write(OLDER);

    assert!(library.restore(instance).unfit.is_empty());
    assert_eq!(chain(&library, instance.id), ["Boletim do Farol"]);
    assert_eq!(exported(&library, instance.id), before);
}

/// Since then the image says all there is: a relation a cataloger removed does not return
/// from the source record.
#[test]
fn a_removed_relation_does_not_return_with_the_record() {
    let library = Library::new();
    let (work, instance, _) = deleted(&library);
    let kept: Vec<Statement> = library
        .store
        .statements(work)
        .unwrap()
        .into_iter()
        .filter(|statement| statement.property != "relation")
        .collect();
    library.describe(work, kept);
    assert!(chain(&library, instance.id).is_empty());
    send_to_bin(&library);

    library.restore(instance);
    assert!(chain(&library, instance.id).is_empty());
}
