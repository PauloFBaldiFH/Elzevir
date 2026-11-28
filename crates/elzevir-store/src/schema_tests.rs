// SPDX-License-Identifier: GPL-3.0-or-later
use super::*;

#[test]
fn migrations_apply_once_and_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    drop(open_writer(&path).unwrap());
    let connection = open_writer(&path).unwrap();
    let version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, latest_version());
    let mode: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn restore_preflight_accepts_legacy_and_current_images_and_refuses_future_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.sqlite");
    let original = Connection::open(&path).unwrap();
    original.execute_batch(MIGRATIONS.first().unwrap()).unwrap();
    original.pragma_update(None, "user_version", 1).unwrap();
    drop(original);
    assert_eq!(crate::inspect_snapshot(&path).unwrap().schema_version, 1);
    drop(open_writer(&path).unwrap());
    assert_eq!(
        crate::inspect_snapshot(&path).unwrap().schema_version,
        latest_version()
    );
    Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", latest_version() + 1)
        .unwrap();
    assert!(matches!(
        crate::inspect_snapshot(&path),
        Err(StoreError::SchemaTooNew { .. })
    ));
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let connection = open_writer(&path).unwrap();
    connection
        .pragma_update(None, "user_version", latest_version() + 1)
        .unwrap();
    drop(connection);
    assert!(matches!(
        open_writer(&path),
        Err(StoreError::SchemaTooNew { .. })
    ));
}
