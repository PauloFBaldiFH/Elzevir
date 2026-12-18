// SPDX-License-Identifier: GPL-3.0-or-later
//! Names for the code tables (docs/specs/catalog/code-tables.md, items 2 to 5).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::codes::{CodeTable, NamedCode, NamingCount};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

fn store(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn run(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Catalog(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
}

fn named(table: CodeTable, code: &str, name: &str) -> NamedCode {
    NamedCode {
        table,
        code: code.to_owned(),
        name: name.to_owned(),
    }
}

fn counts(output: CatalogOutput) -> [NamingCount; 4] {
    match output {
        CatalogOutput::CodesNamed(counts) => counts,
        other => panic!("unexpected output {other:?}"),
    }
}

fn count(created: usize, renamed: usize, unchanged: usize, unused: usize) -> NamingCount {
    NamingCount {
        created,
        renamed,
        unchanged,
        unused,
    }
}

/// The edge codes with the names of their rows.
fn names(store: &ElzevirStore) -> Vec<(String, String)> {
    let codes = store.codes().unwrap();
    codes
        .edge
        .into_iter()
        .map(|entry| (entry.code, entry.name))
        .collect()
}

#[test]
fn codes_are_created_renamed_or_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    run(
        &store,
        CatalogCommand::NameCodes(vec![named(CodeTable::Branch, "B1", "B1")]),
    )
    .unwrap();
    let first = run(
        &store,
        CatalogCommand::NameCodes(vec![
            named(CodeTable::Branch, "B1", "Biblioteca Central"),
            named(CodeTable::ItemType, "T1", "Livros"),
            named(CodeTable::Location, " S1 ", " (Estantes gerais) "),
            named(CodeTable::Collection, "S1", "Geral"),
        ]),
    )
    .unwrap();
    // A shelving place or collection exists per branch once an Item uses it, so a code
    // no branch uses yet names nothing.
    assert_eq!(
        counts(first),
        [
            count(0, 1, 0, 0),
            count(1, 0, 0, 0),
            count(0, 0, 0, 1),
            count(0, 0, 0, 1)
        ]
    );
    assert_eq!(
        names(&store),
        [
            ("B1".to_owned(), "Biblioteca Central".to_owned()),
            ("T1".to_owned(), "Livros".to_owned()),
        ]
    );
    let again = run(
        &store,
        CatalogCommand::NameCodes(vec![named(CodeTable::Branch, "B1", "Biblioteca Central")]),
    )
    .unwrap();
    assert_eq!(
        counts(again),
        [
            count(0, 0, 1, 0),
            count(0, 0, 0, 0),
            count(0, 0, 0, 0),
            count(0, 0, 0, 0)
        ]
    );
    let codes = store.codes().unwrap();
    assert_eq!(codes.branch(codes.branches[0].id), "Biblioteca Central");
}

#[test]
fn one_bad_name_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let refused = run(
        &store,
        CatalogCommand::NameCodes(vec![
            named(CodeTable::Branch, "B1", "Biblioteca Central"),
            named(CodeTable::ItemType, "T1", "  "),
        ]),
    )
    .unwrap_err();
    assert!(matches!(
        refused,
        CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::BadCodeName(1)))
    ));
    assert!(names(&store).is_empty());
}

/// The code lists are kept between reads (docs/performance/2026-12-otimizacao.md, step 5):
/// a change by the writer, and one by another connection, is seen by the next read.
#[test]
fn the_kept_code_lists_follow_every_change_of_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(&dir);
    let before = store.codes().unwrap();
    assert_eq!(store.codes().unwrap(), before);
    let named = |store: &ElzevirStore| -> Vec<String> {
        let codes = store.codes().unwrap();
        codes
            .branches
            .into_iter()
            .map(|branch| branch.name)
            .collect()
    };
    assert!(!named(&store).contains(&"Second branch".to_owned()));
    run(
        &store,
        CatalogCommand::CreateBranch {
            name: "Second branch".to_owned(),
        },
    )
    .unwrap();
    assert!(named(&store).contains(&"Second branch".to_owned()));
    // Another process, such as the command line, writes through its own connection.
    let other = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    other
        .execute(
            "UPDATE branches SET name = 'Renamed elsewhere' WHERE name = 'Second branch'",
            [],
        )
        .unwrap();
    assert_eq!(
        named(&store)
            .iter()
            .filter(|name| *name == "Renamed elsewhere")
            .count(),
        1
    );
    assert!(!named(&store).contains(&"Second branch".to_owned()));
}
