// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons answer to the library's privacy policy, through the real store
//! (docs/specs/opac/privacy-policy-consent.md; evolution item W2-26).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::account_closing::ClosingCause;
use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{
    ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact, OptionName,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
use elzevir_app::patron_erasure::{ErasureCommand, ErasureRequests};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    ReadingHistory,
};
use elzevir_app::policy_answers::{Answered, PolicyAnswer, PolicyAnswers};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::{Enrolment, PatronId};
use elzevir_domain::policy_consent::PolicyConsent;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::date;
use rusqlite::Connection;

const STAFF: StaffId = StaffId(7);
const POLICY: &str = "https://example.org/privacy";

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
                    cardnumber: cardnumber.to_owned(),
                    surname: "Ávila".to_owned(),
                    first_name: Some("Ana".to_owned()),
                    preferred_name: None,
                    cpf: None,
                    external_id: None,
                    date_of_birth: None,
                    email: None,
                    second_email: None,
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

    fn answers(&self, patron: PatronId, accepted: bool, second: i64) -> Result<(), PatronRefusal> {
        let answer = PolicyAnswer {
            patron,
            accepted,
            at: at(second),
            policy_url: POLICY.to_owned(),
        };
        self.store.answer(answer).unwrap()
    }

    fn answered(&self, patron: PatronId) -> Option<(bool, Timestamp)> {
        let answered = self.store.standing(patron).unwrap().answered;
        answered.map(|Answered { accepted, at, .. }| (accepted, at))
    }

    fn choose(&self, name: &str) {
        self.database()
            .execute(
                "UPDATE circulation_settings SET policy_consent = ?1",
                [name],
            )
            .unwrap();
    }
}

/// Items 2, 4, 5 and 6: the last answer stands, the same one keeps its day, and what it
/// means follows the choice in force.
#[test]
fn an_answer_stands_until_another_and_means_what_the_choice_says() {
    let library = Library::open();
    let ana = library.ana;
    let standing = || library.store.standing(ana).unwrap();
    assert_eq!(library.store.consent().unwrap(), PolicyConsent::NotAsked);
    assert_eq!(library.answered(ana), None);
    assert!(!standing().closes() && !standing().reminds());

    library.choose("Permissive");
    assert!(standing().reminds() && !standing().closes());
    library.choose("Enforced");
    assert_eq!(library.store.consent().unwrap(), PolicyConsent::Required);
    assert!(standing().closes());

    library.answers(ana, true, 0).unwrap();
    assert!(standing().accepted() && !standing().closes() && !standing().reminds());
    library.answers(ana, true, 500).unwrap();
    assert_eq!(library.answered(ana), Some((true, at(0))));
    library.answers(ana, false, 600).unwrap();
    assert_eq!(library.answered(ana), Some((false, at(600))));
    assert!(standing().closes());
    // Item 9: with nobody asked, the answer stays and closes nothing.
    library.choose("not_asked");
    assert_eq!(library.answered(ana), Some((false, at(600))));
    assert!(!standing().closes());

    // Item 11: the patron acted, and no staff member.
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_log
             WHERE kind = 'patrons.answer_policy' AND actor IS NULL"
        ),
        3
    );
    assert_eq!(
        library.answers(PatronId(999), true, 0),
        Err(PatronRefusal::UnknownPatron)
    );
}

/// Item 10: the answer is in the export and goes when the patron is erased.
#[test]
fn the_answer_is_exported_and_goes_with_the_patron() {
    let library = Library::open();
    let ana = library.ana;
    library.answers(ana, false, 0).unwrap();
    let export = library.store.export(ana).unwrap().unwrap();
    assert_eq!(export["policy_consent"][0]["accepted"], 0);
    assert_eq!(export["policy_consent"][0]["policy_url"], POLICY);
    library
        .store
        .apply(STAFF, PatronCommand::Anonymize(ana))
        .unwrap();
    assert_eq!(
        library.count("SELECT count(*) FROM patron_policy_answers"),
        0
    );
    assert_eq!(
        library.answers(ana, true, 10),
        Err(PatronRefusal::UnknownPatron)
    );
}

