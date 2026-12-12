// SPDX-License-Identifier: GPL-3.0-or-later
//! Label batches through the writer (docs/specs/catalog/labels.md, items 54 to 57), and
//! the printing defaults that keep their design and sheet in use (item 65). Fictional
//! records only.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::label_batches::{
    BatchChanged, Direction, EntryId, LabelBatchCommand, LabelBatchError, LabelBatchId,
    LabelBatchOutput, LabelBatchRefusal, LabelBatches, MAX_ENTRIES,
};
use elzevir_app::print_settings::{
    DesignFields, DesignId, FactoryDesign, FactorySheet, PrintSettings, PrintSettingsCommand,
    PrintSettingsError, PrintSettingsOutput, PrintSettingsRefusal, RowState, SheetId,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::label_design::Design;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A fictional record with Items FICT-B1 to FICT-B4.
fn record() -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9660001".to_vec(),
        },
        data(*b"245", &[(b'a', "Lote fictício")]),
        data(*b"999", &[(b'c', "9660001")]),
    ];
    for barcode in ["FICT-B1", "FICT-B2", "FICT-B3", "FICT-B4"] {
        fields.push(data(
            *b"952",
            &[
                (b'a', "FICB"),
                (b'b', "FICB"),
                (b'p', barcode),
                (b'y', "FICL"),
            ],
        ));
    }
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn staff(store: &ElzevirStore, login: &str, permissions: &[Permission]) -> StaffId {
    let mut granted = BTreeSet::from([Permission::StaffInterface]);
    granted.extend(permissions.iter().copied());
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: granted,
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

/// The fictional record and a cataloguer; the Items by barcode.
fn library(dir: &Path) -> (ElzevirStore, StaffId, HashMap<String, ItemId>) {
    let store = open(dir);
    for (table, code) in [(CodeTable::Branch, "FICB"), (CodeTable::ItemType, "FICL")] {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.to_owned(),
                    code: code.to_owned(),
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    let report = import_marc21(record().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
    let cataloguer = staff(
        &store,
        "catalogo",
        &[Permission::Cataloguing, Permission::DeleteItems],
    );
    let items = Connection::open(dir.join("elzevir.db"))
        .unwrap()
        .prepare("SELECT barcode, id FROM items")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, ItemId(row.get(1)?))))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (store, cataloguer, items)
}

fn run(
    store: &ElzevirStore,
    staff: StaffId,
    command: LabelBatchCommand,
) -> Result<LabelBatchOutput, CommandFailed<WriteRefusal>> {
    match store
        .submit_as(staff.0, WriteCommand::LabelBatches(command))
        .unwrap()
        .wait()?
    {
        WriteOutput::LabelBatches(output) => Ok(output),
        other => panic!("expected a batch output, got {other:?}"),
    }
}

fn changed(output: LabelBatchOutput) -> BatchChanged {
    match output {
        LabelBatchOutput::Changed(changed) => changed,
        LabelBatchOutput::Deleted(batch) => panic!("expected a change, batch {batch:?} is gone"),
    }
}

fn refusal<T: std::fmt::Debug>(result: Result<T, CommandFailed<WriteRefusal>>) -> WriteRefusal {
    match result {
        Err(CommandFailed::Rejected(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// The batch's entries in order, as (entry, barcode).
fn entries(dir: &Path, batch: LabelBatchId) -> Vec<(EntryId, String)> {
    Connection::open(dir.join("elzevir.db"))
        .unwrap()
        .prepare(
            "SELECT e.id, i.barcode FROM label_batch_entries e JOIN items i ON i.id = e.item_id
             WHERE e.batch_id = ?1 ORDER BY e.position, e.id",
        )
        .unwrap()
        .query_map([batch.0], |row| Ok((EntryId(row.get(0)?), row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn barcodes(list: &[(EntryId, String)]) -> Vec<&str> {
    list.iter().map(|(_, barcode)| barcode.as_str()).collect()
}

#[test]
fn a_batch_is_built_reordered_and_cleaned_by_its_commands() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff, items) = library(dir.path());
    let item = |barcode: &str| items[barcode];
    let created = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Create {
                description: Some("  Doação fictícia ".to_owned()),
                items: vec![item("FICT-B1"), item("FICT-B2"), item("FICT-B1")],
            },
        )
        .unwrap(),
    );
    let batch = created.batch;
    assert_eq!((created.added, created.gone), (3, 0));
    // An Item number that no longer names an Item is counted, not added.
    let added = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Add {
                batch,
                items: vec![item("FICT-B3"), ItemId(987_654), item("FICT-B2")],
            },
        )
        .unwrap(),
    );
    assert_eq!((added.added, added.gone), (2, 1));
    let list = entries(dir.path(), batch);
    assert_eq!(
        barcodes(&list),
        ["FICT-B1", "FICT-B2", "FICT-B1", "FICT-B3", "FICT-B2"]
    );
    // Moving the third and fourth up one place takes them past the second.
    run(
        &store,
        staff,
        LabelBatchCommand::Move {
            batch,
            entries: vec![list[2].0, list[3].0],
            direction: Direction::Up,
        },
    )
    .unwrap();
    assert_eq!(
        barcodes(&entries(dir.path(), batch)),
        ["FICT-B1", "FICT-B1", "FICT-B3", "FICT-B2", "FICT-B2"]
    );
    // Remove duplicates keeps the first entry of each Item.
    let cleaned =
        changed(run(&store, staff, LabelBatchCommand::RemoveDuplicates { batch }).unwrap());
    assert_eq!(cleaned.removed, 2);
    let list = entries(dir.path(), batch);
    assert_eq!(barcodes(&list), ["FICT-B1", "FICT-B3", "FICT-B2"]);
    // An entry already gone is counted.
    let removed = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Remove {
                batch,
                entries: vec![list[1].0, EntryId(987_654)],
            },
        )
        .unwrap(),
    );
    assert_eq!((removed.removed, removed.gone), (1, 1));
    assert_eq!(
        barcodes(&entries(dir.path(), batch)),
        ["FICT-B1", "FICT-B2"]
    );
}

