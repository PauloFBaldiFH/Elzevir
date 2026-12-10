// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's name, logo and accent in the store (docs/specs/interface/appearance.md,
//! items 1 to 8).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::appearance::{
    Accent, AppearanceCommand, AppearanceError, AppearanceOutput, AppearanceRefusal,
    AppearanceSettings, LibraryName, LogoImage,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::content_images::{ImageBytes, ImageId, unused_before};
use elzevir_app::contents::{ContentCommand, ContentLibrary, ContentOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;

const ADMIN: StaffId = StaffId(1);
const CLERK: StaffId = StaffId(2);

fn institution() -> (tempfile::TempDir, ElzevirStore, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash)
         VALUES (1, 'ana', 'fixture'), (2, 'bia', 'fixture')",
    )
    .unwrap();
    for (staff, grant) in [
        (ADMIN, Permission::StaffInterface),
        (ADMIN, Permission::Administration),
        (CLERK, Permission::StaffInterface),
        (CLERK, Permission::NewsAndPages),
    ] {
        db.execute(
            "INSERT INTO staff_permissions VALUES (?1, ?2)",
            rusqlite::params![staff.0, grant.as_str()],
        )
        .unwrap();
    }
    (dir, store, db)
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

fn logo(tail: u8) -> LogoImage {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.push(tail);
    LogoImage::new(ImageBytes::new(bytes).unwrap()).unwrap()
}

fn set_logo(store: &ElzevirStore, tail: u8, second: i64) -> ImageId {
    let command = AppearanceCommand::SetLogo {
        image: logo(tail),
        author: ADMIN,
        at: at(second),
    };
    match AppearanceSettings::change(store, ADMIN, command).unwrap() {
        AppearanceOutput::Logo(id) => id,
        AppearanceOutput::Done => panic!("a logo answers its id"),
    }
}

fn forget(store: &ElzevirStore, now: Timestamp) -> usize {
    let command = ContentCommand::ForgetImages {
        uploaded_before: unused_before(now),
    };
    match store.submit(WriteCommand::Content(command)).unwrap().wait() {
        Ok(WriteOutput::Content(ContentOutput::Forgotten(removed))) => removed,
        other => panic!("expected a count, got {other:?}"),
    }
}

fn name(typed: &str) -> Option<LibraryName> {
    LibraryName::new(typed).unwrap()
}

#[test]
fn a_new_institution_has_no_name_no_logo_and_the_default_accent() {
    let (_dir, store, _db) = institution();
    let appearance = store.appearance().unwrap();
    assert_eq!(appearance.name, None);
    assert_eq!(appearance.logo, None);
    assert_eq!(appearance.accent, Accent::Teal);
}

#[test]
fn saving_needs_the_version_read_and_administration() {
    let (_dir, store, db) = institution();
    let read = store.appearance().unwrap();
    let save = |typed: &str, accent, row_version| AppearanceCommand::Save {
        name: name(typed),
        accent,
        row_version,
    };
    AppearanceSettings::change(
        &store,
        ADMIN,
        save(
            "Biblioteca Pública Exemplo",
            Accent::Indigo,
            read.row_version,
        ),
    )
    .unwrap();
    let saved = store.appearance().unwrap();
    assert_eq!(
        saved.name.as_ref().map(LibraryName::as_str),
        Some("Biblioteca Pública Exemplo")
    );
    assert_eq!(saved.accent, Accent::Indigo);
    // A second person who read the first version is refused (edge case 3).
    assert_eq!(
        AppearanceSettings::change(&store, ADMIN, save("Outra", Accent::Rose, read.row_version)),
        Err(AppearanceError::Refused(AppearanceRefusal::Stale))
    );
    // The news and pages permission is not enough (edge case 6).
    assert!(matches!(
        AppearanceSettings::change(&store, CLERK, save("", Accent::Teal, saved.row_version)),
        Err(AppearanceError::Unavailable(_))
    ));
    // An empty name brings Elzevir's name back (edge case 1).
    AppearanceSettings::change(&store, ADMIN, save("", Accent::Teal, saved.row_version)).unwrap();
    assert_eq!(store.appearance().unwrap().name, None);
    let kinds: Vec<String> = db
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'appearance.%' ORDER BY seq")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(kinds, ["appearance.save", "appearance.save"]);
}

#[test]
fn the_logo_is_kept_by_the_hourly_run_and_a_replaced_one_goes() {
    let (_dir, store, db) = institution();
    let first = set_logo(&store, 1, 0);
    assert_eq!(store.appearance().unwrap().logo, Some(first));
    assert!(store.image(first).unwrap().is_some());
    // Two days later no text mentions it, and it stays (edge case 4).
    assert_eq!(forget(&store, at(2 * 86_400)), 0);
    let second = set_logo(&store, 2, 2 * 86_400);
    assert_ne!(first, second);
    assert_eq!(forget(&store, at(2 * 86_400 + 60)), 1);
    assert!(store.image(first).unwrap().is_none());
    assert!(store.image(second).unwrap().is_some());
    // The audit keeps the image's digest and size, not its bytes.
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'appearance.logo' ORDER BY seq LIMIT 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(payload.contains("sha256") && !payload.contains("IHDR"));
    AppearanceSettings::change(&store, ADMIN, AppearanceCommand::RemoveLogo).unwrap();
    assert_eq!(store.appearance().unwrap().logo, None);
}

#[test]
fn the_switch_sets_the_name_and_leaves_the_rest() {
    let (_dir, store, _db) = institution();
    set_logo(&store, 1, 0);
    let before = store.appearance().unwrap();
    let koha = LibraryName::from_koha("Biblioteca<br>Exemplo").unwrap();
    store
        .submit(WriteCommand::Appearance(
            AppearanceCommand::MigrateKohaName(koha),
        ))
        .unwrap()
        .wait()
        .unwrap();
    let after = store.appearance().unwrap();
    assert_eq!(
        after.name.as_ref().map(LibraryName::as_str),
        Some("Biblioteca Exemplo")
    );
    assert_eq!(after.logo, before.logo);
    assert_eq!(after.accent, before.accent);
}
