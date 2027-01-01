// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice that an enrolment is about to end, through the real store
//! (docs/specs/circulation/expiry-notices.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, DueNoticeOwner};
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::notices::{NoticeAbout, NoticeQueue};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronFields, PatronOutput, PatronRefusal,
    ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::due_notice::{DueNotice, DueNotices, Transports};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::{ToSpan, Zoned};

/// The first day the tests run on.
const TODAY: Date = date(2026, 12, 21);

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn at(day: Date) -> Zoned {
    format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

/// The preferences with the message by `email`, to the phone, or both.
fn told_by(email: bool, sms: bool) -> DueNotices {
    DueNotices {
        expiry: Some(DueNotice {
            digest: false,
            by: Transports { email, sms },
        }),
        ..DueNotices::default()
    }
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
}

fn library() -> Library {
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
    )
    .unwrap();
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    let category = category(&store, "Adulto");
    Library {
        dir,
        store,
        branch,
        category,
    }
}

fn category(store: &ElzevirStore, name: &str) -> PatronCategoryId {
    let done = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Months(12),
        })),
    );
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = done else {
        panic!("no category: {done:?}");
    };
    category
}

impl Library {
    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// The choice, as the choices screen saves it.
    fn days_before(&self, days: u32) {
        self.sql()
            .execute(
                "UPDATE circulation_settings SET membership_expiry_days_notice = ?1",
                [days],
            )
            .unwrap();
    }

