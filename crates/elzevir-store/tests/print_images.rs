// SPDX-License-Identifier: GPL-3.0-or-later
//! Library images through the writer (docs/specs/circulation/patron-cards.md, items 7
//! to 10).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;
use std::io::Cursor;

use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::print_settings::{
    FieldProblem, ImageCommand, ImageFile, LibraryImageId, LibraryImageType, MAX_LIBRARY_IMAGES,
    PrintSettings, PrintSettingsCommand, PrintSettingsError, PrintSettingsOutput,
    PrintSettingsRefusal, RowState,
};
use elzevir_app::staff::{Permission, StaffId};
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

fn png(width: u32, height: u32) -> Vec<u8> {
    let picture: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(width, height);
    let mut bytes = Vec::new();
    picture
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .unwrap();
    bytes
}

fn file(width: u32, height: u32) -> ImageFile {
    ImageFile::read(png(width, height)).unwrap()
}

fn add(store: &ElzevirStore, staff: StaffId, name: &str) -> LibraryImageId {
    match store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Add {
                name: name.to_owned(),
                file: file(30, 20),
            }),
        )
        .unwrap()
    {
        PrintSettingsOutput::ImageSaved { id, row_version: 1 } => id,
        other => panic!("expected a saved image, got {other:?}"),
    }
}

fn refusal(result: Result<PrintSettingsOutput, PrintSettingsError>) -> PrintSettingsRefusal {
    match result {
        Err(PrintSettingsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn an_image_is_kept_as_uploaded_and_listed_without_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let logo = add(&store, staff, "  Logotipo ");
    let brasao = add(&store, staff, "brasão");
    let images = store.images().unwrap();
    let names: Vec<&str> = images.iter().map(|image| image.name.as_str()).collect();
    // By name without regard to case.
    assert_eq!(names, ["brasão", "Logotipo"]);
    let stored = store.image(logo).unwrap().unwrap();
    assert_eq!(stored.state, RowState::InUse);
    assert_eq!(stored.kind, LibraryImageType::Png);
    assert_eq!((stored.width, stored.height), (30, 20));
    let served = store.image_file(logo).unwrap().unwrap();
    assert_eq!(served.kind, LibraryImageType::Png);
    assert_eq!(served.bytes, png(30, 20));
    assert_eq!(stored.bytes, u32::try_from(served.bytes.len()).unwrap());
    assert!(
        store
            .image_file(LibraryImageId(brasao.0 + 1))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_name_is_unique_ignoring_case() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let logo = add(&store, staff, "Logotipo");
    let taken = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Add {
            name: "LOGOTIPO".to_owned(),
            file: file(2, 2),
        }),
    );
    assert_eq!(refusal(taken), PrintSettingsRefusal::NameTaken);
    // Letters beyond ASCII fold too.
    add(&store, staff, "Brasão");
    let accented = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Add {
            name: "BRASÃO".to_owned(),
            file: file(2, 2),
        }),
    );
    assert_eq!(refusal(accented), PrintSettingsRefusal::NameTaken);
    let other = add(&store, staff, "Assinatura");
    let renamed = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Edit {
            id: other,
            row_version: 1,
            name: "logotipo".to_owned(),
            file: None,
        }),
    );
    assert_eq!(refusal(renamed), PrintSettingsRefusal::NameTaken);
    // Its own name, in other letters, is fine.
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Edit {
                id: logo,
                row_version: 1,
                name: "LOGOTIPO".to_owned(),
                file: None,
            }),
        )
        .unwrap();
    let missing = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Add {
            name: " ".to_owned(),
            file: file(2, 2),
        }),
    );
    assert_eq!(
        refusal(missing),
        PrintSettingsRefusal::Invalid(vec![FieldProblem::NameMissing])
    );
}

