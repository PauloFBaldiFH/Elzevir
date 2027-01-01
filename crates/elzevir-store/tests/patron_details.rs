// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking to change their details and the staff answering, through the real store
//! (docs/specs/opac/patron-account.md, items 47 to 53).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog::CatalogReader;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_details::{DetailChanges, DetailRequests, DetailsCommand, DetailsOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronField, PatronFields,
    PatronOutput, PatronRefusal, PatronUpdate, ReadingHistory,
};
use elzevir_app::pending::PatronsPending;
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use rusqlite::Connection;

const STAFF: StaffId = StaffId(7);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    ana: PatronId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn asked(pairs: &[(&str, Option<&str>)]) -> DetailChanges {
    pairs
        .iter()
        .map(|(name, text)| ((*name).to_owned(), text.map(str::to_owned)))
        .collect()
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

impl Library {
    fn open() -> Self {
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
        let branch = store.codes().unwrap().branches.first().unwrap().id;
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let WriteOutput::Patrons(PatronOutput::Added(ana)) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: "100".to_owned(),
                surname: "Ávila".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: Some("ana@example.org".to_owned()),
                phone: Some("44 3555-0000".to_owned()),
                mobile_number: None,
                address: None,
                branch,
                category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: Some("Prefers mornings".to_owned()),
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        Self { dir, store, ana }
    }

    fn count(&self, sql: &str) -> i64 {
        Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn ask(&self, changes: DetailChanges, second: i64, approve: bool) -> DetailsOutput {
        self.store
            .ask(self.ana, changes, at(second), approve)
            .unwrap()
            .unwrap()
    }

    fn refused(&self, changes: DetailChanges) -> PatronRefusal {
        self.store
            .ask(self.ana, changes, at(0), false)
            .unwrap()
            .unwrap_err()
    }

    fn answer(&self, command: DetailsCommand) -> Result<PatronOutput, PatronDeskError> {
        self.store.apply(STAFF, PatronCommand::Details(command))
    }

    fn fields(&self) -> PatronFields {
        self.store.own(self.ana).unwrap().unwrap().fields
    }
}

#[test]
fn a_request_waits_and_a_second_replaces_it() {
    let library = Library::open();
    let first = asked(&[("email", Some("ana@novo.example.org")), ("phone", None)]);
    assert_eq!(
        library.ask(first, 0, false),
        DetailsOutput::Asked(library.ana)
    );
    let second = asked(&[("address", Some("Rua Nova, 1")), ("phone", None)]);
    library.ask(second, 60, false);
    let own = library.store.own(library.ana).unwrap().unwrap();
    assert_eq!(
        own.fields.email.as_deref(),
        Some("ana@example.org"),
        "not yet"
    );
    let waiting = own.waiting.unwrap();
    assert_eq!(waiting.asked_at, at(60));
    assert_eq!(
        waiting.lines,
        [
            (PatronField::Phone, "44 3555-0000".to_owned(), String::new()),
            (
                PatronField::Address,
                String::new(),
                "Rua Nova, 1".to_owned()
            ),
        ]
    );
    let all = library.store.waiting(StaffId(0)).unwrap();
    assert_eq!(all.len(), 1);
    // The Patrons hub page counts the list's requests, naming no one (§22 item 19).
    assert_eq!(
        library
            .store
            .patrons_work(StaffId(0))
            .unwrap()
            .detail_requests,
        1
    );
    assert_eq!(all[0].name, "Ana Ávila");
    assert_eq!(all[0].cardnumber, "100");
}

#[test]
fn a_field_the_rules_refuse_keeps_nothing() {
    let library = Library::open();
    assert_eq!(
        library.refused(asked(&[("email", Some("not an address"))])),
        PatronRefusal::BadField(PatronField::Email)
    );
    assert_eq!(
        library.refused(asked(&[("surname", None)])),
        PatronRefusal::BadField(PatronField::Surname)
    );
    assert_eq!(
        library.refused(asked(&[("date_of_birth", Some("02/04/1990"))])),
        PatronRefusal::BadField(PatronField::DateOfBirth)
    );
    assert_eq!(
        library.count("SELECT count(*) FROM patron_detail_requests"),
        0
    );
    assert_eq!(
        library.count("SELECT count(*) FROM audit_log WHERE kind = 'patrons.ask_details'"),
        0
    );
}

#[test]
fn approving_puts_only_the_fields_asked_on_the_record() {
    let library = Library::open();
    library.ask(
        asked(&[("email", Some("ana@novo.example.org")), ("phone", None)]),
        0,
        false,
    );
    // The staff change the address after the request; approving keeps it.
    let mut edited = library.fields();
    edited.address = Some("Rua Velha, 9".to_owned());
    let record = library.store.patron(library.ana).unwrap().unwrap();
    library
        .store
        .apply(
            STAFF,
            PatronCommand::Update(Box::new(PatronUpdate {
                sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
                patron: library.ana,
                row_version: record.row_version,
                category_notices: false,
                checked_on: None,
                erase: Vec::new(),
                fields: edited,
            })),
        )
        .unwrap();
    let PatronOutput::Details(DetailsOutput::Applied(patron)) = library
        .answer(DetailsCommand::Approve(library.ana))
        .unwrap()
    else {
        panic!("not applied");
    };
    assert_eq!(patron, library.ana);
    let fields = library.fields();
    assert_eq!(fields.email.as_deref(), Some("ana@novo.example.org"));
    assert_eq!(fields.phone, None);
    assert_eq!(fields.address.as_deref(), Some("Rua Velha, 9"));
    assert_eq!(fields.staff_note.as_deref(), Some("Prefers mornings"));
    assert!(
        library
            .store
            .own(library.ana)
            .unwrap()
            .unwrap()
            .waiting
            .is_none()
    );
    assert!(matches!(
        library.answer(DetailsCommand::Approve(library.ana)),
        Err(PatronDeskError::Refused(PatronRefusal::NoDetailRequest))
    ));
}

#[test]
fn denying_deletes_the_request() {
    let library = Library::open();
    assert!(matches!(
        library.answer(DetailsCommand::Deny(library.ana)),
        Err(PatronDeskError::Refused(PatronRefusal::NoDetailRequest))
    ));
    library.ask(asked(&[("first_name", Some("Aninha"))]), 0, false);
    let PatronOutput::Details(DetailsOutput::Denied(_)) =
        library.answer(DetailsCommand::Deny(library.ana)).unwrap()
    else {
        panic!("not denied");
    };
    assert_eq!(library.fields().first_name.as_deref(), Some("Ana"));
    assert!(library.store.waiting(StaffId(0)).unwrap().is_empty());
    assert_eq!(
        library
            .store
            .patrons_work(StaffId(0))
            .unwrap()
            .detail_requests,
        0
    );
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.deny_details' AND actor = 7"
        ),
        1
    );
}