/// Item 10: of two records of one person, the later answer stands, whichever gave it.
#[test]
fn merging_keeps_the_later_answer() {
    for (kept, gone, stands) in [(100, 200, (false, 200)), (300, 200, (true, 300))] {
        let library = Library::open();
        library.answers(library.ana, true, kept).unwrap();
        library.answers(library.twin, false, gone).unwrap();
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
                keeper: library.ana,
                cardnumber: "200".to_owned(),
                today: date(2026, 12, 21),
            })),
        );
        let (accepted, second) = stands;
        assert_eq!(library.answered(library.ana), Some((accepted, at(second))));
        assert_eq!(
            library.count("SELECT count(*) FROM patron_policy_answers"),
            1
        );
    }
}

/// Item 3: the preview counts who can sign in and has not accepted.
#[test]
fn the_preview_counts_who_has_still_to_accept() {
    let library = Library::open();
    let preview = || {
        library
            .store
            .impact(
                ChoiceKey::PolicyConsent,
                ChoiceValue::Option(OptionName("Enforced")),
                &jiff::Zoned::new(at(0), jiff::tz::TimeZone::UTC),
            )
            .unwrap()
    };
    let waiting = |patrons| Some(Impact::PatronsToAccept { patrons });
    assert_eq!(preview(), waiting(0), "nobody has a password");
    library
        .database()
        .execute("UPDATE patrons SET password_hash = 'hash'", [])
        .unwrap();
    assert_eq!(preview(), waiting(2));
    library.answers(library.ana, true, 0).unwrap();
    library.answers(library.twin, false, 0).unwrap();
    assert_eq!(preview(), waiting(1));
}

/// A library that asks, in its own time zone, and closes accounts after two days.
fn closing_library() -> Library {
    let library = Library::open();
    library.choose("Permissive");
    library.reflection(2);
    library
}

/// Noon of `day` where the library is, three hours behind UTC.
fn noon(day: jiff::civil::Date) -> jiff::Zoned {
    let zone = jiff::tz::TimeZone::fixed(jiff::tz::offset(-3));
    day.at(12, 0, 0, 0).to_zoned(zone).unwrap()
}

impl Library {
    fn reflection(&self, days: u32) {
        self.database()
            .execute(
                "UPDATE circulation_settings SET unsubscribe_reflection_days = ?1",
                [days],
            )
            .unwrap();
    }

    fn answers_on(&self, patron: PatronId, accepted: bool, moment: &jiff::Zoned) {
        let answer = PolicyAnswer {
            patron,
            accepted,
            at: moment.timestamp(),
            policy_url: POLICY.to_owned(),
        };
        self.store.answer(answer).unwrap().unwrap();
    }

    fn asks_erasure(&self, patron: PatronId, moment: &jiff::Zoned) {
        let ask = ErasureCommand::Ask {
            patron,
            at: moment.timestamp(),
        };
        self.store.send(ask).unwrap().unwrap();
    }

    fn holds(&self, patron: PatronId, instance: i64, priority: i64, found: Option<&str>) -> i64 {
        let database = self.database();
        database
            .execute(
                "INSERT INTO holds (patron_id, instance_id, pickup_id, placed_on, created_at,
                                    priority, found)
                 VALUES (?1, ?2, 1, '2026-12-01', '2026-12-01', ?3, ?4)",
                rusqlite::params![patron.0, instance, priority, found],
            )
            .unwrap();
        database.last_insert_rowid()
    }

    fn due(&self, now: &jiff::Zoned) -> Vec<(PatronId, ClosingCause)> {
        self.store
            .accounts_to_close(now, true)
            .unwrap()
            .into_iter()
            .map(|close| (close.patron, close.cause))
            .collect()
    }

    /// The daily run at `now`; the holds it cancelled, by account closed.
    fn run(&self, now: &jiff::Zoned) -> Vec<(PatronId, Vec<i64>)> {
        let closes = self.store.accounts_to_close(now, true).unwrap();
        closes
            .into_iter()
            .map(|close| {
                let command = WriteCommand::Patrons(PatronCommand::CloseAccount(close));
                let WriteOutput::Patrons(PatronOutput::AccountClosed(done)) =
                    submit(&self.store, command)
                else {
                    panic!("not closed");
                };
                let holds = done.holds.iter().map(|hold| hold.0).collect();
                (done.patron, holds)
            })
            .collect()
    }

    fn expires(&self, patron: PatronId) -> String {
        self.database()
            .query_row(
                "SELECT expires FROM patrons WHERE id = ?1",
                [patron.0],
                |row| row.get(0),
            )
            .unwrap()
    }
}