#[test]
fn a_new_file_replaces_the_old_one_and_a_rename_keeps_it() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let logo = add(&store, staff, "Logotipo");
    let saved = store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Edit {
                id: logo,
                row_version: 1,
                name: "Logotipo novo".to_owned(),
                file: None,
            }),
        )
        .unwrap();
    assert_eq!(
        saved,
        PrintSettingsOutput::ImageSaved {
            id: logo,
            row_version: 2
        }
    );
    assert_eq!(store.image_file(logo).unwrap().unwrap().bytes, png(30, 20));
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Edit {
                id: logo,
                row_version: 2,
                name: "Logotipo novo".to_owned(),
                file: Some(file(7, 9)),
            }),
        )
        .unwrap();
    let stored = store.image(logo).unwrap().unwrap();
    assert_eq!((stored.width, stored.height, stored.row_version), (7, 9, 3));
    assert_eq!(store.image_file(logo).unwrap().unwrap().bytes, png(7, 9));
    let stale = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Edit {
            id: logo,
            row_version: 2,
            name: "Outro".to_owned(),
            file: None,
        }),
    );
    assert_eq!(refusal(stale), PrintSettingsRefusal::Stale);
}

#[test]
fn an_image_is_retired_brought_back_and_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let logo = add(&store, staff, "Logotipo");
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::SetState {
                id: logo,
                row_version: 1,
                state: RowState::Retired,
            }),
        )
        .unwrap();
    assert_eq!(store.image(logo).unwrap().unwrap().state, RowState::Retired);
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::SetState {
                id: logo,
                row_version: 2,
                state: RowState::InUse,
            }),
        )
        .unwrap();
    let stale = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Delete {
            id: logo,
            row_version: 2,
        }),
    );
    assert_eq!(refusal(stale), PrintSettingsRefusal::Stale);
    let deleted = store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Delete {
                id: logo,
                row_version: 3,
            }),
        )
        .unwrap();
    assert_eq!(deleted, PrintSettingsOutput::ImageDeleted(logo));
    assert!(store.image(logo).unwrap().is_none());
    let gone = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Delete {
            id: logo,
            row_version: 3,
        }),
    );
    assert_eq!(refusal(gone), PrintSettingsRefusal::UnknownImage(logo));
}

#[test]
fn a_library_keeps_at_most_fifty_images_retired_ones_included() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let first = add(&store, staff, "Imagem 0");
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::SetState {
                id: first,
                row_version: 1,
                state: RowState::Retired,
            }),
        )
        .unwrap();
    for number in 1..MAX_LIBRARY_IMAGES {
        add(&store, staff, &format!("Imagem {number}"));
    }
    let over = store.change(
        staff,
        PrintSettingsCommand::Image(ImageCommand::Add {
            name: "Mais uma".to_owned(),
            file: file(2, 2),
        }),
    );
    assert_eq!(refusal(over), PrintSettingsRefusal::TooManyImages);
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Delete {
                id: first,
                row_version: 2,
            }),
        )
        .unwrap();
    add(&store, staff, "Mais uma");
    assert_eq!(store.images().unwrap().len(), MAX_LIBRARY_IMAGES);
}

#[test]
fn the_audit_log_keeps_the_name_and_sizes_not_the_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let logo = add(&store, staff, "Logotipo");
    store
        .change(
            staff,
            PrintSettingsCommand::Image(ImageCommand::Edit {
                id: logo,
                row_version: 1,
                name: "Logotipo".to_owned(),
                file: Some(file(7, 9)),
            }),
        )
        .unwrap();
    drop(store);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut statement = db
        .prepare("SELECT kind, command FROM audit_log WHERE kind LIKE 'labels.%' ORDER BY seq")
        .unwrap();
    let rows: Vec<(String, String)> = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    let kinds: Vec<&str> = rows.iter().map(|(kind, _)| kind.as_str()).collect();
    assert_eq!(kinds, ["labels.add_image", "labels.edit_image"]);
    for (_, payload) in &rows {
        let value: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(value["name"], "Logotipo");
        assert_eq!(value["file"]["media_type"], "image/png");
        assert!(value["file"]["width"].is_u64());
        assert!(!payload.contains("IHDR") && !payload.contains("[137,80"));
    }
}
