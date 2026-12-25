// SPDX-License-Identifier: GPL-3.0-or-later
//! The statements that a patron owes nothing, on SQLite: "on the date", "closing" and
//! the reversal (docs/specs/circulation/discharge.md, items 1 to 24d and 26; evolution roadmap item
//! Q-01).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod class;
mod closing;
mod oracle;
mod requests;

use elzevir_app::accounts::{ManualEntry, SendId};
use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::discharges::{
    AskDischarge, Discharge, DischargeCommand, DischargeId, DischargeRefusal, Discharges,
    IssueDischarge, ReverseDischarge,
};
use elzevir_app::enrolments_ending::{EndingFilter, EndingReader};
use elzevir_app::loans::LoanDesk;
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::restrictions::HeldRestriction;
use elzevir_domain::account::ManualKind;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::discharge::{DischargeKind, DischargeObstacle};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn at(day: i8) -> Zoned {
    date(2026, 12, day)
        .at(11, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

/// One branch and one category, with the statements turned on.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let submit = |command| store.submit(command).unwrap().wait().unwrap();
    let WriteOutput::Catalog(CatalogOutput::Branch(branch)) =
        submit(WriteCommand::Catalog(CatalogCommand::CreateBranch {
            name: "Central".to_owned(),
        }))
    else {
        panic!("no branch");
    };
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Estudante".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let library = Library {
        dir,
        store,
        branch,
        category,
    };
    library.sql("UPDATE circulation_settings SET use_discharge = 1");
    library
}

