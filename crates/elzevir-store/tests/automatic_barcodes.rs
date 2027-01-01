// SPDX-License-Identifier: GPL-3.0-or-later
//! New Items saved from the grid without a barcode get the automatic one, given by the
//! writer (docs/specs/catalog/automatic-barcodes.md, items 8 and 9, edge cases 2 to 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::items::{
    AutomaticBarcodes, ItemColumn, ItemFields, ItemGridSource, ItemRow, ItemsUpdate, RowProblem,
    RowRefusal,
};
use elzevir_app::registries::RegistryChange;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_marc::Limits;
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

/// A catalog whose Items have exactly `barcodes`, the others none.
fn with_barcodes(dir: &tempfile::TempDir, barcodes: &[&str]) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let named = codes
        .branches
        .into_iter()
        .map(|code| (CodeTable::Branch, code))
        .chain(
            codes
                .item_types
                .into_iter()
                .map(|code| (CodeTable::ItemType, code)),
        );
    for (table, code) in named {
        run(
            &store,
            CatalogCommand::NameCodes(vec![NamedCode {
                table,
                name: code.clone(),
                code,
            }]),
        )
        .unwrap();
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    // The fixture's branch codes became prefixes; each test sets the ones it needs.
    db.execute_batch("UPDATE items SET barcode = NULL; DELETE FROM branch_barcode_prefixes;")
        .unwrap();
    let items: Vec<i64> = {
        let mut statement = db.prepare("SELECT id FROM items ORDER BY id").unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    for (item, barcode) in items.iter().zip(barcodes) {
        db.execute(
            "UPDATE items SET barcode = ?2 WHERE id = ?1",
            rusqlite::params![item, barcode],
        )
        .unwrap();
    }
    store
}

fn run(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Catalog(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
}

/// The first Instance with an Item, and that Item's columns.
fn first_item(store: &ElzevirStore) -> (InstanceId, ItemId, ItemFields) {
    let instance: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT min(instance_id) FROM items", [], |row| row.get(0)))
        .unwrap();
    let instance = InstanceId(instance);
    let item = store.grid_items(instance).unwrap().remove(0);
    (instance, item.id, item.fields)
}

fn new_row(fields: &ItemFields, barcode: Option<&str>) -> ItemRow {
    ItemRow {
        id: None,
        fields: ItemFields {
            barcode: barcode.map(str::to_owned),
            ..fields.clone()
        },
        replacement_price: elzevir_app::items::ReplacementPrice::Kept,
    }
}

/// Saves `rows` with `format` on 12 December 2026: the barcodes given, or the refusal.
fn save(
    store: &ElzevirStore,
    instance: InstanceId,
    rows: Vec<ItemRow>,
    format: Option<AutoBarcode>,
) -> Result<Vec<Option<String>>, CommandFailed<WriteRefusal>> {
    let row_version = store.instance(instance).unwrap().unwrap().version;
    let saved = run(
        store,
        CatalogCommand::SaveItems(Box::new(ItemsUpdate {
            instance,
            row_version,
            rows,
            automatic: format.map(|format| AutomaticBarcodes {
                format,
                today: date(2026, 12, 12),
            }),
        })),
    )?;
    let CatalogOutput::ItemsSaved {
        items, automatic, ..
    } = saved
    else {
        panic!("unexpected output {saved:?}");
    };
    // What the answer says is what the Items have.
    for (item, given) in items.iter().zip(&automatic) {
        if let Some(given) = given {
            let stored: Option<String> = store
                .readers()
                .read(|c| {
                    c.query_row("SELECT barcode FROM items WHERE id = ?1", [item.0], |row| {
                        row.get(0)
                    })
                })
                .unwrap();
            assert_eq!(stored.as_ref(), Some(given));
        }
    }
    Ok(automatic)
}

fn items(store: &ElzevirStore) -> i64 {
    store
        .readers()
        .read(|c| c.query_row("SELECT count(*) FROM items", [], |row| row.get(0)))
        .unwrap()
}

#[test]
fn new_rows_get_consecutive_barcodes_and_typed_ones_are_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    // Edge case 2: only `0041` counts for incremental.
    let store = with_barcodes(&dir, &["0041", "41A", "ABC"]);
    let (instance, _, fields) = first_item(&store);
    let unnumbered: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT id FROM items WHERE barcode IS NULL AND instance_id = ?1 LIMIT 1",
                [instance.0],
                |row| row.get(0),
            )
        })
        .unwrap_or(0);
    let mut rows = vec![
        new_row(&fields, None),
        new_row(&fields, Some("43")),
        new_row(&fields, None),
    ];
    if unnumbered > 0 {
        // A saved Item without a barcode keeps it empty (item 8).
        rows.push(ItemRow {
            id: Some(ItemId(unnumbered)),
            fields: ItemFields {
                barcode: None,
                ..fields.clone()
            },
            replacement_price: elzevir_app::items::ReplacementPrice::Kept,
        });
    }
    let given = save(&store, instance, rows, Some(AutoBarcode::Incremental)).unwrap();
    assert_eq!(
        given[..3],
        [Some("42".to_owned()), None, Some("44".to_owned())]
    );
    assert!(given[3..].iter().all(Option::is_none));
    // Edge case 1, and a batch from before this part: no barcode is given.
    for format in [Some(AutoBarcode::Off), None] {
        let given = save(&store, instance, vec![new_row(&fields, None)], format).unwrap();
        assert_eq!(given, [None]);
    }
}

