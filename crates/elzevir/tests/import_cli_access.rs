// SPDX-License-Identifier: GPL-3.0-or-later
//! The CLI applies Staff's mixed-source access rule to existing staff accounts.
#![expect(
    clippy::unwrap_used,
    reason = "test fixtures, CLI processes and database setup must succeed"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

/// Every permission Staff requires to inventory mixed sources.
const MIXED: [&str; 4] = [
    "staff_interface",
    "cataloguing",
    "edit_patrons",
    "operate_desk",
];

fn command(data: &Path, operator: &str, step: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_elzevir"));
    command
        .args(["import", step, "--data-dir"])
        .arg(data)
        .args(["--operator", operator]);
    command
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn refusal(output: &Output) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("inaccessible batch"),
        "{output:?}"
    );
}

/// Two fictional tab-separated members, outside the data directory.
fn members(sources: &Path) -> [PathBuf; 2] {
    let first = sources.join("one.tsv");
    let second = sources.join("two.tsv");
    fs::write(&first, b"card\tname\n0001\tAna Example\n").unwrap();
    fs::write(&second, b"card\tbarcode\n0001\tB-1\n").unwrap();
    [first, second]
}

fn stage_set(data: &Path, operator: &str, files: &[PathBuf]) -> Output {
    command(data, operator, "stage-set")
        .args(["--origin", "branch-a"])
        .args(files)
        .output()
        .unwrap()
}

fn inspect(data: &Path, operator: &str, id: &str, sha256: &str, reader: &str) -> Output {
    command(data, operator, "inspect")
        .args([id, "1", "--sha256", sha256, "--reader", reader])
        .output()
        .unwrap()
}

/// Creates staff account `id` with `permissions`, disabled or not.
fn staff_account(data: &Path, id: i64, permissions: &[&str], disabled: bool) {
    drop(
        ElzevirStore::open(
            &data.join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap(),
    );
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.execute(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (?1, ?2, 'x')",
        rusqlite::params![id, format!("cli-{id}")],
    )
    .unwrap();
    for permission in permissions {
        db.execute(
            "INSERT INTO staff_permissions VALUES (?1, ?2)",
            rusqlite::params![id, permission],
        )
        .unwrap();
    }
    if disabled {
        db.execute("INSERT INTO disabled_staff VALUES (?1)", [id])
            .unwrap();
    }
}

#[test]
fn cli_source_sets_refuse_an_account_without_the_staff_permissions() {
    let (data, sources) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let files = members(sources.path());
    // No database yet: no accounts, so the operator is local and keeps access.
    let staged = success(stage_set(data.path(), "7", &files));
    let id = staged.split_whitespace().nth(1).unwrap();
    let preview = success(
        command(data.path(), "7", "preview")
            .arg(id)
            .output()
            .unwrap(),
    );
    let manifest: serde_json::Value =
        serde_json::from_str(preview.lines().nth(1).unwrap()).unwrap();
    let sha256 = manifest["members"][0]["sha256"]
        .as_str()
        .unwrap()
        .to_owned();
    // Staging, column inspection and key inspection are the three paths (B-03).
    for reader in ["columns-tsv", "keys-tsv"] {
        success(inspect(data.path(), "7", id, &sha256, reader));
    }

    // Staff hides source sets from this account (no patrons or circulation).
    staff_account(data.path(), 7, &["staff_interface", "cataloguing"], false);
    refusal(
        &command(data.path(), "7", "preview")
            .arg(id)
            .output()
            .unwrap(),
    );
    for reader in ["columns-tsv", "keys-tsv"] {
        refusal(&inspect(data.path(), "7", id, &sha256, reader));
    }
    refusal(&stage_set(data.path(), "7", &files));
}

#[test]
fn cli_source_sets_refuse_a_disabled_account_and_keep_local_operators() {
    let (data, sources) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let files = members(sources.path());
    staff_account(data.path(), 7, &MIXED, true);
    staff_account(data.path(), 8, &MIXED, false);
    refusal(&stage_set(data.path(), "7", &files));
    success(stage_set(data.path(), "8", &files));
    // An ID with no staff account is a local operator, as for CLI registrations.
    success(stage_set(data.path(), "9", &files));
}

/// W1-10: the Q7 `mysqldump` file, with patron tables, is inventoried as it is by an
/// account with mixed-source access, and an account with cataloguing alone cannot
/// stage it (B-04).
#[test]
fn cli_inventories_the_q7_mysqldump_only_with_mixed_source_access() {
    let data = tempfile::tempdir().unwrap();
    let dump = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/schema-discovery/tramavelho-q7/input/dump.sql");
    staff_account(data.path(), 7, &["staff_interface", "cataloguing"], false);
    staff_account(data.path(), 8, &MIXED, false);
    refusal(&stage_set(data.path(), "7", std::slice::from_ref(&dump)));

    let staged = success(stage_set(data.path(), "8", &[dump]));
    let id = staged.split_whitespace().nth(1).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(staged.lines().nth(1).unwrap()).unwrap();
    let sha256 = manifest["members"][0]["sha256"].as_str().unwrap();
    let report: serde_json::Value = serde_json::from_str(&success(inspect(
        data.path(),
        "8",
        id,
        sha256,
        "sql-values",
    )))
    .unwrap();
    let tables = report["report"]["tables"].as_object().unwrap();
    assert_eq!(tables.len(), 9);
    let rows: u64 = tables.values().map(|t| t["rows"].as_u64().unwrap()).sum();
    assert_eq!(rows, 7150);
}

/// Who made the only import of `data`, as its register says.
fn importer(data: &Path) -> Option<i64> {
    let db = rusqlite::Connection::open(data.join("elzevir.db")).unwrap();
    db.query_row(
        "SELECT a.actor FROM audit_log a WHERE a.kind = 'catalog.open_import' ORDER BY a.seq LIMIT 1",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

/// One fictional record, in ISO 2709.
fn one_record(sources: &Path) -> PathBuf {
    let path = sources.join("one.mrc");
    fs::write(
        &path,
        b"00055nam a2200037   4500245001700000\x1e10\x1faLivro avulso\x1e\x1d",
    )
    .unwrap();
    path
}

#[test]
fn the_direct_import_says_its_author_when_one_is_given() {
    for operator in [Some(7), None] {
        let (data, sources) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        staff_account(data.path(), 7, &["staff_interface", "cataloguing"], false);
        let mut import = Command::new(env!("CARGO_BIN_EXE_elzevir"));
        import.args(["import", "--data-dir"]).arg(data.path());
        if let Some(operator) = operator {
            import.args(["--operator", &operator.to_string()]);
        }
        let said = success(import.arg(one_record(sources.path())).output().unwrap());
        assert_eq!(said.contains("without its author"), operator.is_none());
        assert_eq!(importer(data.path()), operator);
    }
}

#[test]
fn the_direct_import_refuses_an_author_who_may_not_catalog() {
    let (data, sources) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    staff_account(data.path(), 7, &["staff_interface"], false);
    let output = Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(["import", "--data-dir"])
        .arg(data.path())
        .args(["--operator", "7"])
        .arg(one_record(sources.path()))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let db = rusqlite::Connection::open(data.path().join("elzevir.db")).unwrap();
    let stored: i64 = db
        .query_row("SELECT count(*) FROM instances", [], |row| row.get(0))
        .unwrap();
    assert_eq!(stored, 0);
}
