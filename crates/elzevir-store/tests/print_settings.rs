// SPDX-License-Identifier: GPL-3.0-or-later
//! Sheets and printer adjustments through the writer (docs/specs/catalog/labels.md,
//! items 10 to 21).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::print_settings::{
    AdjustmentFields, AdjustmentId, FactorySheet, FieldProblem, PrintSettings,
    PrintSettingsCommand, PrintSettingsError, PrintSettingsOutput, PrintSettingsRefusal, RowState,
    SheetFields, SheetId, StoredSheet,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::length::{Length, LengthUnit};
use elzevir_domain::print_sheet::{Axis, SheetKind, SheetRefusal};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> (ElzevirStore, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "etiquetas".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::LabelsAndCards]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    (store, staff)
}

const fn um(micrometres: i64) -> Length {
    Length::from_micrometres(micrometres)
}

fn factory(store: &ElzevirStore, which: FactorySheet) -> StoredSheet {
    store
        .sheets()
        .unwrap()
        .into_iter()
        .find(|sheet| sheet.factory == Some(which))
        .unwrap()
}

fn named(sheet: &StoredSheet, name: &str) -> SheetFields {
    SheetFields {
        name: Some(name.to_owned()),
        ..sheet.fields.clone()
    }
}

fn adjustment(name: &str) -> AdjustmentFields {
    AdjustmentFields {
        name: name.to_owned(),
        tray: Some("Bandeja manual".to_owned()),
        unit: LengthUnit::Millimetre,
        offset_across: um(500),
        offset_down: um(-300),
        creep_across: um(20),
        creep_down: Length::ZERO,
    }
}

fn with_adjustment(fields: &SheetFields, adjustment: Option<AdjustmentId>) -> SheetFields {
    SheetFields {
        adjustment,
        ..fields.clone()
    }
}

fn edit_sheet(id: SheetId, row_version: i64, fields: SheetFields) -> PrintSettingsCommand {
    PrintSettingsCommand::EditSheet {
        id,
        row_version,
        fields,
    }
}

fn sheet_saved(result: Result<PrintSettingsOutput, PrintSettingsError>) -> (SheetId, i64) {
    match result {
        Ok(PrintSettingsOutput::SheetSaved { id, row_version }) => (id, row_version),
        other => panic!("expected a saved sheet, got {other:?}"),
    }
}

fn adjustment_saved(
    result: Result<PrintSettingsOutput, PrintSettingsError>,
) -> (AdjustmentId, i64) {
    match result {
        Ok(PrintSettingsOutput::AdjustmentSaved { id, row_version }) => (id, row_version),
        other => panic!("expected a saved adjustment, got {other:?}"),
    }
}

