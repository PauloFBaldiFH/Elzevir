// SPDX-License-Identifier: GPL-3.0-or-later
//! A person enrolling themselves from the OPAC through the real store
//! (docs/specs/opac/patron-account.md, items 35 to 40).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::patron_enrolment::{EnrolmentCommand, EnrolmentOutput};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, PatronRefusal, ReadingHistory,
    Retention, RetentionApplied, WaitingPatrons,
};
use elzevir_app::registries::RegistryChange;
use elzevir_app::self_registration::{
    RegistrationRequest, SelfRegistration, SelfRegistrations, WAITING_PAGE,
};
use elzevir_app::system_health::{FiledName, FiledNameOf};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::{DueNotice, DueNotices, Transports};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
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
            preferred_name: None,
            second_email: None,
            external_id: None,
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
        preferred_name: None,
        date_of_birth: born,
        email: Some("ana@example.org".to_owned()),
        phone: None,
        address: None,
        branch: library.branch,
        category: library.waiting,
        enrolled: date(2026, 12, 5),
        password_hash: "$argon2id$synthetic".to_owned(),
        accepted_policy: None,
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

/// Item 37a: off, a family shares an address; on, nobody registers with one on file, whatever
/// its case, now or when the link is opened.
#[test]
fn an_e_mail_on_file_refuses_only_when_the_library_asks_for_it() {
    let library = library();
    let register = |surname: &str, email: Option<&str>| {
        let mut person = person(&library, surname, None);
        person.email = email.map(ToOwned::to_owned);
        library.store.register(person).unwrap()
    };
    register("Souza", Some("casa@example.org")).unwrap();
    register("Lima", Some("casa@example.org")).unwrap();
    let keep = |surname: &str, key_hash: &str| {
        let mut person = person(&library, surname, None);
        person.email = Some("nova@example.org".to_owned());
        PatronCommand::RegistrationRequest(RegistrationRequest::Keep {
            key_hash: key_hash.to_owned(),
            registration: Box::new(person),
            at: Timestamp::UNIX_EPOCH,
        })
    };
    let run = |command| {
        library
            .store
            .submit(WriteCommand::Patrons(command))
            .unwrap()
            .wait()
            .is_ok()
    };
    assert!(run(keep("Dias", "a")));

    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::MigrateKoha {
            values: vec![(
                Choice(ChoiceKey::SelfRegistrationUniqueEmail),
                ChoiceValue::Boolean(true),
            )],
        }),
    );
    assert_eq!(
        register("Rocha", Some("Casa@Example.org")),
        Err(PatronRefusal::EmailTaken)
    );
    register("Rocha", None).unwrap();
    register("Reis", Some("nova@example.org")).unwrap();
    assert!(!run(keep("Melo", "b")));
    // Asked before the other registered, and confirmed after.
    assert!(!run(PatronCommand::RegistrationRequest(
        RegistrationRequest::Confirm {
            key_hash: "a".to_owned(),
            at: Timestamp::UNIX_EPOCH,
            today: date(2026, 12, 5),
        }
    )));
}

#[test]
fn the_offer_names_the_category_and_the_branches() {
    let library = library();
    let offer = library
        .store
        .registration_offer("Cadastro pelo catálogo", &[])
        .unwrap()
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
        .unwrap()
        .unwrap();
    assert_eq!(one.branches, vec![(library.branch, "Central".to_owned())]);
    // A name the register does not have closes the offer, and a branch among others only
    // leaves the list (item 35).
    let offer = |category: &str, branches: &[&str]| {
        let branches: Vec<String> = branches.iter().map(|name| (*name).to_owned()).collect();
        library
            .store
            .registration_offer(category, &branches)
            .unwrap()
    };
    assert_eq!(offer("Visitante", &[]), None);
    assert_eq!(offer("Adulto", &["Norte"]), None);
    let left = offer("Adulto", &["Norte", "Central"]).unwrap();
    assert_eq!(left.branches, one.branches);
}