#[test]
fn a_batch_keeps_its_description_and_audit_and_its_number_is_not_given_again() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff, items) = library(dir.path());
    let created = |items: Vec<ItemId>| LabelBatchCommand::Create {
        description: Some("  Doação fictícia ".to_owned()),
        items,
    };
    let batch = changed(run(&store, staff, created(vec![items["FICT-B1"]])).unwrap()).batch;
    run(
        &store,
        staff,
        LabelBatchCommand::Describe {
            batch,
            description: Some("Prateleira 3".to_owned()),
        },
    )
    .unwrap();
    let connection = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let (description, created_by, changed_by): (String, i64, i64) = connection
        .query_row(
            "SELECT description, created_by, changed_by FROM label_batches WHERE id = ?1",
            [batch.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(
        (description.as_str(), created_by, changed_by),
        ("Prateleira 3", staff.0, staff.0)
    );
    // Every change is in the audit log under its kind.
    let kinds: Vec<String> = connection
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'labels.%' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["labels.create_batch", "labels.describe_batch"]);
    assert_eq!(
        run(&store, staff, LabelBatchCommand::Delete { batch }).unwrap(),
        LabelBatchOutput::Deleted(batch)
    );
    assert!(entries(dir.path(), batch).is_empty());
    assert_eq!(
        refusal(run(
            &store,
            staff,
            LabelBatchCommand::RemoveDuplicates { batch }
        )),
        WriteRefusal::LabelBatches(LabelBatchRefusal::UnknownBatch(batch))
    );
    // A deleted batch's number is not given again.
    let next = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Create {
                description: None,
                items: Vec::new(),
            },
        )
        .unwrap(),
    );
    assert_eq!(next.batch, LabelBatchId(batch.0 + 1));
}

#[test]
fn a_batch_holds_at_most_five_thousand_entries() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff, items) = library(dir.path());
    let batch = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Create {
                description: None,
                items: vec![items["FICT-B1"]; MAX_ENTRIES - 1],
            },
        )
        .unwrap(),
    )
    .batch;
    assert_eq!(
        refusal(run(
            &store,
            staff,
            LabelBatchCommand::Add {
                batch,
                items: vec![items["FICT-B2"], items["FICT-B3"]],
            },
        )),
        WriteRefusal::LabelBatches(LabelBatchRefusal::TooMany {
            has: MAX_ENTRIES - 1,
            adding: 2
        })
    );
    let last = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Add {
                batch,
                items: vec![items["FICT-B2"]],
            },
        )
        .unwrap(),
    );
    assert_eq!(last.added, 1);
    assert_eq!(entries(dir.path(), batch).len(), MAX_ENTRIES);
}

#[test]
fn a_deleted_item_leaves_its_batches_and_the_rest_keep_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff, items) = library(dir.path());
    let batch = changed(
        run(
            &store,
            staff,
            LabelBatchCommand::Create {
                description: None,
                items: vec![items["FICT-B1"], items["FICT-B4"], items["FICT-B2"]],
            },
        )
        .unwrap(),
    )
    .batch;
    store
        .submit_as(
            staff.0,
            WriteCommand::Catalog(CatalogCommand::DeleteItems(
                ItemDeletion::new(vec![items["FICT-B4"]]).unwrap(),
            )),
        )
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        barcodes(&entries(dir.path(), batch)),
        ["FICT-B1", "FICT-B2"]
    );
}