fn refusal(result: Result<PrintSettingsOutput, PrintSettingsError>) -> PrintSettingsRefusal {
    match result {
        Err(PrintSettingsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_new_database_has_the_two_factory_sheets() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = open(&dir);
    let sheets = store.sheets().unwrap();
    assert_eq!(sheets.len(), 2);
    let labels = factory(&store, FactorySheet::A4Labels65);
    assert_eq!(labels.kind, SheetKind::Labels);
    assert_eq!(labels.fields.name, None);
    assert_eq!(labels.state, RowState::InUse);
    assert_eq!(labels.fields.geometry.label_width, um(38_100));
    assert_eq!(labels.fields.geometry.columns, 5);
    let cards = factory(&store, FactorySheet::A4Cards10);
    assert_eq!(cards.kind, SheetKind::Cards);
    assert_eq!(cards.fields.geometry.left_padding, um(4_000));
    // Labels come first in the list.
    assert_eq!(
        sheets.first().map(|sheet| sheet.kind),
        Some(SheetKind::Labels)
    );
}

#[test]
fn a_sheet_is_added_edited_retired_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let base = factory(&store, FactorySheet::A4Labels65);
    let (id, version) = sheet_saved(store.change(
        staff,
        PrintSettingsCommand::AddSheet {
            kind: SheetKind::Labels,
            fields: named(&base, "  Registro 5 × 13 "),
        },
    ));
    assert_eq!(version, 1);
    let stored = store.sheet(id).unwrap().unwrap();
    assert_eq!(stored.fields.name.as_deref(), Some("Registro 5 × 13"));

    let mut fields = stored.fields.clone();
    fields.unit = LengthUnit::Centimetre;
    fields.geometry.top_margin = um(25_000);
    let (_, version) = sheet_saved(store.change(
        staff,
        PrintSettingsCommand::EditSheet {
            id,
            row_version: 1,
            fields: fields.clone(),
        },
    ));
    assert_eq!(version, 2);
    assert_eq!(store.sheet(id).unwrap().unwrap().fields, fields);
    assert_eq!(
        refusal(store.change(
            staff,
            PrintSettingsCommand::EditSheet {
                id,
                row_version: 1,
                fields,
            },
        )),
        PrintSettingsRefusal::Stale
    );

    let (_, version) = sheet_saved(store.change(
        staff,
        PrintSettingsCommand::SetSheetState {
            id,
            row_version: 2,
            state: RowState::Retired,
        },
    ));
    assert_eq!(store.sheet(id).unwrap().unwrap().state, RowState::Retired);
    assert_eq!(
        store.change(
            staff,
            PrintSettingsCommand::DeleteSheet {
                id,
                row_version: version,
            },
        ),
        Ok(PrintSettingsOutput::SheetDeleted(id))
    );
    assert_eq!(store.sheet(id).unwrap(), None);
    assert_eq!(
        refusal(store.change(
            staff,
            PrintSettingsCommand::DeleteSheet { id, row_version: 3 },
        )),
        PrintSettingsRefusal::UnknownSheet(id)
    );
}

#[test]
fn sheet_names_are_unique_within_a_kind_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let labels = factory(&store, FactorySheet::A4Labels65);
    let cards = factory(&store, FactorySheet::A4Cards10);
    let add = |kind, fields| store.change(staff, PrintSettingsCommand::AddSheet { kind, fields });
    sheet_saved(add(SheetKind::Labels, named(&labels, "Lombada")));
    assert_eq!(
        refusal(add(SheetKind::Labels, named(&labels, "LOMBADA"))),
        PrintSettingsRefusal::NameTaken
    );
    // A card sheet may share a label sheet's name.
    sheet_saved(add(SheetKind::Cards, named(&cards, "lombada")));
    // Renaming a sheet to its own name in other case is not a clash.
    let (id, _) = sheet_saved(add(SheetKind::Labels, named(&labels, "Registro")));
    sheet_saved(store.change(
        staff,
        PrintSettingsCommand::EditSheet {
            id,
            row_version: 1,
            fields: named(&labels, "REGISTRO"),
        },
    ));
}

#[test]
fn a_factory_sheet_keeps_its_fluent_name_until_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let sheet = factory(&store, FactorySheet::A4Labels65);
    sheet_saved(store.change(
        staff,
        PrintSettingsCommand::EditSheet {
            id: sheet.id,
            row_version: sheet.row_version,
            fields: named(&sheet, "Etiquetas da biblioteca"),
        },
    ));
    let renamed = store.sheet(sheet.id).unwrap().unwrap();
    assert_eq!(
        renamed.fields.name.as_deref(),
        Some("Etiquetas da biblioteca")
    );
    assert_eq!(renamed.factory, Some(FactorySheet::A4Labels65));
    // Clearing the name brings back the factory one (item 13).
    sheet_saved(store.change(
        staff,
        PrintSettingsCommand::EditSheet {
            id: sheet.id,
            row_version: renamed.row_version,
            fields: SheetFields {
                name: Some("  ".to_owned()),
                ..renamed.fields
            },
        },
    ));
    assert_eq!(store.sheet(sheet.id).unwrap().unwrap().fields.name, None);
    // A library sheet cannot go without one.
    assert_eq!(
        refusal(store.change(
            staff,
            PrintSettingsCommand::AddSheet {
                kind: SheetKind::Labels,
                fields: SheetFields {
                    name: None,
                    ..sheet.fields
                },
            },
        )),
        PrintSettingsRefusal::Invalid(vec![FieldProblem::NameMissing])
    );
}

#[test]
fn a_sheet_with_a_column_off_the_page_is_refused_with_its_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let sheet = factory(&store, FactorySheet::A4Labels65);
    let mut fields = named(&sheet, "Sete colunas");
    fields.geometry.columns = 7;
    assert_eq!(
        refusal(store.change(
            staff,
            PrintSettingsCommand::AddSheet {
                kind: SheetKind::Labels,
                fields,
            },
        )),
        PrintSettingsRefusal::Invalid(vec![FieldProblem::Geometry(SheetRefusal::StartsOffPage {
            axis: Axis::Across,
            overflow: um(38_300),
        })])
    );
    assert_eq!(store.sheets().unwrap().len(), 2);
}