#[test]
fn each_format_gives_its_next_barcode() {
    for (barcodes, format, expected) in [
        // Edge case 3.
        (
            &["2025-0099", "2026-0007"][..],
            AutoBarcode::Annual,
            "2026-0008",
        ),
        (&["2025-0099"][..], AutoBarcode::Annual, "2026-0001"),
        // Edge case 7.
        (&[][..], AutoBarcode::Ean13, "0000000000017"),
        (
            &["9780000000002", "9780000000000"][..],
            AutoBarcode::Ean13,
            "9780000000019",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = with_barcodes(&dir, barcodes);
        let (instance, _, fields) = first_item(&store);
        let given = save(&store, instance, vec![new_row(&fields, None)], Some(format)).unwrap();
        assert_eq!(
            given,
            [Some(expected.to_owned())],
            "{format:?} {barcodes:?}"
        );
    }
}

#[test]
fn the_branch_format_needs_the_home_branch_prefix() {
    let dir = tempfile::tempdir().unwrap();
    // Edge case 5: the counter is shared by branches and starts again each month.
    let store = with_barcodes(&dir, &["CENTRO26120004", "NORTE26110009"]);
    let (instance, _, fields) = first_item(&store);
    let before = items(&store);
    // Edge case 6: without a prefix nothing is written and the cell says why.
    // A barcode typed in the same save is passed over, in any case (item 9).
    let rows = vec![
        new_row(&fields, Some("norte26120005")),
        new_row(&fields, None),
    ];
    let refusal = save(
        &store,
        instance,
        rows.clone(),
        Some(AutoBarcode::BranchYearMonth),
    );
    assert!(
        matches!(
            &refusal,
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::ItemRows(cells))))
                if cells == &[RowRefusal {
                    row: 1,
                    column: ItemColumn::Barcode,
                    problem: RowProblem::NoBarcodePrefix,
                }]
        ),
        "{refusal:?}"
    );
    assert_eq!(items(&store), before);
    run(
        &store,
        CatalogCommand::ChangeRegistry(RegistryChange::BarcodePrefix {
            branch: fields.home_branch,
            prefix: Some("NORTE".to_owned()),
        }),
    )
    .unwrap();
    let mut rows = rows;
    rows.push(new_row(&fields, None));
    let given = save(&store, instance, rows, Some(AutoBarcode::BranchYearMonth)).unwrap();
    assert_eq!(
        given,
        [
            None,
            Some("NORTE26120006".to_owned()),
            Some("NORTE26120007".to_owned())
        ]
    );
}

#[test]
fn a_format_with_no_barcode_left_refuses_the_row() {
    let dir = tempfile::tempdir().unwrap();
    // The last EAN-13: 999999999999 and its check digit.
    let store = with_barcodes(&dir, &["9999999999994"]);
    let (instance, _, fields) = first_item(&store);
    let refusal = save(
        &store,
        instance,
        vec![new_row(&fields, None)],
        Some(AutoBarcode::Ean13),
    );
    assert!(
        matches!(
            &refusal,
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::ItemRows(cells))))
                if cells[0].problem == RowProblem::NoAutomaticBarcode
        ),
        "{refusal:?}"
    );
}

#[test]
fn two_saves_at_the_same_moment_get_different_barcodes() {
    let dir = tempfile::tempdir().unwrap();
    let store = with_barcodes(&dir, &["41"]);
    let (first, _, fields) = first_item(&store);
    let second: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT min(instance_id) FROM items WHERE instance_id > ?1",
                [first.0],
                |row| row.get(0),
            )
        })
        .unwrap();
    // Edge case 8: both are submitted before either is written.
    let pending: Vec<_> = [first, InstanceId(second)]
        .into_iter()
        .map(|instance| {
            let row_version = store.instance(instance).unwrap().unwrap().version;
            store
                .submit(WriteCommand::Catalog(CatalogCommand::SaveItems(Box::new(
                    ItemsUpdate {
                        instance,
                        row_version,
                        rows: vec![new_row(&fields, None)],
                        automatic: Some(AutomaticBarcodes {
                            format: AutoBarcode::Incremental,
                            today: date(2026, 12, 12),
                        }),
                    },
                ))))
                .unwrap()
        })
        .collect();
    let mut given: Vec<_> = pending
        .into_iter()
        .map(|ticket| match ticket.wait().unwrap() {
            WriteOutput::Catalog(CatalogOutput::ItemsSaved { automatic, .. }) => automatic,
            other => panic!("unexpected output {other:?}"),
        })
        .collect();
    given.sort();
    assert_eq!(given, [[Some("42".to_owned())], [Some("43".to_owned())]]);
}