impl Library {
    /// What no command of this test writes, straight to the file.
    fn sql(&self, sql: &str) {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db"))
            .unwrap()
            .execute_batch(sql)
            .unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn submit(&self, command: WriteCommand) -> WriteOutput {
        self.store.submit(command).unwrap().wait().unwrap()
    }

    fn person(&self, card: &str) -> PatronId {
        let added = self.submit(WriteCommand::Patrons(PatronCommand::Add(Box::new(
            PatronFields {
                cardnumber: card.to_owned(),
                surname: "Ficticio".to_owned(),
                first_name: None,
                preferred_name: None,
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
            },
        ))));
        let WriteOutput::Patrons(PatronOutput::Added(patron)) = added else {
            panic!("no patron");
        };
        patron
    }

    fn owes(&self, patron: PatronId, cents: i64, kind: ManualKind) {
        self.submit(WriteCommand::Circulation(CirculationCommand::PostManual(
            ManualEntry {
                patron,
                kind,
                amount: Money(cents),
                reason: "Cópias".to_owned(),
                barcode: None,
                desk: self.branch,
                at: at(10),
                send: SendId::parse(&format!(
                    "{:032x}{cents:031x}{}",
                    patron.0,
                    u8::from(kind == ManualKind::Credit)
                ))
                .unwrap(),
            },
        )));
    }

    fn send(&self, command: DischargeCommand) -> Result<DischargeId, DischargeRefusal> {
        let sent = self
            .store
            .submit(WriteCommand::Circulation(CirculationCommand::Discharge(
                command,
            )))
            .unwrap()
            .wait();
        match sent {
            Ok(WriteOutput::Circulation(CirculationOutput::Discharge(id))) => Ok(id),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Discharge(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn asked(&self, patron: PatronId, day: i8) -> IssueDischarge {
        IssueDischarge {
            patron,
            desk: self.branch,
            at: at(day),
        }
    }

    fn issue(&self, patron: PatronId, day: i8) -> Result<DischargeId, DischargeRefusal> {
        self.send(DischargeCommand::IssueOnDate(self.asked(patron, day)))
    }

    fn close(&self, patron: PatronId, day: i8) -> Result<DischargeId, DischargeRefusal> {
        self.send(DischargeCommand::Close(self.asked(patron, day)))
    }

    fn ask(
        &self,
        patron: PatronId,
        kind: DischargeKind,
        day: i8,
    ) -> Result<DischargeId, DischargeRefusal> {
        self.send(DischargeCommand::Ask(AskDischarge {
            patron,
            kind,
            desk: None,
            at: at(day),
        }))
    }

    fn reverse(
        &self,
        patron: PatronId,
        discharge: DischargeId,
        (day, reason): (i8, &str),
    ) -> Result<DischargeId, DischargeRefusal> {
        self.send(DischargeCommand::Reverse(ReverseDischarge {
            patron,
            discharge,
            reason: reason.to_owned(),
            desk: self.branch,
            at: at(day),
        }))
    }

    /// Holds of `patron`, one for each code of [`elzevir_domain::hold::Found`] or none, each
    /// on a title of its own.
    fn holds(&self, patron: PatronId, found: &[Option<&str>]) {
        for found in found {
            let found = found.map_or("NULL".to_owned(), |code| format!("'{code}'"));
            self.sql(&format!(
                "PRAGMA foreign_keys = OFF;
                 INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority,
                                    placed_on, created_at, found)
                 SELECT {}, 1000 + coalesce(max(id), 0), NULL, 1, 1, '2026-12-01',
                        '2026-12-01T10:00:00-03:00[America/Sao_Paulo]', {found} FROM holds",
                patron.0
            ));
        }
    }

    fn held(&self, patron: PatronId, day: i8) -> Vec<HeldRestriction> {
        self.store.restrictions(patron, at(day).date()).unwrap()
    }

    fn text(&self, sql: &str) -> String {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    fn issued(&self, patron: PatronId) -> Vec<Discharge> {
        self.store.discharges(patron).unwrap()
    }
}

#[test]
fn a_statement_on_the_date_is_issued_any_number_of_times_and_changes_nothing_else() {
    let library = library();
    let ana = library.person("FICT0001");
    let record = "SELECT count(*) FROM patrons WHERE id = 1 AND row_version =
                  (SELECT min(row_version) FROM patrons)";
    let before = library.count(record);
    library.issue(ana, 10).unwrap();
    library.issue(ana, 20).unwrap();
    let [second, first] = <[Discharge; 2]>::try_from(library.issued(ana)).unwrap();
    assert_eq!(
        (first.issued, second.issued, first.kind, first.branch),
        (
            at(10),
            at(20),
            DischargeKind::OnDate,
            Some("Central".to_owned())
        )
    );
    assert!(first.code.is_some() && first.code != second.code);
    assert_eq!(library.count(record), before);
    assert_eq!(library.count("SELECT count(*) FROM patron_restrictions"), 0);
    // Item 26: both show in the patron's History.
    let logged = format!(
        "SELECT count(*) FROM audit_log l JOIN audit_entities e ON e.audit_seq = l.seq
         WHERE l.kind = 'circ.issue_discharge' AND e.entity_kind = {} AND e.entity_id = {}",
        AuditEntity::Patron.number(),
        ana.0
    );
    assert_eq!(library.count(&logged), 2);
}

#[test]
fn a_loan_and_a_debt_stop_it_together_and_a_credit_does_not_pay_by_itself() {
    let library = library();
    let ana = library.person("FICT0001");
    library.owes(ana, 1, ManualKind::Charge);
    library.sql(
        "PRAGMA foreign_keys = OFF;
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         VALUES (1, 1, 1, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]',
                 '2026-12-15T23:59:00-03:00[America/Sao_Paulo]', 1)",
    );
    assert_eq!(
        library.issue(ana, 10),
        Err(DischargeRefusal::Obstacles(vec![
            DischargeObstacle::Loans(1),
            DischargeObstacle::Debt(Money(1)),
        ]))
    );
    library.sql("DELETE FROM loans");
    library.owes(ana, 500, ManualKind::Credit);
    assert_eq!(
        library.issue(ana, 10),
        Err(DischargeRefusal::Obstacles(vec![DischargeObstacle::Debt(
            Money(1)
        )]))
    );
    assert!(library.issued(ana).is_empty());
    library.sql("UPDATE account_lines SET outstanding = 0");
    library.issue(ana, 10).unwrap();
}

#[test]
fn what_a_guarantee_owes_is_told_and_stops_nothing() {
    let library = library();
    let (mother, son) = (library.person("FICT0001"), library.person("FICT0002"));
    library.owes(son, 250, ManualKind::Charge);
    library.sql(
        "INSERT INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
         VALUES (2, 1, 'Mãe')",
    );
    assert_eq!(library.store.guarantees_owe(mother).unwrap(), Money(250));
    assert_eq!(library.store.guarantees_owe(son).unwrap(), Money(0));
    library.issue(mother, 10).unwrap();
}

#[test]
fn a_library_that_does_not_issue_them_refuses_and_keeps_the_ones_it_issued() {
    let library = library();
    let ana = library.person("FICT0001");
    library.issue(ana, 10).unwrap();
    library.sql("UPDATE circulation_settings SET use_discharge = NULL");
    assert_eq!(library.issue(ana, 11), Err(DischargeRefusal::NotOffered));
    assert_eq!(library.issued(ana).len(), 1);
    library.sql("UPDATE circulation_settings SET use_discharge = 1");
    assert_eq!(
        library.issue(PatronId(99), 11),
        Err(DischargeRefusal::UnknownPatron)
    );
}

#[test]
fn a_statement_is_in_the_copy_of_the_data_and_goes_with_the_person() {
    let library = library();
    let (ana, twin) = (library.person("FICT0001"), library.person("FICT0002"));
    library.issue(ana, 10).unwrap();
    library.issue(twin, 11).unwrap();
    let code = library.issued(ana)[0].code.clone().unwrap();
    let copy = library.store.export(ana).unwrap().unwrap();
    assert_eq!(copy["discharges"][0]["code"], code.as_str());
    assert_eq!(copy["discharges"][0]["branch_name"], "Central");
    library.submit(WriteCommand::Patrons(PatronCommand::Anonymize(ana)));
    assert!(library.issued(ana).is_empty());
    assert_eq!(library.issued(twin).len(), 1);
    assert_eq!(library.issue(ana, 12), Err(DischargeRefusal::UnknownPatron));
    // The code is nowhere else, the audit log included.
    let left = format!(
        "SELECT count(*) FROM audit_log WHERE command LIKE '%{}%'",
        code.as_str()
    );
    assert_eq!(library.count(&left), 0);
}

#[test]
fn a_statement_moves_with_the_record_a_merge_keeps() {
    let library = library();
    let (kept, gone) = (library.person("FICT0001"), library.person("FICT0002"));
    library.issue(gone, 10).unwrap();
    let before = library.issued(gone);
    library.submit(WriteCommand::Patrons(PatronCommand::Enrolment(
        EnrolmentCommand::Merge {
            keeper: kept,
            cardnumber: "FICT0002".to_owned(),
            today: date(2026, 12, 20),
        },
    )));
    assert_eq!(library.issued(kept), before);
}
