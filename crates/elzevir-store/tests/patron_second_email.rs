// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's second e-mail address and which one the notices go to, through the real store
//! (docs/specs/circulation/patrons.md, items 75 to 81).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::password_recovery::{PasswordRecoveries, RecoveryKey};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronField, PatronFields, PatronOutput,
    PatronRefusal, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::{DueNotice, DueNotices};
use elzevir_domain::notice_email::NoticeEmail;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

const HOME: Option<&str> = Some("ana@home.example");
const WORK: Option<&str> = Some("ana@work.example");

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
    fn fields(&self, cardnumber: &str, email: Option<&str>, second: Option<&str>) -> PatronFields {
        PatronFields {
            cardnumber: cardnumber.to_owned(),
            surname: "Souza".to_owned(),
            first_name: Some("Ana".to_owned()),
            preferred_name: None,
            external_id: None,
            cpf: None,
            date_of_birth: None,
            email: email.map(str::to_owned),
            second_email: second.map(str::to_owned),
            phone: None,
            mobile_number: None,
            address: None,
            branch: self.branch,
            category: self.category,
            enrolled: date(2026, 1, 31),
            expires: Some(date(2027, 1, 20)),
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

    fn kept(&self, patron: PatronId) -> (Option<String>, Option<String>) {
        let fields = self.store.patron(patron).unwrap().unwrap().fields;
        (fields.email, fields.second_email)
    }

    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// The choice, as the choices screen saves it.
    fn choose(&self, choice: NoticeEmail) {
        let changed = self
            .sql()
            .execute(
                "UPDATE circulation_settings SET notice_email = ?1",
                [choice.name()],
            )
            .unwrap();
        assert_eq!(changed, 1, "{choice:?}");
    }

    /// Runs the notices of the end of the enrolment from the start: where each patron's
    /// went, by card.
    fn told(&self) -> Vec<(String, String, Option<String>)> {
        self.sql()
            .execute_batch(
                "DELETE FROM notices; DELETE FROM daily_runs;
                 UPDATE circulation_settings SET membership_expiry_days_notice = 30;",
            )
            .unwrap();
        let at = date(2026, 12, 21)
            .at(8, 0, 0, 0)
            .in_tz("America/Bahia")
            .unwrap();
        let run = CirculationCommand::QueueExpiryNotices { at, phone: false };
        let done = submit(&self.store, WriteCommand::Circulation(run)).unwrap();
        assert!(
            matches!(
                done,
                WriteOutput::Circulation(CirculationOutput::ExpiryNoticesQueued { .. })
            ),
            "{done:?}"
        );
        let connection = self.sql();
        let mut statement = connection
            .prepare(
                "SELECT p.cardnumber, n.transport, n.to_address FROM notices n
                 JOIN patrons p ON p.id = n.patron_id ORDER BY p.cardnumber, n.id",
            )
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn wants_the_end(&self, patron: PatronId) {
        let notices = DueNotices {
            expiry: Some(DueNotice::email(false)),
            ..DueNotices::default()
        };
        let command = PatronCommand::SetDueNotices { patron, notices };
        submit(&self.store, WriteCommand::Patrons(command)).unwrap();
    }
}

/// Item 75.
#[test]
fn the_second_address_is_another_one_and_follows_the_rule_of_the_first() {
    let library = library();
    let owned = |text: Option<&str>| text.map(str::to_owned);
    for (card, first, second, kept) in [
        ("1", HOME, Some(" ana@work.example "), (HOME, WORK)),
        ("2", HOME, Some("Ana@Home.example"), (HOME, None)),
        ("3", None, WORK, (None, WORK)),
        ("4", HOME, Some("   "), (HOME, None)),
    ] {
        let patron = library.add(library.fields(card, first, second)).unwrap();
        assert_eq!(library.kept(patron), (owned(kept.0), owned(kept.1)));
    }
    let long = format!("ana@{}.example", "a".repeat(254));
    for wrong in ["ana", "@work.example", "ana@", long.as_str()] {
        assert_eq!(
            library.add(library.fields("5", HOME, Some(wrong))),
            Err(PatronRefusal::BadField(PatronField::SecondEmail)),
            "{wrong}"
        );
    }
}

/// Items 76 to 78 and edge cases 12 and 13: the notice goes where the choice says, prints
/// when it finds no address, and the record says the same.
#[test]
fn the_notices_go_to_the_address_of_the_choice() {
    use NoticeEmail::{Both, First, FirstThenSecond, Second, SecondThenFirst};
    let library = library();
    let patrons = [
        library.add(library.fields("1", HOME, WORK)).unwrap(),
        library.add(library.fields("2", HOME, None)).unwrap(),
        library.add(library.fields("3", None, WORK)).unwrap(),
    ];
    for patron in patrons {
        library.wants_the_end(patron);
    }
    let both = Some("ana@home.example, ana@work.example");
    // A new library has the first, or the second when there is no first.
    let new_library = library.told();
    for (choice, wanted) in [
        (FirstThenSecond, [HOME, HOME, WORK]),
        (SecondThenFirst, [WORK, HOME, WORK]),
        (First, [HOME, HOME, None]),
        (Second, [WORK, None, WORK]),
        (Both, [both, HOME, WORK]),
    ] {
        library.choose(choice);
        let told: Vec<_> = ["1", "2", "3"]
            .into_iter()
            .zip(wanted)
            .map(|(card, to)| {
                let transport = if to.is_some() { "email" } else { "print" };
                (card.to_owned(), transport.to_owned(), to.map(str::to_owned))
            })
            .collect();
        assert_eq!(library.told(), told, "{choice:?}");
        if choice == FirstThenSecond {
            assert_eq!(new_library, told, "without a choice");
        }
        for (patron, to) in patrons.into_iter().zip(wanted) {
            let record = library.store.patron(patron).unwrap().unwrap();
            assert_eq!(record.notice_email.as_deref(), to, "{choice:?}");
        }
    }
}

/// Item 79 and edge case 14.
#[test]
fn a_forgotten_password_finds_the_patron_by_either_address() {
    let library = library();
    library.add(library.fields("1", HOME, WORK)).unwrap();
    library
        .add(library.fields("2", None, Some("bia@work.example")))
        .unwrap();
    library
        .add(library.fields("3", Some("casa@home.example"), None))
        .unwrap();
    library
        .add(library.fields("4", Some("caio@home.example"), Some("casa@home.example")))
        .unwrap();
    // The choice of the notices changes nothing here.
    library.choose(NoticeEmail::Second);
    let found = |typed: &str| {
        let targets = library
            .store
            .targets(&RecoveryKey::parse(typed).unwrap())
            .unwrap();
        targets
            .into_iter()
            .map(|target| (target.cardnumber, target.email.unwrap_or_default()))
            .collect::<Vec<_>>()
    };
    let one = |card: &str, email: &str| vec![(card.to_owned(), email.to_owned())];
    assert_eq!(found("ana@HOME.example"), one("1", "ana@home.example"));
    assert_eq!(found("ana@WORK.example"), one("1", "ana@work.example"));
    assert_eq!(found("1"), one("1", "ana@home.example"));
    assert_eq!(found("2"), one("2", "bia@work.example"));
    assert_eq!(found("casa@home.example").len(), 2, "so nothing is sent");
}

/// The address leaves the record and `audit_log` with the person (lgpd.md, item 5).
#[test]
fn anonymizing_removes_the_second_address() {
    let library = library();
    let ana = library.add(library.fields("1", None, WORK)).unwrap();
    let left = || -> i64 {
        library
            .sql()
            .query_row(
                "SELECT (SELECT count(*) FROM patrons WHERE second_email IS NOT NULL)
                      + (SELECT count(*) FROM audit_log WHERE command LIKE '%work.example%')",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(left(), 2);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(ana)),
    )
    .unwrap();
    assert_eq!(left(), 0);
}

/// The migration gives nobody a second address, and may run twice.
#[test]
fn the_migration_adds_the_columns() {
    let library = library();
    let ana = library.add(library.fields("1", HOME, None)).unwrap();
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
        "ALTER TABLE patrons DROP COLUMN second_email;
         ALTER TABLE circulation_settings DROP COLUMN notice_email;
         PRAGMA user_version = 269;",
    )
    .unwrap();
    drop(open(&dir));
    back("PRAGMA user_version = 269;").unwrap();
    let library = Library {
        store: open(&dir),
        dir,
        branch,
        category,
    };
    assert_eq!(library.kept(ana), (HOME.map(str::to_owned), None));
    let refused = library
        .sql()
        .execute("UPDATE circulation_settings SET notice_email = 'MULTI'", []);
    assert!(refused.is_err(), "only the five names");
}
