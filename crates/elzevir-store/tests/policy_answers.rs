// SPDX-License-Identifier: GPL-3.0-or-later
//! What patrons answer to the library's privacy policy, through the real store
//! (docs/specs/opac/privacy-policy-consent.md; evolution item W2-26).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogOutput};
use elzevir_app::circulation_settings::{
    ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact, OptionName,
};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::patron_enrolment::EnrolmentCommand;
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
        answered.map(|Answered { accepted, at }| (accepted, at))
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
