// SPDX-License-Identifier: GPL-3.0-or-later
//! A person enrolling themselves from the OPAC through the real store
//! (docs/specs/opac/patron-account.md, items 35 to 40).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, PatronRefusal, ReadingHistory,
    Retention, RetentionApplied, WaitingPatrons,
};
use elzevir_app::self_registration::{SelfRegistration, SelfRegistrations};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::{SignedDuration, Timestamp};
use rusqlite::Connection;

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    waiting: PatronCategoryId,
}

fn category(store: &ElzevirStore, name: &str) -> PatronCategoryId {
    let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(1),
        })),
    ) else {
        panic!("no category");
    };
    category
}

/// Two branches, a waiting category and Ana, card `000123`, born on 2 January 2000.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let mut branches = ["Central", "Bairro"].map(|name| {
        let WriteOutput::Catalog(CatalogOutput::Branch(branch)) = submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::CreateBranch {
                name: name.to_owned(),
            }),
        ) else {
            panic!("no branch");
        };
        branch
    });
    branches.sort_by_key(|branch| branch.0);
    let [branch, _] = branches;
    let adults = category(&store, "Adulto");
    let waiting = category(&store, "Cadastro pelo catálogo");
    submit(
        &store,
        WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
            cardnumber: "000123".to_owned(),
            surname: "Ávila".to_owned(),
            first_name: Some("Ana".to_owned()),
            cpf: None,
            date_of_birth: Some(date(2000, 1, 2)),
            email: None,
            phone: None,
            mobile_number: None,
            address: None,
            branch,
            category: adults,
            enrolled: date(2026, 1, 31),
            expires: None,
            staff_note: None,
            reading_history: ReadingHistory::NotKept,
            extra: Vec::new(),
        }))),
    );
    Library {
        dir,
        store,
        branch,
        waiting,
    }
}

fn person(library: &Library, surname: &str, born: Option<Date>) -> SelfRegistration {
    SelfRegistration {
        surname: surname.to_owned(),
        first_name: "Ana".to_owned(),
        date_of_birth: born,
        email: Some("ana@example.org".to_owned()),
        phone: None,
        address: None,
        branch: library.branch,
        category: library.waiting,
        enrolled: date(2026, 12, 5),
        password_hash: "$argon2id$synthetic".to_owned(),
    }
}

fn row(library: &Library, cardnumber: &str) -> (i64, String, String, Option<String>) {
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT category_id, enrolled, expires, password_hash FROM patrons
             WHERE cardnumber = ?1",
            [cardnumber],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap()
}

