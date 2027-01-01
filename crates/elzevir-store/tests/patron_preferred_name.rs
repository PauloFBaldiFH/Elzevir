// SPDX-License-Identifier: GPL-3.0-or-later
//! The name a patron uses in place of the first name, through the real store
//! (docs/specs/circulation/patrons.md, items 68 to 74).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronAccounts;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronField, PatronFields, PatronOutput,
    PatronQuery, PatronRefusal, PatronRow, PatronUpdate, ReadingHistory, TypedPerson,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> Result<WriteOutput, PatronRefusal> {
    store
        .submit(command)
        .unwrap()
        .wait()
        .map_err(|failed| match failed {
            CommandFailed::Rejected(WriteRefusal::Patrons(refusal)) => refusal,
            other => panic!("not a patron refusal: {other:?}"),
        })
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let branch = CatalogCommand::CreateBranch {
        name: "Biblioteca Central".to_owned(),
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Branch(branch))) =
        submit(&store, WriteCommand::Catalog(branch))
    else {
        panic!("no branch");
    };
    let category = PatronCommand::ChangeCategory(CategoryChange::Create {
        name: "Estudante".to_owned(),
        enrolment: Enrolment::Months(12),
    });
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) =
        submit(&store, WriteCommand::Patrons(category))
    else {
        panic!("no category");
    };
    Library {
        dir,
        store,
        branch,
        category,
    }
}

impl Library {
    fn fields(&self, cardnumber: &str, first: Option<&str>, used: Option<&str>) -> PatronFields {
        PatronFields {
            cardnumber: cardnumber.to_owned(),
            surname: "Souza".to_owned(),
            first_name: first.map(str::to_owned),
            preferred_name: used.map(str::to_owned),
            second_email: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn add(&self, fields: PatronFields) -> Result<PatronId, PatronRefusal> {
        let command = WriteCommand::Patrons(PatronCommand::Add(Box::new(fields)));
        match submit(&self.store, command)? {
            WriteOutput::Patrons(PatronOutput::Added(patron)) => Ok(patron),
            other => panic!("not added: {other:?}"),
        }
    }

    fn update(&self, patron: PatronId, fields: PatronFields) -> Result<WriteOutput, PatronRefusal> {
        let row_version = self.store.patron(patron).unwrap().unwrap().row_version;
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Update(Box::new(PatronUpdate {
                sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
                patron,
                row_version,
                category_notices: false,
                checked_on: None,
                erase: Vec::new(),
                fields,
            }))),
        )
    }

    fn anonymize(&self, patron: PatronId) {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Anonymize(patron)),
        )
        .unwrap();
    }

    fn kept(&self, patron: PatronId) -> Option<String> {
        let found = self.store.patron(patron).unwrap().unwrap();
        found.fields.preferred_name
    }

    /// The rows a search finds.
    fn found(&self, text: &str) -> Vec<PatronRow> {
        self.store
            .search_page(
                elzevir_app::staff::StaffId(0),
                &PatronQuery::parse(text).unwrap(),
                0,
            )
            .unwrap()
            .rows
    }

    fn log(&self) -> String {
        self.store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT group_concat(command, char(10)) FROM audit_log",
                    [],
                    |row| row.get(0),
                )
            })
            .unwrap()
    }
}

/// Item 68: a copy of the first name is none, so correcting the first name leaves no old one.
#[test]
fn it_is_kept_only_when_it_is_another_name() {
    let library = library();
    let bia = library
        .add(library.fields("A1", Some("José"), Some("  Bia  ")))
        .unwrap();
    assert_eq!(library.kept(bia).as_deref(), Some("Bia"), "trimmed");
    for (card, used) in [("A2", "Ana"), ("A3", "   "), ("A4", " Ana ")] {
        let patron = library
            .add(library.fields(card, Some("Ana"), Some(used)))
            .unwrap();
        assert_eq!(library.kept(patron), None, "{used:?}");
    }
    let alone = library
        .add(library.fields("A5", None, Some("Bia")))
        .unwrap();
    assert_eq!(library.kept(alone).as_deref(), Some("Bia"));
    assert_eq!(
        library.add(library.fields("A6", None, Some(&"a".repeat(257)))),
        Err(PatronRefusal::BadField(PatronField::PreferredName))
    );
    library
        .update(bia, library.fields("A1", Some("Bia"), Some("Bia")))
        .unwrap();
    assert_eq!(library.kept(bia), None, "the document changed");
}