#[test]
fn batches_need_cataloguing() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _, _) = library(dir.path());
    let designer = staff(&store, "desenho", &[Permission::LabelsAndCards]);
    assert_eq!(
        refusal(run(
            &store,
            designer,
            LabelBatchCommand::Create {
                description: None,
                items: Vec::new(),
            },
        )),
        WriteRefusal::NotPermitted(Permission::Cataloguing)
    );
}

#[test]
fn the_printing_defaults_keep_their_design_and_sheet_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let designer = staff(&store, "desenho", &[Permission::LabelsAndCards]);
    let design = store
        .designs()
        .unwrap()
        .into_iter()
        .find(|design| design.factory == Some(FactoryDesign::Spine))
        .unwrap();
    let sheet = store
        .sheets()
        .unwrap()
        .into_iter()
        .find(|sheet| sheet.factory == Some(FactorySheet::A4Labels65))
        .unwrap();
    assert_eq!(design.uses, 1, "the defaults name the factory design");
    assert_eq!(
        sheet.uses, 2,
        "the factory design and the defaults name the sheet"
    );
    for command in [
        PrintSettingsCommand::SetDesignState {
            id: design.id,
            row_version: design.row_version,
            state: RowState::Retired,
        },
        PrintSettingsCommand::DeleteDesign {
            id: design.id,
            row_version: design.row_version,
        },
        PrintSettingsCommand::SetSheetState {
            id: sheet.id,
            row_version: sheet.row_version,
            state: RowState::Retired,
        },
        PrintSettingsCommand::DeleteSheet {
            id: sheet.id,
            row_version: sheet.row_version,
        },
    ] {
        assert_eq!(
            store.change(designer, command),
            Err(PrintSettingsError::Refused(
                PrintSettingsRefusal::PrintDefault
            ))
        );
    }
    // Bringing a row back is always allowed (item 18).
    store
        .change(
            designer,
            PrintSettingsCommand::SetDesignState {
                id: design.id,
                row_version: design.row_version,
                state: RowState::InUse,
            },
        )
        .unwrap();
}

#[test]
fn the_batches_tab_lists_newest_first_and_the_batch_screen_reads_pages_of_a_hundred() {
    let dir = tempfile::tempdir().unwrap();
    let (store, cataloguer, items) = library(dir.path());
    let four: Vec<ItemId> = ["FICT-B1", "FICT-B2", "FICT-B3", "FICT-B4"]
        .iter()
        .map(|barcode| items[*barcode])
        .collect();
    let long: Vec<ItemId> = four.iter().copied().cycle().take(205).collect();
    let first = store
        .change_label_batch(
            cataloguer,
            LabelBatchCommand::Create {
                description: Some("Doação".to_owned()),
                items: long,
            },
        )
        .unwrap();
    let first = changed(first).batch;
    let second = changed(
        store
            .change_label_batch(
                cataloguer,
                LabelBatchCommand::Create {
                    description: None,
                    items: Vec::new(),
                },
            )
            .unwrap(),
    )
    .batch;
    let listed = store.label_batches().unwrap();
    let shown: Vec<_> = listed
        .iter()
        .map(|batch| (batch.id, batch.description.as_deref(), batch.entries))
        .collect();
    assert_eq!(
        shown,
        [(second, None, 0), (first, Some("Doação"), 205)],
        "newest first, with their entry counts"
    );
    assert_eq!(listed[0].changed_by.as_deref(), Some("catalogo"));

    let page = store.label_batch(first, 3).unwrap().unwrap();
    assert_eq!((page.page, page.pages(), page.entries.len()), (3, 3, 5));
    assert_eq!(page.entries[0].position, 201);
    assert_eq!(page.entries[0].barcode.as_deref(), Some("FICT-B1"));
    assert_eq!(page.entries[0].title, "Lote fictício");
    assert_eq!(page.entries[0].item_type.as_deref(), Some("FICL"));
    assert_eq!(page.entries[0].branch.as_deref(), Some("FICB"));
    assert_eq!(page.created_by.as_deref(), Some("catalogo"));
    assert_eq!(
        store.label_batch(first, 9).unwrap().unwrap().page,
        3,
        "past the end gives the last page"
    );
    let empty = store.label_batch(second, 0).unwrap().unwrap();
    assert_eq!((empty.page, empty.pages(), empty.entries.len()), (1, 1, 0));

    // A removal closes the gap in the positions shown.
    let gone = page.entries[0].entry;
    store
        .change_label_batch(
            cataloguer,
            LabelBatchCommand::Remove {
                batch: first,
                entries: vec![EntryId(entries(dir.path(), first)[0].0.0)],
            },
        )
        .unwrap();
    let page = store.label_batch(first, 3).unwrap().unwrap();
    assert_eq!(page.entries.len(), 4);
    assert_eq!(page.entries[0].position, 201);
    assert_ne!(page.entries[0].entry, gone);

    assert_eq!(store.label_batch(LabelBatchId(99), 1).unwrap(), None);
    assert_eq!(
        store.change_label_batch(
            cataloguer,
            LabelBatchCommand::Delete {
                batch: LabelBatchId(99)
            }
        ),
        Err(LabelBatchError::Refused(LabelBatchRefusal::UnknownBatch(
            LabelBatchId(99)
        )))
    );
}

