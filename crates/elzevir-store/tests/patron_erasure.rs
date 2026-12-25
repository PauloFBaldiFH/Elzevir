// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking for their data to be erased and the staff answering, through the real
//! store (docs/specs/opac/patron-account.md, items 79 to 83).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_erasure::{
    ErasureCommand, ErasureObstacles, ErasureOutput, ErasureRequests, ErasureState,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronFields, PatronOutput,
    PatronRefusal, ReadingHistory,
};
use elzevir_app::pending::PatronsPending;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use rusqlite::Connection;

const STAFF: StaffId = StaffId(7);
const REASON: &str = "Há um processo em andamento sobre esta conta.";

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    ana: PatronId,
    /// A second record of the same person, card 200.
    twin: PatronId,
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_796_000_000 + second).unwrap()
}

fn refusal<T: std::fmt::Debug>(result: Result<T, PatronDeskError>) -> PatronRefusal {
    match result {
        Err(PatronDeskError::Refused(refusal)) => refusal,
        other => panic!("not refused: {other:?}"),
    }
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
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Adulto".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        let add = |cardnumber: &str| {
            let WriteOutput::Patrons(PatronOutput::Added(patron)) = submit(
                &store,
                WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                    preferred_name: None,
                    second_email: None,
                    external_id: None,
                    cardnumber: cardnumber.to_owned(),
                    surname: "Ávila".to_owned(),
                    first_name: Some("Ana".to_owned()),
                    cpf: None,
                    date_of_birth: None,
                    email: None,
                    phone: None,
                    mobile_number: None,
                    address: None,
                    branch,
                    category,
                    enrolled: date(2026, 1, 31),
                    expires: None,
                    staff_note: None,
                    reading_history: ReadingHistory::NotKept,
                    extra: Vec::new(),
                }))),
            ) else {
                panic!("no patron");
            };
            patron
        };
        let (ana, twin) = (add("100"), add("200"));
        Self {
            dir,
            store,
            ana,
            twin,
        }
    }

    /// A connection beside the writer, for fixture rows with no Item behind them.
    fn database(&self) -> Connection {
        let connection = Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        connection
            .pragma_update(None, "foreign_keys", false)
            .unwrap();
        connection
    }

    fn count(&self, sql: &str) -> i64 {
        self.database()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn ask(&self, patron: PatronId, second: i64) {
        let command = ErasureCommand::Ask {
            patron,
            at: at(second),
        };
        assert_eq!(
            self.store.send(command).unwrap(),
            Ok(ErasureOutput::Asked(patron))
        );
    }

    fn state(&self, patron: PatronId) -> Option<ErasureState> {
        self.store.own(patron).unwrap().unwrap().state
    }

    fn answer(&self, command: ErasureCommand) -> Result<PatronOutput, PatronDeskError> {
        self.store.apply(STAFF, PatronCommand::Erasure(command))
    }

    fn decline(&self, answer: &str) -> Result<PatronOutput, PatronDeskError> {
        self.answer(ErasureCommand::Decline {
            patron: self.ana,
            answer: answer.to_owned(),
            at: at(900),
        })
    }
}

#[test]
fn a_request_waits_with_its_first_day_until_taken_back() {
    let library = Library::open();
    assert_eq!(library.state(library.ana), None);
    library.ask(library.ana, 0);
    library.ask(library.ana, 600);
    assert_eq!(
        library.state(library.ana),
        Some(ErasureState::Waiting { asked_at: at(0) })
    );
    let waiting = ErasureRequests::waiting(&library.store, StaffId(0)).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].name, "Ana Ávila");
    assert_eq!(waiting[0].cardnumber, "100");
    assert_eq!(
        library
            .store
            .patrons_work(StaffId(0))
            .unwrap()
            .erasure_requests,
        1
    );

    let withdraw = || library.store.send(ErasureCommand::Withdraw(library.ana));
    assert_eq!(
        withdraw().unwrap(),
        Ok(ErasureOutput::Withdrawn(library.ana))
    );
    assert_eq!(library.state(library.ana), None);
    assert_eq!(
        library
            .store
            .patrons_work(StaffId(0))
            .unwrap()
            .erasure_requests,
        0
    );
    assert_eq!(withdraw().unwrap(), Err(PatronRefusal::NoDetailRequest));
    // The patron acted, not the staff.
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log WHERE actor IS NULL
             AND kind IN ('patrons.ask_erasure', 'patrons.withdraw_erasure')"
        ),
        3
    );
}

#[test]
fn a_patron_cannot_answer_their_own_request() {
    let library = Library::open();
    library.ask(library.ana, 0);
    assert!(
        library
            .store
            .send(ErasureCommand::Approve(library.ana))
            .is_err()
    );
    assert!(library.store.own(library.ana).unwrap().is_some());
}

