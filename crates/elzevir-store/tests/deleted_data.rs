// SPDX-License-Identifier: GPL-3.0-or-later
//! What was deleted leaves the database file and the copies made of it
//! (docs/specs/operations/deleted-data.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Cpf, Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

/// The words of a patron that nothing else in the database has.
const WORDS: [&str; 6] = [
    "zqsurname",
    "zqfirst",
    "zqpreferred",
    "zqmail",
    "zqstreet",
    "52998224725",
];

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn branch(store: &ElzevirStore, name: &str) -> BranchId {
    let name = name.to_owned();
    let created = WriteCommand::Catalog(CatalogCommand::CreateBranch { name });
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(store, created) else {
        panic!("no branch");
    };
    branch
}

fn patron(store: &ElzevirStore) -> PatronId {
    let branch = branch(store, "Central");
    let category = WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
        name: "Adult".to_owned(),
        enrolment: Enrolment::Months(12),
    }));
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) =
        submit(store, category)
    else {
        panic!("no category");
    };
    let fields = PatronFields {
        preferred_name: Some("zqpreferred".to_owned()),
        second_email: None,
        external_id: None,
        cardnumber: "100".to_owned(),
        surname: "zqsurname".to_owned(),
        first_name: Some("zqfirst".to_owned()),
        cpf: Some(Cpf::parse("52998224725").unwrap()),
        date_of_birth: Some(date(1980, 2, 3)),
        email: Some("zqmail@example.org".to_owned()),
        phone: None,
        mobile_number: None,
        address: Some("10 zqstreet".to_owned()),
        branch,
        category,
        enrolled: date(2026, 1, 31),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    };
    let added = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
    let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(store, added) else {
        panic!("no patron");
    };
    patron
}

fn anonymize(store: &ElzevirStore, patron: PatronId) {
    let done = submit(
        store,
        WriteCommand::Patrons(PatronCommand::Anonymize(patron)),
    );
    assert!(matches!(
        done,
        WriteOutput::Patrons(PatronOutput::Anonymized(_))
    ));
}

/// The words of the patron that the bytes of `file` still have, whatever the case.
fn left_in(file: &Path) -> Vec<&'static str> {
    let bytes = std::fs::read(file).unwrap().to_ascii_lowercase();
    let has = |word: &str| {
        bytes
            .windows(word.len())
            .any(|part| part == word.as_bytes())
    };
    WORDS.into_iter().filter(|word| has(word)).collect()
}

/// Makes the database as an older version left it: deleting only frees the space.
fn as_before(path: &Path) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute_batch(
            "PRAGMA application_id = 0;
             INSERT INTO patron_names (patron_names, rank) VALUES ('secure-delete', 0);
             PRAGMA secure_delete = OFF;
             CREATE TABLE lately (word TEXT);
             INSERT INTO lately VALUES ('zqsurname zqfirst 52998224725');
             DROP TABLE lately;",
        )
        .unwrap();
}

#[test]
fn an_anonymized_patron_is_in_no_byte_of_the_database_nor_of_a_copy_made_after() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = open(&path);
    let patron = patron(&store);
    let before = dir.path().join("before.db");
    store.readers().snapshot(&before).unwrap();
    assert_eq!(left_in(&before), WORDS, "the search finds what is there");

    anonymize(&store, patron);
    let after = dir.path().join("after.db");
    store.readers().snapshot(&after).unwrap();
    assert_eq!(left_in(&after), Vec::<&str>::new());
    store.shutdown().unwrap();
    assert_eq!(left_in(&path), Vec::<&str>::new());
}

#[test]
fn a_database_from_before_is_cleaned_once_as_it_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = open(&path);
    branch(&store, "Central");
    assert_eq!(
        store.deleted_data_due().unwrap(),
        None,
        "a new one is clean"
    );
    store.shutdown().unwrap();
    as_before(&path);
    assert_eq!(left_in(&path), ["zqsurname", "zqfirst", "52998224725"]);

    let store = open(&path);
    assert_eq!(store.deleted_data_due().unwrap(), None);
    branch(&store, "Norte");
    store.shutdown().unwrap();
    assert_eq!(left_in(&path), Vec::<&str>::new());
    let connection = Connection::open(&path).unwrap();
    let branches: i64 = connection
        .query_row("SELECT COUNT(*) FROM branches", [], |row| row.get(0))
        .unwrap();
    assert_eq!(branches, 2, "everything else is where it was");
    elzevir_store::inspect_snapshot(&path).unwrap();
}

#[test]
fn cleaning_takes_its_turn_among_the_commands_and_loses_none() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = open(&path);
    let patron = patron(&store);
    as_before(&path);
    assert!(store.deleted_data_due().unwrap().is_some());
    let create = |number: usize| {
        let name = format!("Branch {number}");
        store
            .submit(WriteCommand::Catalog(CatalogCommand::CreateBranch { name }))
            .unwrap()
    };
    std::thread::scope(|scope| {
        let before: Vec<_> = (0..100).map(create).collect();
        let cleaning = scope.spawn(|| store.clean_deleted_data());
        let after: Vec<_> = (100..200).map(create).collect();
        cleaning.join().unwrap().unwrap();
        for pending in before.into_iter().chain(after) {
            pending.wait().unwrap();
        }
    });
    assert_eq!(store.deleted_data_due().unwrap(), None);
    anonymize(&store, patron);
    store.shutdown().unwrap();
    assert_eq!(left_in(&path), Vec::<&str>::new());
    let connection = Connection::open(&path).unwrap();
    let branches: i64 = connection
        .query_row("SELECT COUNT(*) FROM branches", [], |row| row.get(0))
        .unwrap();
    assert_eq!(branches, 201);
}
