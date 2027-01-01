// SPDX-License-Identifier: GPL-3.0-or-later
//! The number another institution gave a patron, through the real store
//! (docs/specs/circulation/patrons.md, items 47 to 50).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patrons::{
    CategoryChange, MAX_EXTERNAL_ID, PatronCommand, PatronDesk, PatronField, PatronFields,
    PatronOutput, PatronQuery, PatronRefusal, PatronUpdate, ReadingHistory,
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
    fn fields(&self, cardnumber: &str, surname: &str, external_id: Option<&str>) -> PatronFields {
        PatronFields {
            cardnumber: cardnumber.to_owned(),
            surname: surname.to_owned(),
            first_name: None,
            preferred_name: None,
            second_email: None,
            external_id: external_id.map(str::to_owned),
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
        found.fields.external_id
    }

    /// The card numbers a search finds.
    fn found(&self, text: &str) -> Vec<String> {
        let page = self
            .store
            .search_page(
                elzevir_app::staff::StaffId(0),
                &PatronQuery::parse(text).unwrap(),
                0,
            )
            .unwrap();
        assert_eq!(page.total, page.rows.len() as u64);
        page.rows.into_iter().map(|row| row.cardnumber).collect()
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

#[test]
fn it_is_unique_and_plain_text_of_at_most_64_characters() {
    let library = library();
    let ana = library
        .add(library.fields("A1", "Lima", Some("  RA-2026/7  ")))
        .unwrap();
    assert_eq!(library.kept(ana).as_deref(), Some("RA-2026/7"), "trimmed");
    let taken = library.fields("A2", "Costa", Some("RA-2026/7"));
    assert_eq!(library.add(taken), Err(PatronRefusal::ExternalIdTaken));
    // Capitals count, a blank one is none, and any number of patrons may have none.
    let bruno = library
        .add(library.fields("A3", "Costa", Some("ra-2026/7")))
        .unwrap();
    for card in ["A4", "A5"] {
        let patron = library
            .add(library.fields(card, "Dias", Some("  ")))
            .unwrap();
        assert_eq!(library.kept(patron), None);
    }
    let bad = Err(PatronRefusal::BadField(PatronField::ExternalId));
    let long = "9".repeat(MAX_EXTERNAL_ID + 1);
    for text in [long.as_str(), "12\n34", "12\u{1f}34"] {
        assert_eq!(library.add(library.fields("A6", "Souza", Some(text))), bad);
    }
    library
        .add(library.fields("A7", "Souza", Some(&"é".repeat(MAX_EXTERNAL_ID))))
        .unwrap();
    // An edit follows the same rules, and a patron keeps their own.
    assert_eq!(
        library
            .update(bruno, library.fields("A3", "Costa", Some("RA-2026/7")))
            .unwrap_err(),
        PatronRefusal::ExternalIdTaken
    );
    library
        .update(ana, library.fields("A1", "Lima Alves", Some("RA-2026/7")))
        .unwrap();
    assert_eq!(library.kept(ana).as_deref(), Some("RA-2026/7"));
}

#[test]
fn a_search_finds_it_whole_beside_the_card_with_the_same_number() {
    let library = library();
    library
        .add(library.fields("A1", "Lima", Some("20267")))
        .unwrap();
    library.add(library.fields("20267", "Costa", None)).unwrap();
    library
        .add(library.fields("A3", "Dias 777", Some("777")))
        .unwrap();
    assert_eq!(library.found(" 20267 "), ["20267", "A1"], "by surname");
    assert_eq!(library.found("777"), ["A3"]);
    assert!(library.found("2026").is_empty(), "never in part");
}

/// Item 50: it leaves the record and the log, and another patron may take it.
#[test]
fn anonymizing_clears_it_and_spares_who_has_a_former_one() {
    let library = library();
    let ana = library
        .add(library.fields("A1", "Lima", Some("MAT-111")))
        .unwrap();
    // Typed wrong: the number is another patron's, who gets it next.
    library
        .update(ana, library.fields("A1", "Lima", Some("MAT-222")))
        .unwrap();
    let bruno = library
        .add(library.fields("A2", "Costa", Some("MAT-111")))
        .unwrap();
    library.anonymize(ana);
    let log = library.log();
    assert!(!log.contains("MAT-222") && !log.contains("Lima"), "{log}");
    assert!(log.contains("Costa"), "another patron's command stays");
    assert_eq!(log.matches("MAT-111").count(), 1, "only Bruno's");
    assert!(library.found("MAT-222").is_empty());
    assert_eq!(library.kept(bruno).as_deref(), Some("MAT-111"));
    library
        .add(library.fields("A3", "Dias", Some("MAT-222")))
        .unwrap();
}

/// The migration adds the column to a library with patrons, and leaves in the log only how
/// many values an earlier switch from Koha brought.
#[test]
fn the_migration_keeps_the_patrons_and_trims_the_log() {
    let library = library();
    let ana = library.add(library.fields("A1", "Lima", None)).unwrap();
    let Library {
        dir,
        store,
        branch,
        category,
    } = library;
    drop(store);
    let path = dir.path().join("elzevir.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            r#"DROP TABLE koha_external_id_type;
               DROP INDEX patrons_by_external_id;
               ALTER TABLE patrons DROP COLUMN external_id;
               INSERT INTO audit_log (kind, command) VALUES
                   ('patrons.migrate_koha_attributes',
                    '{"Patrons":{"MigrateKohaAttributes":{"types":[],"values":[{"borrowernumber":1,"code":"ESCOLA","value":"Escola A"},{"borrowernumber":2,"code":"ESCOLA","value":"Escola B"}]}}}');
               PRAGMA user_version = 258;"#,
        )
        .unwrap();
    let library = Library {
        store: open(&dir),
        dir,
        branch,
        category,
    };
    assert_eq!(library.kept(ana), None);
    library
        .update(ana, library.fields("A1", "Lima", Some("77")))
        .unwrap();
    let log = library.log();
    assert!(!log.contains("Escola A"), "{log}");
    assert!(log.contains(r#"{"rows":2}"#), "{log}");
}
