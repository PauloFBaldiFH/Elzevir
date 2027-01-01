// SPDX-License-Identifier: GPL-3.0-or-later
//! Card designs through the writer (docs/specs/circulation/patron-cards.md, items 11 to
//! 22).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::io::Cursor;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patron_fields::{FieldChange, FieldKind, PatronFieldSpec};
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_app::print_settings::{
    CardDesignCommand, CardDesignFields, CardDesignId, FactoryCardDesign, FactorySheet,
    FieldProblem, ImageCommand, ImageFile, LibraryImageId, PrintSettings, PrintSettingsCommand,
    PrintSettingsError, PrintSettingsOutput, PrintSettingsRefusal, RowState, SheetId,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::card_design::{
    CardDesign, CardElement, CardPart, CardRefusal, ImageElement, Position, text,
};
use elzevir_domain::length::Length;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use image::{ImageBuffer, ImageFormat, Rgb};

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

fn png() -> ImageFile {
    let picture: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(4, 2);
    let mut bytes = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    ImageFile::read(bytes).unwrap()
}

fn change(
    store: &ElzevirStore,
    staff: StaffId,
    command: PrintSettingsCommand,
) -> Result<PrintSettingsOutput, PrintSettingsRefusal> {
    match store.change(staff, command) {
        Ok(output) => Ok(output),
        Err(PrintSettingsError::Refused(refusal)) => Err(refusal),
        Err(other) => panic!("storage failed: {other:?}"),
    }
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

fn fields(name: &str, design: CardDesign) -> CardDesignFields {
    CardDesignFields {
        name: Some(name.to_owned()),
        description: None,
        sheet: None,
        design,
    }
}

fn add(store: &ElzevirStore, staff: StaffId, fields: CardDesignFields) -> CardDesignId {
    match change(
        store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Add(Box::new(fields))),
    )
    .unwrap()
    {
        PrintSettingsOutput::CardDesignSaved { id, row_version: 1 } => id,
        other => panic!("expected a saved design, got {other:?}"),
    }
}

fn add_image(store: &ElzevirStore, staff: StaffId, name: &str) -> LibraryImageId {
    let command = PrintSettingsCommand::Image(ImageCommand::Add {
        name: name.to_owned(),
        file: png(),
    });
    match change(store, staff, command).unwrap() {
        PrintSettingsOutput::ImageSaved { id, .. } => id,
        other => panic!("expected a saved image, got {other:?}"),
    }
}

/// A design placing `image` after the new design's elements.
fn with_image(image: LibraryImageId) -> CardDesign {
    let mut design = CardDesign::new_default();
    design.elements.push(CardElement::Image(ImageElement {
        position: Position::micrometres(60_000, 3_000),
        image: image.0,
        height: Length::from_micrometres(10_000),
    }));
    design
}

#[test]
fn every_database_has_the_factory_patron_card() {
    let dir = tempfile::tempdir().unwrap();
    let (store, _) = open(&dir);
    let designs = store.card_designs().unwrap();
    let [card] = designs.as_slice() else {
        panic!("expected one design, got {designs:?}")
    };
    assert_eq!(card.factory, Some(FactoryCardDesign::PatronCard));
    assert_eq!(card.fields.name, None);
    assert_eq!(card.state, RowState::InUse);
    assert_eq!(card.fields.design, FactoryCardDesign::PatronCard.design());
    assert_eq!(
        card.fields.sheet,
        Some(sheet_of(&store, FactorySheet::A4Cards10))
    );
    // Its sheet is in use now, by the design and by the card printing defaults (item 45).
    let sheet = store
        .sheet(sheet_of(&store, FactorySheet::A4Cards10))
        .unwrap()
        .unwrap();
    assert_eq!(sheet.uses, 2);
    assert_eq!(card.uses, 1, "the card printing defaults name it");
}

#[test]
fn a_design_is_added_listed_renamed_retired_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let cards = sheet_of(&store, FactorySheet::A4Cards10);
    let id = add(
        &store,
        staff,
        CardDesignFields {
            description: Some("  Frente para a impressora de cartões ".to_owned()),
            sheet: Some(cards),
            ..fields(" Carteirinha infantil ", CardDesign::new_default())
        },
    );
    let stored = store.card_design(id).unwrap().unwrap();
    assert_eq!(stored.fields.name.as_deref(), Some("Carteirinha infantil"));
    assert_eq!(
        stored.fields.description.as_deref(),
        Some("Frente para a impressora de cartões")
    );
    assert_eq!(stored.fields.design, CardDesign::new_default());
    let names: Vec<Option<String>> = store
        .card_designs()
        .unwrap()
        .into_iter()
        .map(|design| design.fields.name)
        .collect();
    assert_eq!(names, [Some("Carteirinha infantil".to_owned()), None]);
    let renamed = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Edit {
            id,
            row_version: 1,
            fields: Box::new(fields("Carteirinha", CardDesign::factory_card())),
        }),
    );
    assert_eq!(
        renamed,
        Ok(PrintSettingsOutput::CardDesignSaved { id, row_version: 2 })
    );
    let stale = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::SetState {
            id,
            row_version: 1,
            state: RowState::Retired,
        }),
    );
    assert_eq!(stale, Err(PrintSettingsRefusal::Stale));
    change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::SetState {
            id,
            row_version: 2,
            state: RowState::Retired,
        }),
    )
    .unwrap();
    assert_eq!(
        store.card_design(id).unwrap().unwrap().state,
        RowState::Retired
    );
    let deleted = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Delete { id, row_version: 3 }),
    );
    assert_eq!(deleted, Ok(PrintSettingsOutput::CardDesignDeleted(id)));
    assert!(store.card_design(id).unwrap().is_none());
    let gone = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Delete { id, row_version: 3 }),
    );
    assert_eq!(gone, Err(PrintSettingsRefusal::UnknownCardDesign(id)));
}

