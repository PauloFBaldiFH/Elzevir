// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting a patron record made by mistake (docs/specs/circulation/lgpd.md, items 40 to 47;
//! evolution roadmap item W2-27), with fictitious patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    PatronUpdate, ReadingHistory,
};
use elzevir_data::personal_data::{Movement, PERSONAL_TABLES};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Cpf, Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use rusqlite::Connection;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

type Outcome = Result<PatronOutput, CommandFailed<WriteRefusal>>;

impl Library {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table: CodeTable::Branch,
                    code: "B1".to_owned(),
                    name: "Central".to_owned(),
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let mut library = Self {
            dir,
            store,
            branch,
            category: PatronCategoryId(0),
        };
        let Ok(PatronOutput::CategoryChanged(Some(category))) =
            library.run(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            }))
        else {
            panic!("no category");
        };
        library.category = category;
        library
    }

    fn run(&self, command: PatronCommand) -> Outcome {
        let output = self
            .store
            .submit(WriteCommand::Patrons(command))
            .unwrap()
            .wait()?;
        let WriteOutput::Patrons(output) = output else {
            panic!("another output");
        };
        Ok(output)
    }

    fn fields(&self, cardnumber: &str) -> PatronFields {
        PatronFields {
            preferred_name: None,
            second_email: None,
            external_id: None,
            cardnumber: cardnumber.to_owned(),
            surname: "Quintanilha".to_owned(),
            first_name: Some("Zebedeu".to_owned()),
            cpf: None,
            date_of_birth: Some(date(1990, 5, 1)),
            email: Some("zebedeu@example.org".to_owned()),
            phone: Some("1133334444".to_owned()),
            mobile_number: None,
            address: Some("Rua das Acácias, 1".to_owned()),
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 31),
            expires: Some(date(2099, 1, 31)),
            staff_note: Some("Prefere atendimento pela manhã".to_owned()),
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }
    }

    fn add(&self, fields: PatronFields) -> PatronId {
        let Ok(PatronOutput::Added(patron)) = self.run(PatronCommand::Add(Box::new(fields))) else {
            panic!("no patron");
        };
        patron
    }

    /// A second connection, for rows the test puts beside the writer: neither foreign keys
    /// nor checks matter to them.
    fn connection(&self) -> Connection {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys = OFF; PRAGMA ignore_check_constraints = ON;")
            .unwrap();
        connection
    }

    fn delete(&self, patron: PatronId) -> Result<PatronId, PatronRefusal> {
        match self.run(PatronCommand::Delete(patron)) {
            Ok(PatronOutput::Deleted(gone)) => Ok(gone),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// Puts one row in `table` whose `link` is the patron, with something of the declared type
/// in every other required column.
fn seed(connection: &Connection, table: &str, link: &str, patron: PatronId) {
    let mut statement = connection
        .prepare(&format!(
            "SELECT name, type, \"notnull\", dflt_value IS NOT NULL, pk FROM pragma_table_info('{table}')"
        ))
        .unwrap();
    let columns: Vec<(String, String, bool, bool, i64)> = statement
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let (names, values): (Vec<String>, Vec<String>) = columns
        .into_iter()
        .filter_map(|(name, kind, required, default, key)| {
            if name == link {
                Some((name, patron.0.to_string()))
            } else if (required && !default) || (key > 0 && kind == "TEXT") {
                let value = if kind == "TEXT" {
                    "'2026-12-01'"
                } else {
                    "7001"
                };
                Some((name, value.to_owned()))
            } else {
                None
            }
        })
        .unzip();
    connection
        .execute(
            &format!(
                "INSERT INTO {table} ({}) VALUES ({})",
                names.join(", "),
                values.join(", ")
            ),
            [],
        )
        .unwrap_or_else(|error| panic!("{table}: {error}"));
}

fn rows(connection: &Connection, table: &str, link: &str, patron: PatronId) -> i64 {
    connection
        .query_row(
            &format!("SELECT count(*) FROM {table} WHERE {link} = ?1"),
            [patron.0],
            |row| row.get(0),
        )
        .unwrap()
}

/// Items 41 and 42: one row in any table the declaration calls movement refuses the
/// deletion and names its kind, and the record stays as it was. A table declared later is
/// tried here without a new test.
#[test]
fn each_kind_of_movement_refuses_the_deletion() {
    let library = Library::open();
    let connection = library.connection();
    let mut tried = 0;
    for entry in PERSONAL_TABLES {
        for (link, kind) in entry.movement {
            tried += 1;
            let patron = library.add(library.fields(&format!("9{tried:03}")));
            assert_eq!(library.store.movement(patron).unwrap(), []);
            seed(&connection, entry.table, link, patron);
            assert_eq!(
                library.store.movement(patron).unwrap(),
                [*kind],
                "`{}`",
                entry.table
            );
            assert_eq!(
                library.delete(patron),
                Err(PatronRefusal::HasMovement(*kind)),
                "`{}`",
                entry.table
            );
            assert_eq!(rows(&connection, entry.table, link, patron), 1);
            assert!(library.store.patron(patron).unwrap().is_some());
        }
    }
    assert!(tried >= 16, "only {tried} tables tried");
}

/// Item 41: a patron who keeps no reading history and has returned everything left no loan
/// that names them, but the record keeps the day of the latest checkout; and a circulation
/// command in the log that still names the patron counts by itself.
#[test]
fn what_leaves_no_row_is_movement_too() {
    let library = Library::open();
    let connection = library.connection();
    let borrower = library.add(library.fields("1001"));
    connection
        .execute(
            "UPDATE patrons SET last_issued_on = '2026-11-03' WHERE id = ?1",
            [borrower.0],
        )
        .unwrap();
    assert_eq!(
        library.delete(borrower),
        Err(PatronRefusal::HasMovement(Movement::Loans))
    );
    let asked = library.add(library.fields("1002"));
    connection
        .execute_batch(&format!(
            "INSERT INTO audit_log (kind, command, at)
                 VALUES ('circ.place_hold', '{{}}', '2026-12-01T10:00:00Z');
             INSERT INTO audit_entities (entity_kind, entity_id, audit_seq)
                 VALUES (5, {}, last_insert_rowid());",
            asked.0
        ))
        .unwrap();
    assert_eq!(library.store.movement(asked).unwrap(), [Movement::Desk]);
    assert_eq!(
        library.delete(asked),
        Err(PatronRefusal::HasMovement(Movement::Desk))
    );
    // Every kind found is told, once each, in the order of the declaration.
    seed(&connection, "suggestions", "patron_id", asked);
    seed(&connection, "patron_detail_requests", "patron_id", asked);
    seed(&connection, "patron_erasure_requests", "patron_id", asked);
    seed(&connection, "returned_loans", "patron_id", asked);
    assert_eq!(
        library.store.movement(asked).unwrap(),
        [Movement::Loans, Movement::Requests, Movement::Desk]
    );
}

/// Items 41, 43, 44 and 47: a record without movement goes with what only described it, the
/// log keeps the number and who deleted it, and the card number and CPF are free again.
#[test]
fn a_record_without_movement_goes_completely() {
    let library = Library::open();
    let mut fields = library.fields("2001");
    fields.cpf = Some(Cpf::parse("52998224725").unwrap());
    let patron = library.add(fields.clone());
    let mut corrected = library.fields("2002");
    corrected.cpf.clone_from(&fields.cpf);
    corrected.surname = "Quintanilho".to_owned();
    library
        .run(PatronCommand::Update(Box::new(PatronUpdate {
            sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
            category_notices: false,
            checked_on: None,
            erase: Vec::new(),
            patron,
            row_version: 1,
            fields: corrected,
        })))
        .unwrap();
    library.run(PatronCommand::View(patron)).unwrap();
    let connection = library.connection();
    connection
        .execute(
            "INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (2, '801', ?1)",
            [patron.0],
        )
        .unwrap();
    let mut described = 0;
    for entry in PERSONAL_TABLES {
        for link in entry.links {
            if entry.table != "patrons" && !entry.movement.iter().any(|(name, _)| name == link) {
                described += 1;
                if rows(&connection, entry.table, link, patron) == 0 {
                    seed(&connection, entry.table, link, patron);
                }
            }
        }
    }
    assert!(described >= 6, "only {described} tables tried");
    assert_eq!(library.delete(patron), Ok(patron));
    for entry in PERSONAL_TABLES {
        for link in entry.links {
            assert_eq!(
                rows(&connection, entry.table, link, patron),
                0,
                "`{}`",
                entry.table
            );
        }
    }
    let keys: i64 = connection
        .query_row("SELECT count(*) FROM koha_keys WHERE kind = 2", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(keys, 0);
    let log: String = connection
        .query_row(
            "SELECT group_concat(command, char(10)) FROM audit_log",
            [],
            |row| row.get(0),
        )
        .unwrap();
    for private in [
        "2001",
        "2002",
        "52998224725",
        "Quintanilh",
        "Zebedeu",
        "zebedeu@",
        "Acácias",
        "pela manhã",
    ] {
        assert!(!log.contains(private), "{private} still in the audit log");
    }
    let last: (String, String) = connection
        .query_row(
            "SELECT kind, command FROM audit_log ORDER BY seq DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(last.0, "patrons.delete");
    assert_eq!(
        last.1,
        format!(r#"{{"Patrons":{{"Delete":{}}}}}"#, patron.0)
    );
    assert!(library.store.patron(patron).unwrap().is_none());
    assert_eq!(library.delete(patron), Err(PatronRefusal::UnknownPatron));
    // Item 45: the same person enrolled again gets another number, with nothing in its log.
    let again = library.add(fields);
    assert!(again.0 > patron.0, "{} was used again", again.0);
    let trail: i64 = connection
        .query_row(
            "SELECT count(*) FROM audit_entities WHERE entity_kind = 5 AND entity_id = ?1",
            [again.0],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(trail, 1, "only the enrolment");
}

/// Item 41 and edge case 8: the guarantor stays while it guarantees someone; the guarantee
/// goes with its link, and then the guarantor may go. An anonymized record is never deleted
/// (item 16).
#[test]
fn a_guarantee_goes_before_its_guarantor_and_an_anonymized_record_never() {
    let library = Library::open();
    let connection = library.connection();
    let mother = library.add(library.fields("3001"));
    let son = library.add(library.fields("3002"));
    connection
        .execute(
            "INSERT INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
             VALUES (?1, ?2, 'mother')",
            [son.0, mother.0],
        )
        .unwrap();
    assert_eq!(
        library.delete(mother),
        Err(PatronRefusal::HasMovement(Movement::Guarantor))
    );
    assert_eq!(library.delete(son), Ok(son));
    assert_eq!(library.delete(mother), Ok(mother));
    let gone = library.add(library.fields("3003"));
    library.run(PatronCommand::Anonymize(gone)).unwrap();
    assert_eq!(library.delete(gone), Err(PatronRefusal::UnknownPatron));
}