/// Items 14 and 15: the last day to change one's mind is whole, in the library's time zone;
/// then the enrolment ends and the holds go, once.
#[test]
fn an_account_is_closed_once_when_the_days_are_over() {
    let library = closing_library();
    let (ana, twin) = (library.ana, library.twin);
    // 23:30 of the 10th there is already the 11th in UTC.
    let late = noon(date(2026, 12, 10)).with().hour(23).minute(30);
    library.answers_on(ana, false, &late.build().unwrap());
    let waiting = library.holds(ana, 501, 0, Some("W"));
    let queued = library.holds(ana, 502, 1, None);
    let other = library.holds(twin, 502, 2, None);

    assert_eq!(library.run(&noon(date(2026, 12, 12))), []);
    assert_eq!(library.expires(ana), "2027-01-31");
    assert_eq!(
        library.run(&noon(date(2026, 12, 13))),
        [(ana, vec![waiting, queued])]
    );
    assert_eq!(library.expires(ana), "2026-12-12");
    assert!(
        library
            .store
            .standing(ana)
            .unwrap()
            .answered
            .unwrap()
            .closed
    );
    assert_eq!(library.count("SELECT count(*) FROM holds"), 1);
    assert_eq!(
        library.count(&format!("SELECT priority FROM holds WHERE id = {other}")),
        1,
        "the queue closes up"
    );
    assert_eq!(library.expires(twin), "2027-01-31");
    // The History of the patron and of each hold cancelled, with no staff actor.
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_entities e JOIN audit_log l ON l.seq = e.audit_seq
              WHERE l.kind = 'patrons.close_account' AND l.actor IS NULL"
        ),
        3
    );

    // The library renews the enrolment: the same answer closes nothing again.
    library
        .database()
        .execute("UPDATE patrons SET expires = '2027-12-31'", [])
        .unwrap();
    assert_eq!(library.run(&noon(date(2027, 1, 20))), []);
    // Accepting and refusing again is another answer.
    library.answers_on(ana, true, &noon(date(2027, 1, 20)));
    library.answers_on(ana, false, &noon(date(2027, 1, 21)));
    assert_eq!(library.run(&noon(date(2027, 1, 23))), []);
    assert_eq!(library.run(&noon(date(2027, 1, 24))), [(ana, vec![])]);
}

/// Item 14: a request to erase that waits counts its days too, whatever the library asks
/// about its policy; item 15: an enrolment that ended before keeps its end.
#[test]
fn a_request_to_erase_closes_the_account_while_it_waits() {
    let library = closing_library();
    let ana = library.ana;
    library.choose("not_asked");
    library
        .database()
        .execute("UPDATE patrons SET expires = '2026-03-01'", [])
        .unwrap();
    library.asks_erasure(ana, &noon(date(2026, 12, 10)));
    library.asks_erasure(library.twin, &noon(date(2026, 12, 10)));
    library
        .store
        .send(ErasureCommand::Withdraw(library.twin))
        .unwrap()
        .unwrap();
    let own = || library.store.own(ana).unwrap().unwrap();
    assert_eq!((own().reflection_days, own().closed), (2, false));
    assert_eq!(library.run(&noon(date(2026, 12, 13))), [(ana, vec![])]);
    assert_eq!(library.expires(ana), "2026-03-01");
    assert!(own().closed, "the request still waits for the staff");
    assert_eq!(library.run(&noon(date(2026, 12, 14))), []);
    let export = library.store.export(ana).unwrap().unwrap();
    assert!(export["erasure_request"][0]["closed_at"].is_i64());
}

