// SPDX-License-Identifier: GPL-3.0-or-later
//! Label designs through the writer (docs/specs/catalog/labels.md, items 32 to 38).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::print_settings::{
    DesignFields, DesignId, FactoryDesign, FactorySheet, FieldProblem, PrintSettings,
    PrintSettingsCommand, PrintSettingsError, PrintSettingsOutput, PrintSettingsRefusal, RowState,
    SheetFields, SheetId,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::label_design::{Design, DesignRefusal};
use elzevir_domain::print_sheet::SheetKind;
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

fn sheet_of(store: &ElzevirStore, which: FactorySheet) -> SheetId {
    store
        .sheets()
        .unwrap()
        .into_iter()
        .find(|sheet| sheet.factory == Some(which))
        .unwrap()
        .id
}

fn fields(name: &str, sheet: Option<SheetId>) -> DesignFields {
    DesignFields {
        name: Some(name.to_owned()),
        description: None,
        sheet,
        design: Design::new_default(),
    }
}

fn change(
    store: &ElzevirStore,
    staff: StaffId,
    command: PrintSettingsCommand,
) -> Result<PrintSettingsOutput, PrintSettingsError> {
    store.change(staff, command)
}

fn add(store: &ElzevirStore, staff: StaffId, fields: DesignFields) -> (DesignId, i64) {
    match change(
        store,
        staff,
        PrintSettingsCommand::AddDesign(Box::new(fields)),
    )
    .unwrap()
    {
        PrintSettingsOutput::DesignSaved { id, row_version } => (id, row_version),
        other => panic!("expected a design, got {other:?}"),
    }
}

fn refusal(result: Result<PrintSettingsOutput, PrintSettingsError>) -> PrintSettingsRefusal {
    match result {
        Err(PrintSettingsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn every_database_has_the_factory_spine_design() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = open(&dir);
    let designs = store.designs().unwrap();
    assert_eq!(designs.len(), 1);
    let spine = &designs[0];
    assert_eq!(spine.factory, Some(FactoryDesign::Spine));
    assert_eq!(spine.fields.name, None);
    assert_eq!(spine.fields.design, FactoryDesign::Spine.design());
    assert_eq!(
        spine.fields.sheet,
        Some(sheet_of(&store, FactorySheet::A4Labels65))
    );
    assert_eq!(spine.state, RowState::InUse);
    // The factory sheet counts the design that names it and the printing defaults (item 65).
    let sheet = store
        .sheet(sheet_of(&store, FactorySheet::A4Labels65))
        .unwrap()
        .unwrap();
    assert_eq!(sheet.uses, 2);
}

#[test]
fn a_design_is_added_edited_retired_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let (id, version) = add(&store, staff, fields("  Código de barras  ", None));
    let stored = store.design(id).unwrap().unwrap();
    assert_eq!(stored.fields.name.as_deref(), Some("Código de barras"));
    assert_eq!(stored.fields.design, Design::new_default());
    let edited = DesignFields {
        description: Some("Para a seção infantil".to_owned()),
        design: Design::factory_spine(),
        ..fields("Código de barras", None)
    };
    change(
        &store,
        staff,
        PrintSettingsCommand::EditDesign {
            id,
            row_version: version,
            fields: Box::new(edited.clone()),
        },
    )
    .unwrap();
    assert_eq!(store.design(id).unwrap().unwrap().fields, edited);
    // A stale version is refused.
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::SetDesignState {
                id,
                row_version: version,
                state: RowState::Retired,
            },
        )),
        PrintSettingsRefusal::Stale
    );
    change(
        &store,
        staff,
        PrintSettingsCommand::SetDesignState {
            id,
            row_version: version + 1,
            state: RowState::Retired,
        },
    )
    .unwrap();
    assert_eq!(store.design(id).unwrap().unwrap().state, RowState::Retired);
    change(
        &store,
        staff,
        PrintSettingsCommand::DeleteDesign {
            id,
            row_version: version + 2,
        },
    )
    .unwrap();
    assert_eq!(store.design(id).unwrap(), None);
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::DeleteDesign { id, row_version: 3 },
        )),
        PrintSettingsRefusal::UnknownDesign(id)
    );
}

