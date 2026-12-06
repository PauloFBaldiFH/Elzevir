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

#[test]
fn migration_108_gives_news_and_pages_to_whoever_administers() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 107, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 107, 108, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted(
            "SELECT staff_id FROM staff_permissions WHERE permission = 'news_and_pages'
             ORDER BY staff_id"
        ),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions
             WHERE permission = 'news_and_pages' ORDER BY profile_id"
        ),
        [1]
    );
}

#[test]
fn migration_116_gives_purchase_suggestions_to_whoever_administers() {
    let mut connection = Connection::open_in_memory().unwrap();
    migrate_range(&mut connection, 0, 60, true).unwrap();
    migrate_range(&mut connection, 60, 115, false).unwrap();
    connection
        .execute_batch(
            "INSERT INTO staff_accounts (id, login, password_hash) VALUES
                 (1, 'admin', ''), (2, 'desk', '');
             INSERT INTO staff_permissions (staff_id, permission) VALUES
                 (1, 'staff_interface'), (1, 'administration'),
                 (2, 'staff_interface'), (2, 'circulation');
             INSERT INTO staff_profiles (id, name) VALUES (1, 'Direção'), (2, 'Balcão');
             INSERT INTO staff_profile_permissions (profile_id, permission) VALUES
                 (1, 'administration'), (2, 'circulation');",
        )
        .unwrap();
    migrate_range(&mut connection, 115, 116, false).unwrap();
    let granted = |sql: &str| -> Vec<i64> {
        let mut statement = connection.prepare(sql).unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(
        granted("SELECT staff_id FROM staff_permissions WHERE permission = 'purchase_suggestions'"),
        [1]
    );
    assert_eq!(
        granted(
            "SELECT profile_id FROM staff_profile_permissions
             WHERE permission = 'purchase_suggestions'"
        ),
        [1]
    );
}