/// The names of the file that the registers do not have, for the page of the system's health
/// (docs/specs/operations/system-health.md, item 12a).
#[test]
fn the_names_of_the_file_that_are_gone_are_told() {
    let library = library();
    let name = |of, name: &str| FiledName {
        of,
        name: name.to_owned(),
    };
    let filed = [
        name(FiledNameOf::RegistrationCategory, "Visitante"),
        name(FiledNameOf::RegistrationBranch, "Central"),
        name(FiledNameOf::RegistrationBranch, "Norte"),
        name(FiledNameOf::SuggestionsCategory, "Adulto"),
        name(FiledNameOf::SuggestionsCategory, "Infantil"),
    ];
    let gone = library.store.names_gone(&filed).unwrap();
    let names: Vec<&str> = gone.iter().map(|gone| gone.name.as_str()).collect();
    assert_eq!(names, ["Visitante", "Norte", "Infantil"]);
    // A mark of the library stands over the names of self-registration.
    library
        .store
        .submit(WriteCommand::Patrons(PatronCommand::ChangeCategory(
            CategoryChange::SetWaiting {
                category: library.waiting,
                waits: true,
            },
        )))
        .unwrap()
        .wait()
        .unwrap();
    let gone = library.store.names_gone(&filed).unwrap();
    assert_eq!(gone, vec![filed[4].clone()]);
}

/// The library's marks say where new patrons go: one category at most, and any branch while
/// none is marked (item 35).
#[test]
fn the_marks_name_one_category_and_the_branches_or_all_of_them() {
    let library = library();
    let store = &library.store;
    let mark = |category, waits| {
        store
            .submit(WriteCommand::Patrons(PatronCommand::ChangeCategory(
                CategoryChange::SetWaiting { category, waits },
            )))
            .unwrap()
            .wait()
    };
    assert_eq!(store.marked().unwrap(), None);
    mark(library.waiting, true).unwrap();
    let every = store.marked().unwrap().unwrap();
    assert_eq!(every.category, library.waiting);
    assert_eq!(every.branches.len(), 2);
    let offer = |offered| {
        submit(
            store,
            WriteCommand::Catalog(CatalogCommand::ChangeRegistry(
                RegistryChange::Registration {
                    branch: library.branch,
                    offered,
                },
            )),
        );
    };
    offer(true);
    let one = store.marked().unwrap().unwrap();
    assert_eq!(one.branches, vec![(library.branch, "Central".to_owned())]);
    // Marking another takes the mark from the first.
    let other = category(store, "Visitante");
    mark(other, true).unwrap();
    assert_eq!(store.waiting_category().unwrap(), Some(other));
    let marks = "SELECT count(*) FROM patron_categories WHERE registration_waits = 1";
    assert_eq!(count(&library, marks), 1);
    mark(other, false).unwrap();
    offer(false);
    assert_eq!(store.marked().unwrap(), None);
    assert!(matches!(
        mark(PatronCategoryId(9_999), true),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::UnknownCategory
        )))
    ));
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