#[test]
fn the_library_may_approve_at_once() {
    let library = Library::open();
    assert_eq!(
        library.ask(asked(&[("first_name", Some("Aninha"))]), 0, true),
        DetailsOutput::Applied(library.ana)
    );
    assert_eq!(library.fields().first_name.as_deref(), Some("Aninha"));
    assert!(library.store.waiting(StaffId(0)).unwrap().is_empty());
}

#[test]
fn the_log_keeps_field_names_and_anonymizing_deletes_the_request() {
    let library = Library::open();
    library.ask(
        asked(&[
            ("email", Some("segredo@example.org")),
            ("address", Some("Rua X")),
        ]),
        0,
        false,
    );
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.ask_details'
             AND actor IS NULL AND instr(command, 'address') > 0
             AND instr(command, 'segredo') = 0 AND instr(command, 'Rua X') = 0"
        ),
        1
    );
    let export = library.store.export(library.ana).unwrap().unwrap();
    let kept = export["detail_request"][0]["changes"].as_str().unwrap();
    assert!(kept.contains("segredo@example.org"));
    let WriteOutput::Patrons(PatronOutput::Anonymized(_)) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.ana)),
    ) else {
        panic!("not anonymized");
    };
    assert_eq!(
        library.count("SELECT count(*) FROM patron_detail_requests"),
        0
    );
    assert!(library.store.waiting(StaffId(0)).unwrap().is_empty());
}