    /// A patron whose enrolment ends on `expires`, with an e-mail address and a number.
    fn patron(
        &self,
        cardnumber: &str,
        expires: Date,
        (email, mobile): (Option<&str>, Option<&str>),
    ) -> PatronId {
        let done = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: email.map(str::to_owned),
                phone: None,
                mobile_number: mobile.map(|number| number.to_owned().try_into().unwrap()),
                address: None,
                branch: self.branch,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: Some(expires),
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        );
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = done else {
            panic!("no patron: {done:?}");
        };
        patron
    }

    fn wants(&self, patron: PatronId, notices: DueNotices) {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron,
                notices,
                read: None,
            }),
        )
        .unwrap();
    }

    fn require(&self, always: bool) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(
                CategoryChange::SetExpiryNotice {
                    category: self.category,
                    always,
                },
            )),
        )
    }

    /// Runs the queue on `day`; how many notices it queued.
    fn run(&self, day: Date, phone: bool) -> usize {
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::QueueExpiryNotices {
                at: at(day),
                phone,
            }),
        );
        let Ok(WriteOutput::Circulation(CirculationOutput::ExpiryNoticesQueued { queued })) = done
        else {
            panic!("not run: {done:?}");
        };
        queued
    }

    /// Each notice queued: card, transport, where it goes and the end it tells.
    fn queued(&self) -> Vec<(String, String, Option<String>, String)> {
        let connection = self.sql();
        let mut statement = connection
            .prepare(
                "SELECT p.cardnumber, n.transport, n.to_address, n.expires
                 FROM notices n JOIN patrons p ON p.id = n.patron_id
                 WHERE n.kind = 'MEMBERSHIP_EXPIRY' ORDER BY n.id",
            )
            .unwrap();
        statement
            .query_map([], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn row(
    card: &str,
    transport: &str,
    to: Option<&str>,
    expires: &str,
) -> (String, String, Option<String>, String) {
    (
        card.to_owned(),
        transport.to_owned(),
        to.map(str::to_owned),
        expires.to_owned(),
    )
}

/// Items 4 and 6, edge cases 1, 2 and 8.
#[test]
fn the_run_tells_once_the_patrons_whose_enrolment_ends_on_the_day_of_the_choice() {
    let library = library();
    library.days_before(30);
    for (card, days) in [("0029", 29), ("0030", 30), ("0031", 31)] {
        let patron = library.patron(card, TODAY + days.days(), (Some(" ana@example.org "), None));
        library.wants(patron, told_by(true, false));
    }
    // The same day without the message, and with it but anonymized.
    library.patron("0032", TODAY + 30.days(), (Some("bia@example.org"), None));
    let gone = library.patron("0033", TODAY + 30.days(), (None, None));
    library.wants(gone, told_by(true, false));
    library
        .sql()
        .execute(
            "UPDATE patrons SET anonymized_at = '2026-12-01T00:00:00Z' WHERE id = ?1",
            [gone.0],
        )
        .unwrap();
    assert_eq!(library.run(TODAY, false), 1);
    let told = [row("0030", "email", Some("ana@example.org"), "2027-01-20")];
    assert_eq!(library.queued(), told);
    assert_eq!(library.run(TODAY, false), 0);
    // Renewed afterwards: the notice keeps the date it was queued with.
    library
        .sql()
        .execute(
            "UPDATE patrons SET expires = '2028-01-20' WHERE cardnumber = '0030'",
            [],
        )
        .unwrap();
    assert_eq!(library.queued(), told);
    let [pending] = library
        .store
        .pending_emails(10)
        .unwrap()
        .try_into()
        .unwrap();
    assert!(
        matches!(pending.about, NoticeAbout::EnrolmentEnding(day) if day == date(2027, 1, 20)),
        "{:?}",
        pending.about
    );
}

/// Item 5 and edge cases 3 and 4.
#[test]
fn a_run_makes_up_for_the_days_the_server_was_off() {
    let library = library();
    for days in 0..=14_i64 {
        let patron = library.patron(
            &format!("{days:04}"),
            TODAY + (30 + days).days(),
            (Some("ana@example.org"), None),
        );
        library.wants(patron, told_by(true, false));
    }
    // The choice off: nothing, and turning it on starts at the day.
    assert_eq!(library.run(TODAY, false), 0);
    library.days_before(30);
    assert_eq!(library.run(TODAY + 1.day(), false), 1);
    // Off for two days.
    assert_eq!(library.run(TODAY + 4.days(), false), 3);
    // Off for nine: the last seven and the day itself.
    assert_eq!(library.run(TODAY + 14.days(), false), 8);
    let cards: Vec<String> = library.queued().into_iter().map(|told| told.0).collect();
    assert_eq!(
        cards,
        [
            "0001", "0002", "0003", "0004", "0007", "0008", "0009", "0010", "0011", "0012", "0013",
            "0014"
        ]
    );
}

/// Items 3 and 6, edge cases 5 to 7.
#[test]
fn the_notice_goes_as_the_patron_wants_or_as_the_category_requires() {
    let library = library();
    library.days_before(30);
    let ends = TODAY + 30.days();
    let (email, mobile) = (Some("ana@example.org"), Some("+5571999990000"));
    for (card, reach, wanted) in [
        ("1", (email, mobile), Some(told_by(true, true))),
        ("2", (None, None), Some(told_by(true, true))),
        ("3", (email, None), None),
        ("4", (None, mobile), None),
        ("5", (None, None), None),
    ] {
        let patron = library.patron(card, ends, reach);
        if let Some(wanted) = wanted {
            library.wants(patron, wanted);
        }
    }
    let day = "2027-01-20";
    let wanted = [
        row("1", "email", email, day),
        row("1", "mobile", mobile, day),
        row("2", "print", None, day),
    ];
    // A category that does not require it: only who asked.
    assert_eq!(library.run(TODAY, true), 3);
    assert_eq!(library.queued(), wanted);
    let again = |phone| {
        library
            .sql()
            .execute_batch("DELETE FROM notices; DELETE FROM daily_runs;")
            .unwrap();
        library.run(TODAY, phone);
        library.queued()
    };
    library.require(true).unwrap();
    assert!(
        library
            .store
            .categories()
            .unwrap()
            .iter()
            .all(|category| category.expiry_notice)
    );
    let required = |four| {
        let mut all = wanted.to_vec();
        all.extend([
            row("3", "email", email, day),
            four,
            row("5", "print", None, day),
        ]);
        all
    };
    assert_eq!(again(true), required(row("4", "mobile", mobile, day)));
    // A library without a channel to phones prints it.
    assert_eq!(again(false), required(row("4", "print", None, day)));
}

/// Item 8 and edge case 9.
#[test]
fn the_preview_counts_who_ends_on_the_day_and_who_would_be_told() {
    let library = library();
    let ends = TODAY + 30.days();
    let reach = (Some("ana@example.org"), None);
    let wants = library.patron("1", ends, reach);
    library.wants(wants, told_by(true, false));
    library.patron("2", ends, reach);
    let preview = |days| {
        library
            .store
            .impact(
                ChoiceKey::MembershipExpiryDaysNotice,
                ChoiceValue::WholeNumber(days),
                &at(TODAY),
            )
            .unwrap()
    };
    let told = |told| {
        Some(Impact::PatronsToTell {
            day: ends,
            ending: 2,
            told,
        })
    };
    assert_eq!(preview(30), told(1));
    library.require(true).unwrap();
    assert_eq!(preview(30), told(2));
    assert_eq!(preview(0), None);
    assert_eq!(preview(u32::MAX), None);
    library.days_before(u32::MAX);
    assert_eq!(library.run(TODAY, false), 0);
}

/// Item 15 and edge cases 11 and 12: who has the warning on the screens, now and with the
/// number previewed.
#[test]
fn the_preview_counts_who_has_the_warning() {
    let library = library();
    let nowhere = (None, None);
    for (card, left) in [("1", -1), ("2", 0), ("3", 10), ("4", 30), ("5", 31)] {
        library.patron(card, TODAY + left.days(), nowhere);
    }
    let preview = |days| {
        library
            .store
            .impact(
                ChoiceKey::NotifyBorrowerDeparture,
                ChoiceValue::WholeNumber(days),
                &at(TODAY),
            )
            .unwrap()
    };
    // Koha's default, 30, holds until the library saves its own.
    for (days, after) in [(0, 0), (1, 1), (10, 2), (30, 3), (31, 4), (u32::MAX, 4)] {
        assert_eq!(
            preview(days),
            Some(Impact::EnrolmentsEnding { now: 3, after }),
            "{days}"
        );
    }
    library
        .sql()
        .execute(
            "UPDATE circulation_settings SET notify_borrower_departure = 0",
            [],
        )
        .unwrap();
    assert_eq!(
        preview(10),
        Some(Impact::EnrolmentsEnding { now: 0, after: 2 })
    );
}

/// Items 2, 3 and 10: a new patron starts with the category's preference, a category that
/// is gone is refused, and the change of the requirement is in the category's History.
#[test]
fn a_category_gives_the_preference_and_records_the_requirement() {
    let library = library();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetDueNotices {
            category: library.category,
            notices: told_by(true, false),
            read: None,
        }),
    )
    .unwrap();
    let patron = library.patron("1", TODAY + 30.days(), (None, None));
    assert_eq!(
        library
            .store
            .due_notices(DueNoticeOwner::Patron(patron))
            .unwrap(),
        told_by(true, false)
    );
    library.require(true).unwrap();
    let recorded: i64 = library
        .sql()
        .query_row(
            "SELECT count(*) FROM audit_log WHERE kind = 'patrons.set_category_expiry_notice'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(recorded, 1);
    let unknown = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(
            CategoryChange::SetExpiryNotice {
                category: PatronCategoryId(999),
                always: true,
            },
        )),
    );
    assert!(
        matches!(
            unknown,
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(
                PatronRefusal::UnknownCategory
            )))
        ),
        "{unknown:?}"
    );
}