#[test]
fn a_loan_stands_in_the_way_until_it_ends_and_a_debt_does_not() {
    let library = Library::open();
    let ana = library.ana;
    library
        .database()
        .execute_batch(&format!(
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
             VALUES (1, {id}, 1, '2026-12-01', '2026-12-15', 0);
             INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, created_at,
                                        updated_at)
             VALUES ({id}, 'MANUAL', 500, 500, '2026-12-01T10:00:00Z', '2026-12-01T10:00:00Z');",
            id = ana.0
        ))
        .unwrap();
    // The request is taken all the same and says what stands in the way (item 79).
    library.ask(ana, 0);
    let own = library.store.own(ana).unwrap().unwrap();
    let expected = ErasureObstacles {
        loans: 1,
        holds: 0,
        owed: Money(500),
    };
    assert_eq!(own.obstacles, expected);
    assert_eq!(
        ErasureRequests::waiting(&library.store, StaffId(0)).unwrap()[0].obstacles,
        expected
    );
    assert_eq!(
        refusal(library.answer(ErasureCommand::Approve(ana))),
        PatronRefusal::HasLoans
    );
    assert_eq!(
        library.state(ana),
        Some(ErasureState::Waiting { asked_at: at(0) }),
        "still waiting"
    );

    library.database().execute("DELETE FROM loans", []).unwrap();
    assert!(matches!(
        library.answer(ErasureCommand::Approve(ana)),
        Ok(PatronOutput::Anonymized(_))
    ));
    assert!(library.store.own(ana).unwrap().is_none());
    assert!(
        ErasureRequests::waiting(&library.store, StaffId(0))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        library.count("SELECT count(*) FROM patron_erasure_requests"),
        0
    );
    // The debt stays on the account, and the log says it was at the patron's request.
    assert_eq!(
        library.count("SELECT sum(outstanding) FROM account_lines"),
        500
    );
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.approve_erasure' AND actor = 7"
        ),
        1
    );
}

#[test]
fn a_request_taken_back_is_never_carried_out() {
    let library = Library::open();
    assert_eq!(
        refusal(library.answer(ErasureCommand::Approve(library.ana))),
        PatronRefusal::NoDetailRequest
    );
    library.ask(library.ana, 0);
    library
        .store
        .send(ErasureCommand::Withdraw(library.ana))
        .unwrap()
        .unwrap();
    assert_eq!(
        refusal(library.answer(ErasureCommand::Approve(library.ana))),
        PatronRefusal::NoDetailRequest
    );
    assert!(library.store.own(library.ana).unwrap().is_some());
}

#[test]
fn declining_needs_a_reason_the_patron_reads_and_the_log_does_not_keep() {
    let library = Library::open();
    assert_eq!(
        refusal(library.decline(REASON)),
        PatronRefusal::NoDetailRequest
    );
    library.ask(library.ana, 0);
    assert_eq!(
        refusal(library.decline("  ")),
        PatronRefusal::BadErasureAnswer
    );
    library.decline(REASON).unwrap();
    assert_eq!(
        library.state(library.ana),
        Some(ErasureState::Declined {
            answered_at: at(900),
            answer: REASON.to_owned(),
        })
    );
    assert!(
        ErasureRequests::waiting(&library.store, StaffId(0))
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        library.count("SELECT count(*) FROM audit_log WHERE instr(command, 'processo') > 0"),
        0
    );
    // The answer is in the patron's export (item 83).
    let export = library.store.export(library.ana).unwrap().unwrap();
    assert_eq!(export["erasure_request"][0]["answer"], REASON);

    // Asking again starts a new request.
    library.ask(library.ana, 1000);
    assert_eq!(
        library.state(library.ana),
        Some(ErasureState::Waiting { asked_at: at(1000) })
    );
}

#[test]
fn merging_keeps_a_request_that_waits() {
    let library = Library::open();
    // The record kept had one declined; the one that goes has one waiting.
    library.ask(library.ana, 0);
    library.decline(REASON).unwrap();
    library.ask(library.twin, 60);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
            keeper: library.ana,
            cardnumber: "200".to_owned(),
            today: date(2026, 12, 21),
        })),
    );
    assert_eq!(
        library.state(library.ana),
        Some(ErasureState::Waiting { asked_at: at(60) })
    );
    assert_eq!(
        library.count("SELECT count(*) FROM patron_erasure_requests"),
        1
    );
}

#[test]
fn an_unknown_patron_asks_nothing() {
    let library = Library::open();
    let command = ErasureCommand::Ask {
        patron: PatronId(999),
        at: at(0),
    };
    assert_eq!(
        library.store.send(command).unwrap(),
        Err(PatronRefusal::UnknownPatron)
    );
    assert!(library.store.own(PatronId(999)).unwrap().is_none());
}
