// SPDX-License-Identifier: GPL-3.0-or-later
//! The declaration of personal data against the migrated schema, the patron's data export and
//! the anonymization (docs/specs/circulation/lgpd.md, items 22 to 27; evolution roadmap item
//! W2-09), with a fictitious patron.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_data::personal_data::{ANONYMOUS_TABLES, Anonymized, PERSONAL_TABLES, PersonalTable};
use elzevir_domain::patron::{Cpf, Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;
use serde_json::Value;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with one patron whose every personal column holds something.
fn library() -> (tempfile::TempDir, ElzevirStore, PatronId) {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B1".to_owned(),
            name: "Central".to_owned(),
        }])),
    );
    let central = store.codes().unwrap().branches.first().unwrap().id;
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    ) else {
        panic!("no category");
    };
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "0042".to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: Some("Zebedeu".to_owned()),
            preferred_name: None,
            second_email: None,
            external_id: None,
            cpf: Some(Cpf::parse("52998224725").unwrap()),
            date_of_birth: Some(date(1990, 5, 1)),
            email: Some("zebedeu@example.org".to_owned()),
            phone: Some("1133334444".to_owned()),
            mobile_number: None,
            address: Some("Rua das Acácias, 1".to_owned()),
            branch: central,
            category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: Some("Prefere atendimento pela manhã".to_owned()),
            reading_history: ReadingHistory::Kept,
            extra: Vec::new(),
        }))),
    ) else {
        panic!("no patron");
    };
    // Rows the declaration's own treatments act on, written beside the writer as a fixture.
    connection(&dir)
        .execute_batch(&format!(
            "UPDATE patrons SET mobile_number = '+5511999998888', password_hash = 'hash'
                 WHERE id = {id};
             INSERT INTO telegram_links VALUES ({id}, '+5511999998888', 77, '2026-12-01');
             INSERT INTO sign_in_providers (name, issuer, client_id, domains, own_network)
                 VALUES ('Fictícia', 'https://login.example.edu', 'library', '', 0);
             INSERT INTO patron_sign_in_links VALUES (1, 'subject-of-ana', {id}, '2026-12-01');
             INSERT INTO patron_former_cards VALUES ('0041', {id}, '2026-11-01');
             INSERT INTO patron_detail_requests VALUES ({id}, '{{\"email\":\"z@example.org\"}}', 1);
             INSERT INTO patron_erasure_requests (patron_id, asked_at, answered_at, answer)
                 VALUES ({id}, 1, 2, 'Falta devolver um livro');
             INSERT INTO patron_password_recovery VALUES ({id}, 'key', 1, 2);
             INSERT INTO due_notice_preferences (patron_id, kind, digest) VALUES ({id}, 'DUE', 0);
             INSERT INTO patron_origins VALUES ('sheet', 'Escola', 'E-77', {id}, 'digest', 1);
             INSERT INTO patron_guarantors (guarantee_id, name, relationship)
                 VALUES ({id}, 'Maria Quintanilha', 'mother');
             INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, day,
                                  created_at)
                 VALUES ({id}, 'DUE', {branch}, 'email', 'zebedeu@example.org', '2026-12-01',
                         '2026-12-01T10:00:00Z');
             INSERT INTO suggestions (patron_id, title, note, status, suggested_on)
                 VALUES ({id}, 'Um título', 'Nas palavras do leitor', 'pending', '2026-12-01');",
            id = patron.0,
            branch = central.0,
        ))
        .unwrap();
    (dir, store, patron)
}

fn connection(dir: &tempfile::TempDir) -> Connection {
    Connection::open(dir.path().join("elzevir.db")).unwrap()
}

fn strings(connection: &Connection, sql: &str) -> Vec<String> {
    let mut statement = connection.prepare(sql).unwrap();
    statement
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

fn declared(table: &str) -> Option<&'static PersonalTable> {
    PERSONAL_TABLES.iter().find(|entry| entry.table == table)
}

/// Item 23: a table whose column references patrons and that the declaration does not name
/// fails here, so a new table of patron data cannot go unnoticed; the links named are the
/// foreign keys.
#[test]
fn every_table_that_references_patrons_is_declared() {
    let (dir, _store, _patron) = library();
    let connection = connection(&dir);
    let tables = strings(
        &connection,
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
    );
    let mut undeclared = Vec::new();
    for table in tables {
        let links: BTreeSet<String> = strings(
            &connection,
            &format!("SELECT \"from\" FROM pragma_foreign_key_list('{table}') WHERE \"table\" = 'patrons'"),
        )
        .into_iter()
        .collect();
        if links.is_empty() {
            continue;
        }
        match declared(&table) {
            Some(entry) => assert_eq!(
                entry
                    .links
                    .iter()
                    .map(|link| (*link).to_owned())
                    .collect::<BTreeSet<_>>(),
                links,
                "the links of `{table}`"
            ),
            None => undeclared.push(table),
        }
    }
    assert!(undeclared.is_empty(), "undeclared tables: {undeclared:?}");
}