fn accept(
    library: &Library,
    patron: PatronId,
    category: PatronCategoryId,
) -> Result<EnrolmentOutput, PatronRefusal> {
    let command = EnrolmentCommand::AcceptRegistration {
        patron,
        waiting: library.waiting,
        category,
    };
    match library
        .store
        .submit(WriteCommand::Patrons(PatronCommand::Enrolment(command)))
        .unwrap()
        .wait()
    {
        Ok(WriteOutput::Patrons(PatronOutput::Enrolment(output))) => Ok(output),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Only the due date's message, by the transport given.
fn on_due_date(by: Transports) -> DueNotices {
    DueNotices {
        due: Some(DueNotice { digest: false, by }),
        ..DueNotices::default()
    }
}

/// The transports of the patron's due date message, `email sms`.
fn due_message(library: &Library, patron: PatronId) -> Option<String> {
    Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT max(email || ' ' || sms) FROM due_notice_preferences
             WHERE patron_id = ?1 AND kind = 'DUE'",
            [patron.0],
            |row| row.get(0),
        )
        .unwrap()
}

#[test]
fn staff_confirm_a_registration_into_a_category() {
    let library = library();
    let year = {
        let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category))) = submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                name: "Estudante".to_owned(),
                enrolment: Enrolment::Months(12),
            })),
        ) else {
            panic!("no category");
        };
        category
    };
    let sms = Transports {
        email: false,
        sms: true,
    };
    for (category, by) in [(library.waiting, Transports::EMAIL), (year, sms)] {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetDueNotices {
                category,
                notices: on_due_date(by),
                read: None,
            }),
        );
    }
    let enrol = |surname: &str| {
        let typed = person(&library, surname, None);
        library.store.register(typed).unwrap().unwrap()
    };
    let souza = enrol("Souza");
    let lima = enrol("Lima");
    // Lima chose no message at all; the choice stays.
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::SetDueNotices {
            patron: lima.patron,
            notices: DueNotices::default(),
            read: None,
        }),
    );

    // The waiting category and one that does not exist change nothing.
    for wrong in [library.waiting, PatronCategoryId(9999)] {
        assert_eq!(
            accept(&library, souza.patron, wrong),
            Err(PatronRefusal::UnknownCategory)
        );
    }
    assert_eq!(
        library
            .store
            .waiting_count(elzevir_app::staff::StaffId(0), library.waiting)
            .unwrap(),
        2
    );

    assert_eq!(
        accept(&library, souza.patron, year),
        Ok(EnrolmentOutput::RegistrationAccepted {
            patron: souza.patron,
            expires: date(2027, 12, 5),
        })
    );
    let (category, enrolled, expires, hash) = row(&library, &souza.cardnumber);
    assert_eq!(category, year.0);
    assert_eq!(
        (enrolled.as_str(), expires.as_str()),
        ("2026-12-05", "2027-12-05"),
        "the new category's period, from the registration"
    );
    assert_eq!(
        hash.as_deref(),
        Some("$argon2id$synthetic"),
        "the password stays"
    );
    assert_eq!(due_message(&library, souza.patron).as_deref(), Some("0 1"));

    accept(&library, lima.patron, year).unwrap();
    assert_eq!(due_message(&library, lima.patron), None);

    // Someone already confirmed them; a patron who never was is unknown.
    assert_eq!(
        accept(&library, souza.patron, year),
        Err(PatronRefusal::RegistrationNotWaiting)
    );
    assert_eq!(
        accept(&library, PatronId(9999), year),
        Err(PatronRefusal::UnknownPatron)
    );
    assert_eq!(
        library
            .store
            .waiting_count(elzevir_app::staff::StaffId(0), library.waiting)
            .unwrap(),
        0
    );
    assert_eq!(
        count(
            &library,
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.accept_registration'"
        ),
        2,
        "refusals leave no line"
    );
}

#[test]
fn the_list_and_its_count_show_the_same_registrations() {
    let library = library();
    let patrons = WAITING_PAGE + 2;
    for number in 0..patrons {
        let mut typed = person(&library, &format!("Sobrenome{number}"), None);
        // The last one registered first.
        typed.enrolled = if number + 1 == patrons {
            date(2026, 12, 1)
        } else {
            date(2026, 12, 5)
        };
        library.store.register(typed).unwrap().unwrap();
    }
    let first = library
        .store
        .waiting_patrons(elzevir_app::staff::StaffId(0), library.waiting, 0)
        .unwrap();
    assert_eq!(first.rows.len(), WAITING_PAGE);
    assert_eq!(first.total, patrons as u64);
    let oldest = first.rows.first().unwrap();
    assert_eq!(oldest.surname, format!("Sobrenome{}", patrons - 1));
    assert_eq!(oldest.branch, "Central");
    assert_eq!(oldest.enrolled, date(2026, 12, 1));
    let second = library
        .store
        .waiting_patrons(
            elzevir_app::staff::StaffId(0),
            library.waiting,
            WAITING_PAGE,
        )
        .unwrap();
    assert_eq!(second.rows.len(), 2);

    // An anonymized patron is in neither, and Ana's category does not wait.
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(oldest.patron)),
    );
    let after = library
        .store
        .waiting_patrons(elzevir_app::staff::StaffId(0), library.waiting, 0)
        .unwrap();
    assert_eq!(after.total, patrons as u64 - 1);
    assert_eq!(
        library
            .store
            .waiting_count(elzevir_app::staff::StaffId(0), library.waiting)
            .unwrap(),
        after.total
    );
    assert!(after.rows.iter().all(|row| row.surname != "Ávila"));
}