/// Items 69 and 71: either name finds the patron, who is listed by the preferred one.
#[test]
fn a_search_finds_both_names_and_lists_by_the_one_in_use() {
    let library = library();
    for (card, first, used) in [
        ("A1", "José", Some("Zilda")),
        ("A2", "Marta", None),
        ("A3", "Zeca", Some("Bruna")),
    ] {
        library
            .add(library.fields(card, Some(first), used))
            .unwrap();
    }
    let cards = |rows: Vec<PatronRow>| -> Vec<String> {
        rows.into_iter().map(|row| row.cardnumber).collect()
    };
    // By the words of either name, without accents, or by a piece inside the name in use.
    for text in [
        "zilda souza",
        "souza zilda",
        "josé souza",
        "souza josé",
        "zil sou",
        "ZILDA",
        "jose",
        "ilda",
    ] {
        assert_eq!(cards(library.found(text)), ["A1"], "{text}");
    }
    assert_eq!(
        cards(library.found("souza")),
        ["A3", "A2", "A1"],
        "in order"
    );
    let names: Vec<_> = library
        .found("souza")
        .into_iter()
        .map(|row| (row.first_name, row.other_first_name))
        .collect();
    let text = |name: &str| Some(name.to_owned());
    assert_eq!(
        names,
        [
            (text("Bruna"), text("Zeca")),
            (text("Marta"), None),
            (text("Zilda"), text("José")),
        ]
    );
    // The index follows a change of the preferred name alone.
    let marta = library.found("marta")[0].id;
    library
        .update(marta, library.fields("A2", Some("Marta"), Some("Lívia")))
        .unwrap();
    assert_eq!(cards(library.found("livia")), ["A2"]);
    assert_eq!(cards(library.found("marta")), ["A2"]);
    library
        .update(marta, library.fields("A2", Some("Marta"), None))
        .unwrap();
    assert!(library.found("livia").is_empty());
}

/// Items 69 and 72: the account greets by it, and typing either name warns of a duplicate.
#[test]
fn the_account_and_the_duplicates_know_it() {
    let library = library();
    let bia = library
        .add(library.fields("A1", Some("José"), Some("Bia")))
        .unwrap();
    let greeting = library.store.credentials("A1").unwrap().unwrap().greeting;
    assert_eq!(greeting, "Bia");
    assert_eq!(
        library.store.account(bia).unwrap().unwrap().name,
        "Bia Souza"
    );
    let typed = |first: &str| TypedPerson {
        surname: "souza".to_owned(),
        first_name: Some(first.to_owned()),
        date_of_birth: None,
    };
    for first in ["bia", "josé"] {
        let found = library
            .store
            .possible_duplicates(elzevir_app::staff::StaffId(0), &typed(first))
            .unwrap();
        assert_eq!(found.total, 1, "{first}");
        assert_eq!(found.patrons[0].first_name.as_deref(), Some("Bia"));
    }
    assert_eq!(
        library
            .store
            .possible_duplicates(elzevir_app::staff::StaffId(0), &typed("ana"))
            .unwrap()
            .total,
        0
    );
}

/// Item 73: it leaves the record and the log with the rest.
#[test]
fn anonymizing_clears_it() {
    let library = library();
    let bia = library
        .add(library.fields("A1", Some("José"), Some("Beatriz")))
        .unwrap();
    library
        .update(bia, library.fields("A1", Some("José"), Some("Bianca")))
        .unwrap();
    assert!(library.log().contains("Beatriz"));
    library.anonymize(bia);
    let log = library.log();
    assert!(!log.contains("Beatriz") && !log.contains("Bianca"), "{log}");
    let left: i64 = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM patrons WHERE preferred_name IS NOT NULL",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(left, 0);
}

/// The migration gives nobody a preferred name, and may run twice.
#[test]
fn the_migration_adds_the_columns() {
    let library = library();
    let ana = library
        .add(library.fields("A1", Some("Ana"), None))
        .unwrap();
    let Library {
        dir,
        store,
        branch,
        category,
    } = library;
    drop(store);
    let path = dir.path().join("elzevir.db");
    let back = |sql: &str| {
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(sql)
    };
    back(
        "DROP TRIGGER patron_names_changed;
         DROP VIEW patron_name_words;
         CREATE VIEW patron_name_words AS
             SELECT id AS patron_id, surname AS name, '' AS fields FROM patrons;
         ALTER TABLE patrons DROP COLUMN preferred_name;
         ALTER TABLE circulation_settings DROP COLUMN show_patron_first_name;
         PRAGMA user_version = 276;",
    )
    .unwrap();
    drop(open(&dir));
    back("PRAGMA user_version = 276;").unwrap();
    let library = Library {
        store: open(&dir),
        dir,
        branch,
        category,
    };
    assert_eq!(library.kept(ana), None);
    library
        .update(ana, library.fields("A1", Some("Ana"), Some("Nina")))
        .unwrap();
    assert_eq!(library.kept(ana).as_deref(), Some("Nina"));
    assert_eq!(library.found("nina").len(), 1, "the index takes it");
    // The step once more, now with a name to find.
    let Library {
        dir,
        store,
        branch,
        category,
    } = library;
    drop(store);
    back("PRAGMA user_version = 276;").unwrap();
    let library = Library {
        store: open(&dir),
        dir,
        branch,
        category,
    };
    assert_eq!(library.found("nina").len(), 1, "and keeps it");
    assert_eq!(library.found("souza").len(), 1, "once");
}
