// SPDX-License-Identifier: GPL-3.0-or-later
use rusqlite::types::Value;

use super::*;

/// Everything a database holds: its settings, its schema in order, and the rows of every
/// table, but for the scope that a migration draws at random.
fn contents(connection: &Connection) -> Vec<String> {
    let mut lines = Vec::new();
    for setting in [
        "user_version",
        "application_id",
        "journal_mode",
        "page_size",
        "encoding",
        "auto_vacuum",
        "page_count",
    ] {
        let value: Value = connection
            .query_row(&format!("PRAGMA {setting}"), [], |row| row.get(0))
            .unwrap();
        lines.push(format!("{setting} {value:?}"));
    }
    let mut schema = connection
        .prepare("SELECT type, name, coalesce(sql, '') FROM sqlite_schema ORDER BY rowid")
        .unwrap();
    let objects: Vec<(String, String, String)> = schema
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for (kind, name, sql) in objects {
        if kind == "table" {
            let columns = if name == "capture_institution" {
                "singleton"
            } else {
                "*"
            };
            let mut rows = connection
                .prepare(&format!("SELECT {columns} FROM \"{name}\""))
                .unwrap();
            let count = rows.column_count();
            let mut found = rows.query([]).unwrap();
            while let Some(row) = found.next().unwrap() {
                let values: Vec<Value> = (0..count).map(|at| row.get(at).unwrap()).collect();
                lines.push(format!("row of {name}: {values:?}"));
            }
        }
        lines.push(format!("{kind} {name}: {sql}"));
    }
    lines
}

fn scope(connection: &Connection) -> Vec<u8> {
    connection
        .query_row("SELECT scope FROM capture_institution", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn a_copy_is_the_database_that_the_migrations_create() {
    let dir = tempfile::tempdir().unwrap();
    let migrated = open_and_migrate(&dir.path().join("migrated.db")).unwrap();
    let folder = dir.path().join("ready");
    let copies: Vec<Connection> = ["one.db", "two.db"]
        .into_iter()
        .map(|name| {
            let path = dir.path().join(name);
            place_from(&folder, &path).unwrap();
            open_and_migrate(&path).unwrap()
        })
        .collect();

    let expected = contents(&migrated);
    assert!(expected.len() > 500, "the whole schema is compared");
    for copy in &copies {
        for (got, wanted) in contents(copy).iter().zip(&expected) {
            assert_eq!(got, wanted);
        }
        assert_eq!(contents(copy).len(), expected.len());
        assert_ne!(scope(copy), scope(&migrated));
    }
    assert_ne!(scope(&copies[0]), scope(&copies[1]));

    // Nothing is left behind but the databases and the logs of the open connections.
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with("-wal") && !name.ends_with("-shm"))
        .collect();
    names.sort();
    assert_eq!(names, ["migrated.db", "one.db", "ready", "two.db"]);
}

#[test]
fn a_database_that_exists_is_never_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    std::fs::write(&path, "").unwrap();
    place_from(&dir.path().join("ready"), &path).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    assert!(!dir.path().join("ready").exists());
}

#[test]
fn a_place_that_is_not_a_file_in_a_folder_is_left_to_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("ready");
    place_from(&ready, Path::new(":memory:")).unwrap();
    place_from(&ready, &dir.path().join("missing/elzevir.db")).unwrap();
    assert!(!ready.exists());
    assert!(!Path::new(":memory:").exists());
}