#[test]
fn names_are_unique_ignoring_case_and_the_rules_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    add(&store, staff, fields("Lombada infantil", None));
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::AddDesign(Box::new(fields("LOMBADA INFANTIL", None))),
        )),
        PrintSettingsRefusal::NameTaken
    );
    let broken = DesignFields {
        name: Some(String::new()),
        design: Design {
            elements: Vec::new(),
            arrangement: elzevir_domain::label_design::Arrangement::TextOnly,
            ..Design::new_default()
        },
        ..fields("x", None)
    };
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::AddDesign(Box::new(broken)),
        )),
        PrintSettingsRefusal::Invalid(vec![
            FieldProblem::NameMissing,
            FieldProblem::Design(DesignRefusal::NoElements),
        ])
    );
}

#[test]
fn the_preferred_sheet_is_a_labels_sheet_in_use_and_keeps_its_designs() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let cards = sheet_of(&store, FactorySheet::A4Cards10);
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::AddDesign(Box::new(fields("Cartão", Some(cards)))),
        )),
        PrintSettingsRefusal::NotLabelsSheet(cards)
    );
    // The factory sheet is a printing default (item 65), so a library sheet shows the rule.
    let factory = store
        .sheet(sheet_of(&store, FactorySheet::A4Labels65))
        .unwrap()
        .unwrap();
    let PrintSettingsOutput::SheetSaved { id: labels, .. } = change(
        &store,
        staff,
        PrintSettingsCommand::AddSheet {
            kind: SheetKind::Labels,
            fields: SheetFields {
                name: Some("Folha da biblioteca".to_owned()),
                ..factory.fields.clone()
            },
        },
    )
    .unwrap() else {
        panic!("expected a sheet")
    };
    let (id, version) = add(&store, staff, fields("Tombo", Some(labels)));
    // A design names the sheet, so it cannot be deleted.
    let sheet = store.sheet(labels).unwrap().unwrap();
    assert_eq!(sheet.uses, 1);
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::DeleteSheet {
                id: labels,
                row_version: sheet.row_version,
            },
        )),
        PrintSettingsRefusal::SheetInUse { designs: 1 }
    );
    // Retired, it keeps working for the design that names it, and is not newly chosen.
    change(
        &store,
        staff,
        PrintSettingsCommand::SetSheetState {
            id: labels,
            row_version: sheet.row_version,
            state: RowState::Retired,
        },
    )
    .unwrap();
    change(
        &store,
        staff,
        PrintSettingsCommand::EditDesign {
            id,
            row_version: version,
            fields: Box::new(fields("Tombo do acervo", Some(labels))),
        },
    )
    .unwrap();
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::AddDesign(Box::new(fields("Outra", Some(labels)))),
        )),
        PrintSettingsRefusal::RetiredSheet(labels)
    );
    let missing = SheetId(999);
    assert_eq!(
        refusal(change(
            &store,
            staff,
            PrintSettingsCommand::AddDesign(Box::new(fields("Nenhuma", Some(missing)))),
        )),
        PrintSettingsRefusal::UnknownSheet(missing)
    );
    // A labels sheet the library adds works as well.
    let factory = store
        .sheet(sheet_of(&store, FactorySheet::A4Labels65))
        .unwrap()
        .unwrap();
    let added = change(
        &store,
        staff,
        PrintSettingsCommand::AddSheet {
            kind: SheetKind::Labels,
            fields: SheetFields {
                name: Some("Rolo térmico".to_owned()),
                ..factory.fields
            },
        },
    )
    .unwrap();
    let PrintSettingsOutput::SheetSaved { id: roll, .. } = added else {
        panic!("expected a sheet, got {added:?}")
    };
    add(&store, staff, fields("Rolo", Some(roll)));
}

#[test]
fn the_factory_design_keeps_its_fluent_name_until_renamed() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let spine = store.designs().unwrap().remove(0);
    let unnamed = DesignFields {
        name: None,
        ..spine.fields.clone()
    };
    change(
        &store,
        staff,
        PrintSettingsCommand::EditDesign {
            id: spine.id,
            row_version: spine.row_version,
            fields: Box::new(unnamed),
        },
    )
    .unwrap();
    assert_eq!(store.design(spine.id).unwrap().unwrap().fields.name, None);
}
