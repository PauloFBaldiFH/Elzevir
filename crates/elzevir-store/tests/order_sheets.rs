// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's column models of the baskets' spreadsheets, through the writer
//! (docs/specs/acquisitions/order-sheets.md, items 7 and 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::order_lines::{
    LineChangeRefusal, LineCommand, LineOutput, LinesError, OrderLines,
};
use elzevir_app::order_sheets::{
    ModelColumn, SheetColumn, SheetFormat, SheetModel, SheetModelChange, SheetModelId,
    SheetModelRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn account(store: &ElzevirStore, login: &str, permission: Permission) -> StaffId {
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: login.to_owned(),
            password_hash: String::new(),
            permissions: [Permission::StaffInterface, permission].into(),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    staff
}

fn model(name: &str, columns: &[(SheetColumn, Option<&str>)]) -> SheetModel {
    SheetModel {
        name: name.to_owned(),
        format: SheetFormat::Ods,
        columns: columns
            .iter()
            .map(|(column, heading)| ModelColumn {
                column: *column,
                heading: heading.map(str::to_owned),
            })
            .collect(),
    }
}

fn change(
    store: &ElzevirStore,
    actor: StaffId,
    change: SheetModelChange,
) -> Result<LineOutput, LinesError> {
    store.change_lines(actor, LineCommand::ChangeSheetModel(change))
}

fn refusal(result: Result<LineOutput, LinesError>) -> SheetModelRefusal {
    match result {
        Err(LinesError::Refused(LineChangeRefusal::SheetModel(refusal))) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn models_are_added_changed_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let buyer = account(&store, "compras", Permission::Orders);
    let clerk = account(&store, "fornecedores", Permission::Vendors);
    assert!(store.sheet_models().unwrap().is_empty());

    let columns = [
        (SheetColumn::Isbn, None),
        (SheetColumn::Quantity, Some(" Qtde ")),
    ];
    for name in ["Setor de compras", " Édital "] {
        let added = change(&store, buyer, SheetModelChange::Add(model(name, &columns)));
        assert_eq!(added.unwrap(), LineOutput::SheetModelChanged);
    }
    let stored = store.sheet_models().unwrap();
    let kept = model(
        "Setor de compras",
        &[
            (SheetColumn::Isbn, None),
            (SheetColumn::Quantity, Some("Qtde")),
        ],
    );
    // "Édital" is among the names with E (docs/specs/interface/names.md, item 2).
    assert_eq!(stored[0].model.name, "Édital");
    assert_eq!((stored[1].model.clone(), stored[1].row_version), (kept, 1));

    let add = |name, columns| SheetModelChange::Add(model(name, columns));
    assert_eq!(
        refusal(change(&store, buyer, add("ÉDITAL", &columns))),
        SheetModelRefusal::NameTaken,
        "case folded beyond ASCII"
    );
    assert_eq!(
        refusal(change(&store, buyer, add("Vazio", &[]))),
        SheetModelRefusal::NoColumns
    );
    assert!(
        matches!(
            change(&store, clerk, add("Outro", &columns)),
            Err(LinesError::Unavailable(_))
        ),
        "staff who do not work with baskets keep no models"
    );

    let id = stored[1].id;
    let edit = |row_version, name| SheetModelChange::Edit {
        id,
        row_version,
        model: model(name, &[(SheetColumn::Title, None)]),
    };
    change(&store, buyer, edit(1, "setor de compras")).unwrap();
    assert_eq!(
        refusal(change(&store, buyer, edit(1, "Compras"))),
        SheetModelRefusal::Stale
    );
    assert_eq!(
        refusal(change(&store, buyer, edit(2, "édital"))),
        SheetModelRefusal::NameTaken
    );
    let delete = |id, row_version| SheetModelChange::Delete { id, row_version };
    assert_eq!(
        refusal(change(&store, buyer, delete(id, 1))),
        SheetModelRefusal::Stale
    );
    change(&store, buyer, delete(id, 2)).unwrap();
    assert_eq!(
        refusal(change(&store, buyer, delete(id, 2))),
        SheetModelRefusal::Unknown
    );
    assert_eq!(
        refusal(change(&store, buyer, delete(SheetModelId(99), 1))),
        SheetModelRefusal::Unknown
    );

    // A column of a later version is left out, never an error (edge case 3).
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE order_sheet_models SET columns = '[[\"later\",null],[\"title\",\"Obra\"]]'",
            [],
        )
        .unwrap();
    let read = store.sheet_models().unwrap();
    assert_eq!(
        read[0].model.columns,
        model("", &[(SheetColumn::Title, Some("Obra"))]).columns
    );
}