#[test]
fn a_design_breaking_a_rule_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    add(&store, staff, fields("Brasão", CardDesign::new_default()));
    let add_command =
        |fields| PrintSettingsCommand::CardDesign(CardDesignCommand::Add(Box::new(fields)));
    let taken = change(
        &store,
        staff,
        add_command(fields("BRASÃO", CardDesign::new_default())),
    );
    assert_eq!(taken, Err(PrintSettingsRefusal::NameTaken));
    let empty = CardDesign {
        elements: Vec::new(),
        ..CardDesign::new_default()
    };
    let refused = change(&store, staff, add_command(fields("", empty)));
    assert_eq!(
        refused,
        Err(PrintSettingsRefusal::Invalid(vec![
            FieldProblem::NameMissing,
            FieldProblem::Card(CardRefusal::NoElements),
        ]))
    );
    let labels = sheet_of(&store, FactorySheet::A4Labels65);
    let on_labels = change(
        &store,
        staff,
        add_command(CardDesignFields {
            sheet: Some(labels),
            ..fields("Etiquetas", CardDesign::new_default())
        }),
    );
    assert_eq!(on_labels, Err(PrintSettingsRefusal::NotCardsSheet(labels)));
    let missing = change(
        &store,
        staff,
        add_command(fields("Sem imagem", with_image(LibraryImageId(99)))),
    );
    assert_eq!(
        missing,
        Err(PrintSettingsRefusal::UnknownImage(LibraryImageId(99)))
    );
}

#[test]
fn a_placed_image_is_in_use_and_a_retired_one_is_not_newly_placed() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let logo = add_image(&store, staff, "Logotipo");
    let id = add(&store, staff, fields("Com logotipo", with_image(logo)));
    let stored = store.image(logo).unwrap().unwrap();
    assert_eq!(stored.designs, 1);
    let delete = change(
        &store,
        staff,
        PrintSettingsCommand::Image(ImageCommand::Delete {
            id: logo,
            row_version: 1,
        }),
    );
    assert_eq!(delete, Err(PrintSettingsRefusal::ImageInUse { designs: 1 }));
    // Retiring keeps the design working: saving it again keeps the image.
    change(
        &store,
        staff,
        PrintSettingsCommand::Image(ImageCommand::SetState {
            id: logo,
            row_version: 1,
            state: RowState::Retired,
        }),
    )
    .unwrap();
    let saved = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Edit {
            id,
            row_version: 1,
            fields: Box::new(fields("Com logotipo", with_image(logo))),
        }),
    );
    assert!(saved.is_ok(), "{saved:?}");
    let newly = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Add(Box::new(fields(
            "Outra",
            with_image(logo),
        )))),
    );
    assert_eq!(newly, Err(PrintSettingsRefusal::RetiredImage(logo)));
    // Once no design places it, it goes.
    change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Delete { id, row_version: 2 }),
    )
    .unwrap();
    assert_eq!(store.image(logo).unwrap().unwrap().designs, 0);
    change(
        &store,
        staff,
        PrintSettingsCommand::Image(ImageCommand::Delete {
            id: logo,
            row_version: 2,
        }),
    )
    .unwrap();
}