#[test]
fn an_adjustment_named_by_a_sheet_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (adjustment_id, _) = adjustment_saved(store.change(
        staff,
        PrintSettingsCommand::AddAdjustment(adjustment(" Laser ")),
    ));
    let stored = store.adjustment(adjustment_id).unwrap().unwrap();
    assert_eq!(stored.fields.name, "Laser");
    assert_eq!(stored.fields.offset_down, um(-300));
    assert_eq!(
        refusal(store.change(
            staff,
            PrintSettingsCommand::AddAdjustment(adjustment("LASER"))
        )),
        PrintSettingsRefusal::NameTaken
    );

    let sheet = factory(&store, FactorySheet::A4Labels65);
    let fields = with_adjustment(&sheet.fields, Some(adjustment_id));
    sheet_saved(store.change(
        staff,
        edit_sheet(sheet.id, sheet.row_version, fields.clone()),
    ));
    assert_eq!(store.adjustment(adjustment_id).unwrap().unwrap().sheets, 1);
    assert_eq!(
        refusal(store.change(
            staff,
            PrintSettingsCommand::DeleteAdjustment {
                id: adjustment_id,
                row_version: 1,
            },
        )),
        PrintSettingsRefusal::AdjustmentInUse { sheets: 1 }
    );

    // Retired, it keeps working for the sheet that names it but is not newly chosen.
    adjustment_saved(store.change(
        staff,
        PrintSettingsCommand::SetAdjustmentState {
            id: adjustment_id,
            row_version: 1,
            state: RowState::Retired,
        },
    ));
    sheet_saved(store.change(
        staff,
        edit_sheet(sheet.id, sheet.row_version + 1, fields.clone()),
    ));
    let cards = factory(&store, FactorySheet::A4Cards10);
    assert_eq!(
        refusal(store.change(
            staff,
            edit_sheet(
                cards.id,
                cards.row_version,
                with_adjustment(&cards.fields, Some(adjustment_id))
            ),
        )),
        PrintSettingsRefusal::RetiredAdjustment(adjustment_id)
    );
    assert_eq!(
        refusal(store.change(
            staff,
            edit_sheet(
                cards.id,
                cards.row_version,
                with_adjustment(&cards.fields, Some(AdjustmentId(99)))
            ),
        )),
        PrintSettingsRefusal::UnknownAdjustment(AdjustmentId(99))
    );

    // Once no sheet names it, it can be deleted.
    sheet_saved(store.change(
        staff,
        edit_sheet(
            sheet.id,
            sheet.row_version + 2,
            with_adjustment(&fields, None),
        ),
    ));
    assert_eq!(
        store.change(
            staff,
            PrintSettingsCommand::DeleteAdjustment {
                id: adjustment_id,
                row_version: 2,
            },
        ),
        Ok(PrintSettingsOutput::AdjustmentDeleted(adjustment_id))
    );
    assert!(store.adjustments().unwrap().is_empty());
}

#[test]
fn an_adjustment_beyond_50_mm_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let mut fields = adjustment("Jato de tinta");
    fields.creep_down = um(-50_001);
    assert!(matches!(
        refusal(store.change(staff, PrintSettingsCommand::AddAdjustment(fields))),
        PrintSettingsRefusal::Invalid(problems) if problems.len() == 1
    ));
}

#[test]
fn changes_reach_the_audit_log() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (id, _) =
        adjustment_saved(store.change(staff, PrintSettingsCommand::AddAdjustment(adjustment("A"))));
    adjustment_saved(store.change(
        staff,
        PrintSettingsCommand::SetAdjustmentState {
            id,
            row_version: 1,
            state: RowState::Retired,
        },
    ));
    let kinds: Vec<String> = store
        .readers()
        .read(|connection| {
            let mut statement = connection
                .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'labels.%' ORDER BY seq")?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<_, rusqlite::Error>>()
        })
        .unwrap();
    assert_eq!(
        kinds,
        ["labels.add_adjustment", "labels.set_adjustment_state"]
    );
}