/// Item 23: every column of a declared table is either personal or other, so a column added
/// later fails here until someone says which it is.
#[test]
fn every_column_of_a_declared_table_is_classified() {
    let (dir, _store, _patron) = library();
    let connection = connection(&dir);
    for entry in PERSONAL_TABLES {
        let schema: BTreeSet<String> = strings(
            &connection,
            &format!("SELECT name FROM pragma_table_info('{}')", entry.table),
        )
        .into_iter()
        .collect();
        let declared: BTreeSet<String> = entry.columns().map(str::to_owned).collect();
        assert_eq!(declared, schema, "the columns of `{}`", entry.table);
    }
}

/// Item 27a: a table declared without personal data has exactly the columns that were
/// judged, and no link to anything.
#[test]
fn a_table_without_personal_data_has_only_the_columns_judged() {
    let (dir, _store, _patron) = library();
    let connection = connection(&dir);
    for entry in ANONYMOUS_TABLES {
        let columns = strings(
            &connection,
            &format!("SELECT name FROM pragma_table_info('{}')", entry.table),
        );
        assert_eq!(columns, entry.columns, "the columns of `{}`", entry.table);
        let links = strings(
            &connection,
            &format!(
                "SELECT \"table\" FROM pragma_foreign_key_list('{}')",
                entry.table
            ),
        );
        assert!(links.is_empty(), "`{}` leads to {links:?}", entry.table);
    }
}

/// Item 24: the export carries exactly the keys the declaration names, and a declared table
/// with a row of the patron shows that row under its keys.
#[test]
fn the_export_carries_every_declared_table() {
    let (dir, store, patron) = library();
    let document = store.export(patron).unwrap().unwrap();
    let Value::Object(document) = document else {
        panic!("not an object");
    };
    let keys: BTreeSet<&str> = document
        .keys()
        .map(String::as_str)
        .filter(|key| *key != "format")
        .collect();
    let expected: BTreeSet<&str> = PERSONAL_TABLES
        .iter()
        .flat_map(|entry| entry.export.iter().copied())
        .collect();
    assert_eq!(keys, expected);
    let connection = connection(&dir);
    for entry in PERSONAL_TABLES
        .iter()
        .filter(|entry| !entry.links.is_empty())
    {
        if rows_of(&connection, entry, patron) == 0 {
            continue;
        }
        let shown = entry.export.iter().any(|key| match document.get(*key) {
            Some(Value::Array(rows)) => !rows.is_empty(),
            Some(Value::Object(object)) => !object.is_empty(),
            _ => false,
        });
        assert!(
            shown,
            "`{}` has a row the export does not show",
            entry.table
        );
    }
    assert_eq!(document["origins"][0]["external_id"].as_str(), Some("E-77"));
    assert_eq!(
        document["message_preferences"][0]["kind"].as_str(),
        Some("DUE")
    );
}

fn rows_of(connection: &Connection, entry: &PersonalTable, patron: PatronId) -> i64 {
    let matches = entry
        .links
        .iter()
        .map(|link| format!("{link} = {}", patron.0))
        .collect::<Vec<_>>()
        .join(" OR ");
    connection
        .query_row(
            &format!("SELECT count(*) FROM {} WHERE {matches}", entry.table),
            [],
            |row| row.get(0),
        )
        .unwrap()
}

/// Items 25 and 26: after anonymizing, no declared table keeps a personal value of the
/// patron, and each table's rows are treated as declared.
#[test]
fn anonymizing_leaves_no_personal_value_in_any_declared_table() {
    let (dir, store, patron) = library();
    let connection = connection(&dir);
    let before: Vec<(&str, i64)> = PERSONAL_TABLES
        .iter()
        .filter(|entry| !entry.links.is_empty())
        .map(|entry| (entry.table, rows_of(&connection, entry, patron)))
        .collect();
    assert!(matches!(
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Anonymize(patron))
        ),
        WriteOutput::Patrons(PatronOutput::Anonymized(_))
    ));
    for (table, count) in before {
        let entry = declared(table).unwrap();
        let after = rows_of(&connection, entry, patron);
        match entry.anonymized {
            Anonymized::Deleted | Anonymized::Unlinked => {
                assert_eq!(after, 0, "`{table}` still names the patron");
            }
            Anonymized::Cleared | Anonymized::Kept | Anonymized::Refused => {
                assert_eq!(after, count, "`{table}` lost rows");
            }
            Anonymized::Custom => {}
        }
        for column in entry.personal {
            let matches = entry
                .links
                .iter()
                .map(|link| format!("{link} = {}", patron.0))
                .collect::<Vec<_>>()
                .join(" OR ");
            let left: Vec<String> = strings(
                &connection,
                &format!(
                    "SELECT CAST({column} AS TEXT) FROM {table} WHERE ({matches}) AND {column} IS NOT NULL
                         AND {column} <> '' AND {column} <> 'anon-' || {id}",
                    id = patron.0
                ),
            );
            assert!(left.is_empty(), "`{table}.{column}` kept {left:?}");
        }
    }
    // The rows that stay without the patron lost their personal columns too.
    assert_eq!(
        strings(
            &connection,
            "SELECT coalesce(note, '-') || '|' || coalesce(patron_id, '-') FROM suggestions"
        ),
        ["-|-"]
    );
}