/// Item 18 and the edge cases 5 and 6: who is not closed.
#[test]
fn nobody_is_closed_while_not_asked_nor_after_changing_their_mind() {
    let library = closing_library();
    let ana = library.ana;
    let (asked, run) = (noon(date(2026, 12, 10)), noon(date(2026, 12, 20)));
    library.answers_on(ana, false, &asked);
    assert_eq!(library.due(&run), [(ana, ClosingCause::PolicyRefused)]);
    // Without the address of a policy, or with the choice off.
    assert_eq!(library.store.accounts_to_close(&run, false).unwrap(), []);
    library.choose("not_asked");
    assert_eq!(library.due(&run), []);
    library.choose("Enforced");
    // Never, and more days than the calendar has.
    for days in [0, 10, u32::MAX] {
        library.reflection(days);
        assert_eq!(library.due(&run), [], "{days}");
    }
    library.reflection(9);
    let read = library.store.accounts_to_close(&run, true).unwrap();
    // The patron accepts between the reading and the writing.
    library.answers_on(ana, true, &run);
    let refused = library
        .store
        .submit(WriteCommand::Patrons(PatronCommand::CloseAccount(
            read[0].clone(),
        )))
        .unwrap()
        .wait();
    assert!(refused.is_err());
    assert_eq!(library.expires(ana), "2027-01-31");
}

/// Item 14: the preview counts each account once.
#[test]
fn the_preview_counts_the_accounts_the_next_run_closes() {
    let library = closing_library();
    let asked = noon(date(2026, 12, 10));
    library.answers_on(library.ana, false, &asked);
    library.asks_erasure(library.ana, &asked);
    library.asks_erasure(library.twin, &noon(date(2026, 12, 15)));
    let preview = |days| {
        let choice = ChoiceKey::UnsubscribeReflectionDays;
        let value = ChoiceValue::WholeNumber(days);
        let now = noon(date(2026, 12, 20));
        library.store.impact(choice, value, &now).unwrap()
    };
    let closing = |accounts| Some(Impact::AccountsToClose { accounts });
    assert_eq!(preview(0), None);
    assert_eq!(preview(4), closing(2));
    assert_eq!(preview(5), closing(1));
    assert_eq!(preview(30), closing(0));
}

/// Edge case 8: the closing goes with the answer that stands.
#[test]
fn merging_does_not_close_twice() {
    let library = closing_library();
    library.answers_on(library.twin, false, &noon(date(2026, 12, 10)));
    assert_eq!(library.run(&noon(date(2026, 12, 13))).len(), 1);
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Enrolment(EnrolmentCommand::Merge {
            keeper: library.ana,
            cardnumber: "200".to_owned(),
            today: date(2026, 12, 14),
        })),
    );
    assert_eq!(library.due(&noon(date(2026, 12, 20))), []);
}

/// The migration adds empty choices and columns, again without harm: a library that updates
/// asks nobody and closes no account until it chooses to.
#[test]
fn the_migration_asks_nobody_and_closes_no_account() {
    let library = closing_library();
    library.asks_erasure(library.ana, &noon(date(2026, 12, 10)));
    let Library { dir, store, .. } = library;
    drop(store);
    let path = dir.path().join("elzevir.db");
    let connection = Connection::open(&path).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    connection
        .execute_batch(
            "ALTER TABLE circulation_settings DROP COLUMN unsubscribe_reflection_days;
             ALTER TABLE circulation_settings DROP COLUMN policy_consent;
             ALTER TABLE patron_erasure_requests DROP COLUMN closed_at;
             DROP TABLE patron_policy_answers;",
        )
        .unwrap();
    // The first migration that has to run again; the later ones run twice without harm.
    connection
        .pragma_update(None, "user_version", version.min(278))
        .unwrap();
    drop(connection);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let policy = store.policy_in_force().unwrap();
    assert_eq!(policy.unsubscribe_reflection_days().value, 0);
    assert_eq!(store.consent().unwrap(), PolicyConsent::NotAsked);
    let run = noon(date(2027, 12, 20));
    assert_eq!(store.accounts_to_close(&run, true).unwrap(), []);
}