#[test]
fn a_person_gets_the_next_card_number_in_the_waiting_category() {
    let library = library();
    let first = library
        .store
        .register(person(&library, "Souza", None))
        .unwrap()
        .unwrap();
    assert_eq!(first.cardnumber, "124");
    let (category, enrolled, expires, hash) = row(&library, "124");
    assert_eq!(category, library.waiting.0);
    assert_eq!(
        (enrolled.as_str(), expires.as_str()),
        ("2026-12-05", "2027-01-05")
    );
    assert_eq!(hash.as_deref(), Some("$argon2id$synthetic"));
    let second = library
        .store
        .register(person(&library, "Lima", None))
        .unwrap()
        .unwrap();
    assert_eq!(second.cardnumber, "125");
    let audit: Vec<String> = Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .prepare("SELECT command FROM audit_log WHERE kind = 'patrons.self_register'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(audit.len(), 2);
    assert!(
        audit
            .iter()
            .all(|line| !line.contains("Souza") && !line.contains("argon2"))
    );
}

#[test]
fn a_possible_duplicate_or_a_bad_field_saves_nothing() {
    let library = library();
    for born in [None, Some(date(2000, 1, 2))] {
        assert_eq!(
            library
                .store
                .register(person(&library, "ÁVILA", born))
                .unwrap(),
            Err(PatronRefusal::PossibleDuplicate)
        );
    }
    // Another date of birth is another person.
    let other = library
        .store
        .register(person(&library, "Ávila", Some(date(2001, 1, 2))))
        .unwrap();
    assert!(other.is_ok());
    let mut late = person(&library, "Rocha", Some(date(2027, 1, 1)));
    assert!(matches!(
        library.store.register(late.clone()).unwrap(),
        Err(PatronRefusal::BadField(_))
    ));
    late.date_of_birth = None;
    late.category = PatronCategoryId(9999);
    assert_eq!(
        library.store.register(late).unwrap(),
        Err(PatronRefusal::UnknownCategory)
    );
    let count: i64 = Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM patrons", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 2);
}

#[test]
fn the_offer_names_the_category_and_the_branches() {
    let library = library();
    let offer = library
        .store
        .registration_offer("Cadastro pelo catálogo", &[])
        .unwrap();
    assert_eq!(offer.category, library.waiting);
    let names: Vec<&str> = offer
        .branches
        .iter()
        .map(|(_, name)| name.as_str())
        .collect();
    assert_eq!(names, ["Bairro", "Central"]);
    let one = library
        .store
        .registration_offer("Cadastro pelo catálogo", &["Central".to_owned()])
        .unwrap();
    assert_eq!(one.branches, vec![(library.branch, "Central".to_owned())]);
    assert!(library.store.registration_offer("Visitante", &[]).is_err());
    assert!(
        library
            .store
            .registration_offer("Adulto", &["Norte".to_owned()])
            .is_err()
    );
}

fn count(library: &Library, sql: &str) -> i64 {
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_request_waits_two_days_for_its_link_and_works_once() {
    let library = library();
    let asked: Timestamp = "2026-12-05T12:00:00Z".parse().unwrap();
    let key = key_hash("bia");
    library
        .store
        .request(key.clone(), person(&library, "Souza", None), asked)
        .unwrap()
        .unwrap();
    assert_eq!(
        count(&library, "SELECT count(*) FROM patrons"),
        1,
        "no patron yet"
    );
    assert!(library.store.waiting(&key, asked).unwrap());
    let ends = asked + SignedDuration::from_hours(48);
    assert!(!library.store.waiting(&key, ends).unwrap());
    // A possible duplicate is refused at once.
    assert_eq!(
        library
            .store
            .request(key_hash("ana"), person(&library, "Ávila", None), asked)
            .unwrap(),
        Err(PatronRefusal::PossibleDuplicate)
    );
    let later = asked + SignedDuration::from_hours(47);
    let registered = library
        .store
        .confirm(key.clone(), later, date(2026, 12, 7))
        .unwrap()
        .unwrap();
    let (category, enrolled, _, hash) = row(&library, &registered.cardnumber);
    assert_eq!(category, library.waiting.0);
    assert_eq!(enrolled, "2026-12-07", "enrolled on the day of the click");
    assert_eq!(hash.as_deref(), Some("$argon2id$synthetic"));
    assert_eq!(
        library
            .store
            .confirm(key, later, date(2026, 12, 7))
            .unwrap(),
        Err(PatronRefusal::RegistrationGone)
    );
    // A late link does nothing, and a withdrawn one is gone.
    let late = key_hash("late");
    library
        .store
        .request(late.clone(), person(&library, "Lima", None), asked)
        .unwrap()
        .unwrap();
    assert_eq!(
        library
            .store
            .confirm(late, ends, date(2026, 12, 7))
            .unwrap(),
        Err(PatronRefusal::RegistrationGone)
    );
    let withdrawn = key_hash("withdrawn");
    library
        .store
        .request(withdrawn.clone(), person(&library, "Rocha", None), asked)
        .unwrap()
        .unwrap();
    library.store.withdraw(withdrawn.clone()).unwrap();
    assert!(!library.store.waiting(&withdrawn, asked).unwrap());
    let audit: Vec<String> = Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .prepare("SELECT command FROM audit_log WHERE kind LIKE 'patrons.%registration'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    // Refused writes leave no line: three requests, a confirmation and a withdrawal.
    assert_eq!(audit.len(), 5, "{audit:?}");
    assert!(audit.iter().all(|line| !line.contains("Souza")
        && !line.contains("argon2")
        && !line.contains(&withdrawn)));
}

#[test]
fn waiting_patrons_go_after_their_days_unless_something_holds_them() {
    let library = library();
    let enrol = |surname: &str, enrolled| {
        let mut typed = person(&library, surname, None);
        typed.enrolled = enrolled;
        library.store.register(typed).unwrap().unwrap()
    };
    let old = enrol("Souza", date(2026, 11, 1));
    let owing = enrol("Lima", date(2026, 11, 1));
    let recent = enrol("Rocha", date(2026, 12, 1));
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, branch_id,
                                        created_at, updated_at)
             VALUES (?1, 'OVERDUE', 500, 500, ?2, '2026-11-02', '2026-11-02')",
            [owing.patron.0, library.branch.0],
        )
        .unwrap();
    // A request that ended days ago goes too.
    let asked: Timestamp = "2026-11-01T12:00:00Z".parse().unwrap();
    library
        .store
        .request(key_hash("old"), person(&library, "Melo", None), asked)
        .unwrap()
        .unwrap();
    let output = library
        .store
        .submit(WriteCommand::Patrons(PatronCommand::ApplyRetention {
            today: date(2026, 12, 5),
            retention: Retention {
                waiting: Some(WaitingPatrons {
                    category: library.waiting,
                    days: 30,
                }),
                registration_requests: true,
                ..Retention::default()
            },
        }))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        output,
        WriteOutput::Patrons(PatronOutput::RetentionApplied(RetentionApplied {
            ran: true,
            kept: 1,
            waiting: 1,
            ..RetentionApplied::default()
        }))
    );
    let anonymized = |patron: i64| {
        count(
            &library,
            &format!("SELECT anonymized_at IS NOT NULL FROM patrons WHERE id = {patron}"),
        )
    };
    assert_eq!(
        [old.patron.0, owing.patron.0, recent.patron.0].map(anonymized),
        [1, 0, 0]
    );
    assert_eq!(
        count(
            &library,
            "SELECT count(*) FROM patron_registration_requests"
        ),
        0
    );
}