#[test]
fn a_named_sheet_cannot_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let cards = sheet_of(&store, FactorySheet::A4Cards10);
    let sheet = store.sheet(cards).unwrap().unwrap();
    let delete = || {
        change(
            &store,
            staff,
            PrintSettingsCommand::DeleteSheet {
                id: cards,
                row_version: sheet.row_version,
            },
        )
    };
    assert_eq!(delete(), Err(PrintSettingsRefusal::CardPrintDefault));
    // Without the defaults naming it, the design still does.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE card_print_defaults SET sheet_id = NULL", [])
        .unwrap();
    assert_eq!(
        delete(),
        Err(PrintSettingsRefusal::SheetInUse { designs: 1 })
    );
}

#[test]
fn only_fields_printed_on_cards_are_parts() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let created = store
        .submit(WriteCommand::Patrons(PatronCommand::ChangeField(Box::new(
            FieldChange::Create(turma()),
        ))))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::Patrons(PatronOutput::FieldChanged(Some(field))) = created else {
        panic!("expected a field, got {created:?}")
    };
    let mut design = CardDesign::new_default();
    design.elements.push(CardElement::Text(text(
        CardPart::AdditionalField(field.0),
        8,
        Position::micrometres(3_000, 20_000),
    )));
    let command = || {
        PrintSettingsCommand::CardDesign(CardDesignCommand::Add(Box::new(fields(
            "Com turma",
            design.clone(),
        ))))
    };
    assert_eq!(
        change(&store, staff, command()),
        Err(PrintSettingsRefusal::FieldNotPrinted(field.0))
    );
    let field_change = |printed_on_cards| {
        store
            .submit(WriteCommand::Patrons(PatronCommand::ChangeField(Box::new(
                FieldChange::Update {
                    uncover: false,
                    field,
                    spec: PatronFieldSpec {
                        printed_on_cards,
                        ..turma()
                    },
                },
            ))))
            .unwrap()
            .wait()
    };
    field_change(true).unwrap();
    let designed = match change(&store, staff, command()).unwrap() {
        PrintSettingsOutput::CardDesignSaved { id, .. } => id,
        other => panic!("expected a saved design, got {other:?}"),
    };
    // While a design prints it, it stays printed and is not deleted.
    let off = field_change(false);
    assert!(
        matches!(
            off,
            Err(elzevir_store::CommandFailed::Rejected(
                elzevir_app::commands::WriteRefusal::Patrons(PatronRefusal::FieldPrintedOnCards {
                    designs: 1
                })
            ))
        ),
        "{off:?}"
    );
    let delete = store
        .submit(WriteCommand::Patrons(PatronCommand::ChangeField(Box::new(
            FieldChange::Delete(field),
        ))))
        .unwrap()
        .wait();
    assert!(delete.is_err(), "{delete:?}");
    change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::Delete {
            id: designed,
            row_version: 1,
        }),
    )
    .unwrap();
    field_change(false).unwrap();
}

fn turma() -> PatronFieldSpec {
    PatronFieldSpec {
        purpose: None,
        name: "Turma".to_owned(),
        kind: FieldKind::TEXT,
        repeatable: false,
        unique: false,
        required: false,
        categories: Vec::new(),
        opac_shown: false,
        searchable: false,
        printed_on_cards: false,
    }
}

