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
use elzevir_app::notices::{NoticeId, NoticeOutcome, NoticeQueue as _};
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

    /// The e-mail notices that wait: where each goes, and who gets it in copy.
    fn waiting(&self) -> Vec<(Option<String>, Vec<String>)> {
        let pending = self.store.pending_emails(10).unwrap();
        pending
            .into_iter()
            .map(|notice| (notice.to, notice.copies))
            .collect()
    }

    fn mark(&self, notice: NoticeId, outcome: NoticeOutcome) {
        let at = date(2026, 12, 21)
            .at(9, 0, 0, 0)
            .in_tz("America/Bahia")
            .unwrap();
        let command = CirculationCommand::MarkNotice {
            notice,
            outcome,
            at,
        };
        submit(&self.store, WriteCommand::Circulation(command)).unwrap();
    }

    /// The address each notice keeps, and to how many guarantors it went, by card.
    fn guarantors_told(&self) -> Vec<(Option<String>, i64)> {
        let connection = self.sql();
        let mut statement = connection
            .prepare(
                "SELECT n.to_address, n.guarantors FROM notices n
                 JOIN patrons p ON p.id = n.patron_id ORDER BY p.cardnumber",
            )
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn wants_the_end(&self, patron: PatronId) {
        let notices = DueNotices {
            expiry: Some(DueNotice::email(false)),
            ..DueNotices::default()
        };
        let command = PatronCommand::SetDueNotices {
            patron,
            notices,
            read: None,
        };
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
         PRAGMA user_version = 277;",
    )
    .unwrap();
    drop(open(&dir));
    back("PRAGMA user_version = 277;").unwrap();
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

/// A patron with an address and three guarantors, one without an address; one without an
/// address and two guarantors, whose id it gives; and one with neither.
fn guaranteed(library: &Library) -> PatronId {
    let add = |card: &str, first, second| library.add(library.fields(card, first, second)).unwrap();
    let mother = add("mother", Some("mother@home.example"), None);
    let father = add("father", None, Some("father@work.example"));
    let aunt = add("aunt", None, None);
    let [child, young, alone] = [("child", HOME), ("young", None), ("zoe", None)]
        .map(|(card, first)| add(card, first, None));
    for patron in [child, young, alone] {
        library.wants_the_end(patron);
    }
    for (guarantee, guarantor) in [
        (child, aunt),
        (child, mother),
        (child, father),
        (young, mother),
        (young, father),
    ] {
        library
            .sql()
            .execute(
                "INSERT INTO patron_guarantors (guarantee_id, guarantor_id, relationship)
                 VALUES (?1, ?2, 'family')",
                [guarantee.0, guarantor.0],
            )
            .unwrap();
    }
    young
}

fn copy_to_guarantors(library: &Library, on: bool) {
    library
        .sql()
        .execute(
            "UPDATE circulation_settings SET copy_to_guarantors = ?1",
            [on],
        )
        .unwrap();
}

/// guarantors.md, items 21 and 22: the guarantors get what the patron gets, and one of them
/// in the place of a patron without an address.
#[test]
fn the_notices_also_go_to_the_guarantors_while_the_library_chose_so() {
    let library = library();
    let young = guaranteed(&library);
    let owned = |text: &str| Some(text.to_owned());
    let to = |card: &str, address: Option<String>| {
        let way = if address.is_some() { "email" } else { "print" };
        (card.to_owned(), way.to_owned(), address)
    };
    let address = || library.store.patron(young).unwrap().unwrap().notice_email;
    // Off, as in Koha: the guarantors are not told, and the young one's waits on paper.
    let child = to("child", owned("ana@home.example"));
    assert_eq!(
        library.told(),
        [child.clone(), to("young", None), to("zoe", None)]
    );
    assert_eq!(library.waiting(), [(child.2.clone(), Vec::new())]);
    assert_eq!(address(), None);

    copy_to_guarantors(&library, true);
    let mother = owned("mother@home.example");
    assert_eq!(
        library.told(),
        [child.clone(), to("young", mother.clone()), to("zoe", None)]
    );
    let father = "father@work.example".to_owned();
    assert_eq!(
        library.waiting(),
        [
            (
                child.2,
                vec!["mother@home.example".to_owned(), father.clone()]
            ),
            (mother.clone(), vec![father])
        ]
    );
    assert_eq!(address(), mother);
}

/// guarantors.md, item 25: the notice keeps to how many guarantors it went, and no address of
/// theirs once it goes.
#[test]
fn a_notice_keeps_how_many_guarantors_got_it_and_not_where() {
    let library = library();
    let young = guaranteed(&library);
    let owned = |text: &str| Some(text.to_owned());
    copy_to_guarantors(&library, true);
    library.told();
    for copies in [2, 1] {
        let notice = library.store.pending_emails(1).unwrap()[0].id;
        library.mark(notice, NoticeOutcome::SentWithCopies(copies));
    }
    assert_eq!(
        library.guarantors_told(),
        [(owned("ana@home.example"), 2), (None, 2), (None, 0)]
    );
    // Sent again, it counts from the start.
    let notice: i64 = library
        .sql()
        .query_row(
            "SELECT id FROM notices WHERE patron_id = ?1",
            [young.0],
            |row| row.get(0),
        )
        .unwrap();
    let notice = NoticeId(notice);
    let again = CirculationCommand::ResendNotice { notice };
    submit(&library.store, WriteCommand::Circulation(again)).unwrap();
    let mother = owned("mother@home.example");
    assert_eq!(library.guarantors_told()[1], (mother.clone(), 0));
    // The library stops: what waits for the first guarantor goes to that one alone.
    copy_to_guarantors(&library, false);
    assert_eq!(library.waiting(), [(mother, Vec::new())]);
    library.mark(notice, NoticeOutcome::Sent);
    assert_eq!(library.guarantors_told()[1], (None, 1));
}