#[test]
fn a_print_reads_every_item_of_a_batch_in_order_and_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let (store, cataloguer, items) = library(dir.path());
    let [one, two] = ["FICT-B1", "FICT-B2"].map(|barcode| items[barcode]);
    let order = vec![two, one, two];
    let batch = changed(
        store
            .change_label_batch(
                cataloguer,
                LabelBatchCommand::Create {
                    description: None,
                    items: order.clone(),
                },
            )
            .unwrap(),
    )
    .batch;
    assert_eq!(store.label_batch_items(batch).unwrap(), Some(order));
    assert_eq!(store.label_batch_items(LabelBatchId(999)).unwrap(), None);

    let defaults = store.label_print_defaults().unwrap();
    let design = store
        .designs()
        .unwrap()
        .into_iter()
        .find(|design| design.factory == Some(FactoryDesign::Spine))
        .unwrap();
    let sheet = store
        .sheets()
        .unwrap()
        .into_iter()
        .find(|sheet| sheet.factory == Some(FactorySheet::A4Labels65))
        .unwrap();
    assert_eq!(
        (defaults.design, defaults.sheet),
        (Some(design.id), Some(sheet.id))
    );
}

#[test]
fn the_printing_defaults_name_an_in_use_design_and_labels_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let designer = staff(&store, "padroes", &[Permission::LabelsAndCards]);
    let saved = store
        .change(
            designer,
            PrintSettingsCommand::AddDesign(Box::new(DesignFields {
                name: Some("Lombada larga".to_owned()),
                description: None,
                sheet: None,
                design: Design::factory_spine(),
            })),
        )
        .unwrap();
    let PrintSettingsOutput::DesignSaved { id: design, .. } = saved else {
        panic!("{saved:?}")
    };
    let sheets = store.sheets().unwrap();
    let factory = |which| {
        sheets
            .iter()
            .find(|sheet| sheet.factory == Some(which))
            .unwrap()
            .id
    };
    let (labels, cards) = (
        factory(FactorySheet::A4Labels65),
        factory(FactorySheet::A4Cards10),
    );
    let set = |design: DesignId, sheet: SheetId| {
        store.change(
            designer,
            PrintSettingsCommand::SetPrintDefaults { design, sheet },
        )
    };
    let refusal = |result: Result<PrintSettingsOutput, PrintSettingsError>| match result {
        Err(PrintSettingsError::Refused(refusal)) => refusal,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        refusal(set(design, cards)),
        PrintSettingsRefusal::NotLabelsSheet(cards)
    );
    assert_eq!(
        refusal(set(DesignId(999), labels)),
        PrintSettingsRefusal::UnknownDesign(DesignId(999))
    );
    store
        .change(
            designer,
            PrintSettingsCommand::SetDesignState {
                id: design,
                row_version: 1,
                state: RowState::Retired,
            },
        )
        .unwrap();
    assert_eq!(
        refusal(set(design, labels)),
        PrintSettingsRefusal::RetiredDesign(design)
    );
    store
        .change(
            designer,
            PrintSettingsCommand::SetDesignState {
                id: design,
                row_version: 2,
                state: RowState::InUse,
            },
        )
        .unwrap();
    assert_eq!(set(design, labels), Ok(PrintSettingsOutput::DefaultsSaved));
    let defaults = store.label_print_defaults().unwrap();
    assert_eq!(
        (defaults.design, defaults.sheet),
        (Some(design), Some(labels))
    );
    // The new default is now the one that cannot be retired (item 65).
    assert_eq!(
        store.change(
            designer,
            PrintSettingsCommand::DeleteDesign {
                id: design,
                row_version: 3,
            },
        ),
        Err(PrintSettingsError::Refused(
            PrintSettingsRefusal::PrintDefault
        ))
    );
}