/// Migration 236 rebuilds the notices, their texts and the preferences for the new kinds,
/// and keeps what the library already had.
#[test]
fn the_migration_keeps_the_notices_the_texts_and_the_preferences() {
    let library = library();
    let patron = library.patron("1", TODAY, (Some("ana@example.org"), None));
    let had = DueNotices {
        hold: Some(DueNotice::email(false)),
        ..DueNotices::default()
    };
    library.wants(patron, had);
    let Library { dir, store, .. } = library;
    drop(store);
    let path = dir.path().join("elzevir.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "INSERT INTO notices (patron_id, kind, branch_id, transport, to_address, status, day,
                                  created_at, sent_at)
                 SELECT id, 'CHECKIN', branch_id, 'email', email, 'sent', '2026-12-01',
                        '2026-12-01T10:00:00Z', '2026-12-01T11:00:00Z' FROM patrons;
             INSERT INTO notice_texts VALUES ('HOLD', 'Reserva', 'Venha buscar');
             INSERT INTO notice_short_texts VALUES ('HOLD', 'Venha buscar');
             DELETE FROM due_notice_preferences WHERE kind IN ('REQUEST', 'RECALL');
             ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors;
             PRAGMA user_version = 235;",
        )
        .unwrap();
    drop(connection);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    assert_eq!(
        store.due_notices(DueNoticeOwner::Patron(patron)).unwrap(),
        // The messages about requests to other libraries and about a loan asked back start on
        // (migrations 459 and 495).
        DueNotices {
            request: Some(DueNotice::email(false)),
            recall: Some(DueNotice::email(false)),
            ..had
        }
    );
    let kept: String = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT n.kind || ' ' || n.status || ' ' || n.sent_at || ' ' || t.subject || ' ' || s.body
             FROM notices n, notice_texts t, notice_short_texts s",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        kept,
        "CHECKIN sent 2026-12-01T11:00:00Z Reserva Venha buscar"
    );
}