#[test]
fn the_card_printing_defaults_guard_what_they_name() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let cards = sheet_of(&store, FactorySheet::A4Cards10);
    let factory = store.card_designs().unwrap()[0].id;
    let defaults = elzevir_app::card_batches::CardBatches::card_print_defaults(&store).unwrap();
    assert_eq!(
        (defaults.design, defaults.sheet),
        (Some(factory), Some(cards))
    );

    // The default design can be neither retired nor deleted, nor the default sheet retired.
    let factory_row = || {
        store
            .card_designs()
            .unwrap()
            .into_iter()
            .find(|design| design.id == factory)
            .unwrap()
    };
    let retire = |id: CardDesignId, row_version: i64| {
        change(
            &store,
            staff,
            PrintSettingsCommand::CardDesign(CardDesignCommand::SetState {
                id,
                row_version,
                state: RowState::Retired,
            }),
        )
    };
    let delete = |id: CardDesignId, row_version: i64| {
        change(
            &store,
            staff,
            PrintSettingsCommand::CardDesign(CardDesignCommand::Delete { id, row_version }),
        )
    };
    let version = factory_row().row_version;
    assert_eq!(
        retire(factory, version),
        Err(PrintSettingsRefusal::CardPrintDefault)
    );
    assert_eq!(
        delete(factory, version),
        Err(PrintSettingsRefusal::CardPrintDefault)
    );
    let sheet_version = store.sheet(cards).unwrap().unwrap().row_version;
    assert_eq!(
        change(
            &store,
            staff,
            PrintSettingsCommand::SetSheetState {
                id: cards,
                row_version: sheet_version,
                state: RowState::Retired,
            },
        ),
        Err(PrintSettingsRefusal::CardPrintDefault)
    );
}

#[test]
fn a_new_card_printing_default_exists_is_in_use_and_prints_on_cards() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let cards = sheet_of(&store, FactorySheet::A4Cards10);
    let labels = sheet_of(&store, FactorySheet::A4Labels65);
    let factory = store.card_designs().unwrap()[0].id;
    let factory_row = || {
        store
            .card_designs()
            .unwrap()
            .into_iter()
            .find(|design| design.id == factory)
            .unwrap()
    };
    let retire = |id: CardDesignId, row_version: i64| {
        change(
            &store,
            staff,
            PrintSettingsCommand::CardDesign(CardDesignCommand::SetState {
                id,
                row_version,
                state: RowState::Retired,
            }),
        )
    };
    let set = |design: CardDesignId, sheet: SheetId| {
        change(
            &store,
            staff,
            PrintSettingsCommand::SetCardPrintDefaults { design, sheet },
        )
    };
    assert_eq!(
        set(CardDesignId(999), cards),
        Err(PrintSettingsRefusal::UnknownCardDesign(CardDesignId(999)))
    );
    assert_eq!(
        set(factory, labels),
        Err(PrintSettingsRefusal::NotCardsSheet(labels))
    );
    assert_eq!(
        set(factory, SheetId(999)),
        Err(PrintSettingsRefusal::UnknownSheet(SheetId(999)))
    );
    let school = add(&store, staff, fields("Escola", CardDesign::new_default()));
    retire(school, 1).unwrap();
    assert_eq!(
        set(school, cards),
        Err(PrintSettingsRefusal::RetiredCardDesign(school))
    );
    let restored = change(
        &store,
        staff,
        PrintSettingsCommand::CardDesign(CardDesignCommand::SetState {
            id: school,
            row_version: 2,
            state: RowState::InUse,
        }),
    );
    assert!(restored.is_ok());

    assert_eq!(set(school, cards), Ok(PrintSettingsOutput::DefaultsSaved));
    let defaults = elzevir_app::card_batches::CardBatches::card_print_defaults(&store).unwrap();
    assert_eq!(defaults.design, Some(school));
    // The factory design is free again, and the new default counts the use.
    assert_eq!(factory_row().uses, 0);
    assert!(retire(factory, factory_row().row_version).is_ok());
    assert_eq!(
        retire(school, 3),
        Err(PrintSettingsRefusal::CardPrintDefault)
    );
}
