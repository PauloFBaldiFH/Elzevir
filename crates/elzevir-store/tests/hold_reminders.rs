// SPDX-License-Identifier: GPL-3.0-or-later
//! The reminder of a hold waiting for pickup, through the real store
//! (docs/specs/circulation/hold-reminder.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput};
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue, CirculationSettingsStore, Impact};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::HoldCancellation;
use elzevir_app::notice_center::{ResendRefusal, RunName};
use elzevir_app::notices::{NoticeAbout, NoticeId, NoticeOutcome, NoticeQueue, PendingNotice};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::tasks::Unread;
use elzevir_app::waiting_holds::{WaitingAction, WaitingHoldsChange};
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::due_notice::{DueNotice, DueNotices, Transports};
use elzevir_domain::hold::HoldId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};
use jiff::{ToSpan, Zoned};

/// The first day the tests run on.
const TODAY: Date = date(2026, 12, 21);
const ANA: Option<&str> = Some("ana@example.org");
const PHONE: Option<&str> = Some("+5571999990000");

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

/// The preferences with the reminder by `email`, to the phone, or both.
fn reminded_by(email: bool, sms: bool) -> DueNotices {
    DueNotices {
        hold_reminder: Some(DueNotice {
            digest: false,
            by: Transports { email, sms },
        }),
        ..DueNotices::default()
    }
}

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

fn named(store: &ElzevirStore, table: CodeTable, code: &str, name: &str) {
    submit(
        store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table,
            code: code.to_owned(),
            name: name.to_owned(),
        }])),
    )
    .unwrap();
}

/// A library that reminds two days before the last day.
fn library() -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    named(&store, CodeTable::Branch, "B1", "Central");
    named(&store, CodeTable::Branch, "B2", "Anexo");
    named(&store, CodeTable::ItemType, "P1", "Livros");
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let (central, annex) = (branch("Central"), branch("Anexo"));
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    let Ok(WriteOutput::Catalog(CatalogOutput::Record { instance, .. })) = submit(
        &store,
        WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: "Dom Casmurro".to_owned(),
            work_description: elzevir_domain::statement::Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: "Dom Casmurro".to_owned(),
                ..NewInstance::default()
            },
        }))),
    ) else {
        panic!("no record");
    };
    let library = Library {
        dir,
        store,
        central,
        annex,
        category,
        instance,
    };
    library.days_before(2);
    library
}

impl Library {
    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// The choice, as the choices screen saves it.
    fn days_before(&self, days: u32) {
        self.sql()
            .execute(
                "UPDATE circulation_settings SET hold_reminder_days = ?1",
                [days],
            )
            .unwrap();
    }

    fn patron(
        &self,
        cardnumber: &str,
        (email, mobile): (Option<&str>, Option<&str>),
        notices: DueNotices,
    ) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                preferred_name: None,
                second_email: None,
                external_id: None,
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: Some("Ana".to_owned()),
                cpf: None,
                date_of_birth: None,
                email: email.map(str::to_owned),
                phone: None,
                mobile_number: mobile.map(|number| number.to_owned().try_into().unwrap()),
                address: None,
                branch: self.central,
                category: self.category,
                enrolled: date(2026, 1, 31),
                expires: None,
                staff_note: None,
                reading_history: ReadingHistory::NotKept,
                extra: Vec::new(),
            }))),
        ) else {
            panic!("no patron");
        };
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron,
                notices,
                read: None,
            }),
        )
        .unwrap();
        patron
    }

    /// A hold of `patron` set aside at `branch` until `until`, with a new Item `barcode`.
    fn waits(
        &self,
        patron: PatronId,
        branch: BranchId,
        barcode: &str,
        until: Option<Date>,
    ) -> HoldId {
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    issue_statement: None,
                    enumeration: None,
                    chronology: None,
                    barcode: Some(barcode.to_owned()),
                    inventory_number: None,
                    home_branch: "B1".to_owned(),
                    holding_branch: "B1".to_owned(),
                    item_type: "P1".to_owned(),
                    call_number: None,
                    location: None,
                    collection: None,
                    price: None,
                    replacement_price: None,
                    copy_number: None,
                    status: ItemStatus::default(),
                    acquired_on: None,
                    notes: ItemNotes::default(),
                    origin: elzevir_app::catalog::ItemOrigin::default(),
                },
            }))),
        )
        .unwrap();
        let connection = self.sql();
        connection
            .execute(
                "INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority,
                                    placed_on, created_at, found, waiting_since, expires_on)
                 SELECT ?1, instance_id, id, ?2, 0, '2026-12-10', '2026-12-10T10:00:00Z', 'W',
                        '2026-12-17', ?3
                 FROM items WHERE barcode = ?4",
                rusqlite::params![
                    patron.0,
                    branch.0,
                    until.map(|day| day.to_string()),
                    barcode
                ],
            )
            .unwrap();
        HoldId(connection.last_insert_rowid())
    }

    /// Runs the queue on `day`; how many reminders it queued and took away.
    fn run(&self, day: Date) -> (usize, usize) {
        let (queued, dropped, unread) = self.run_leaving(day);
        assert_eq!(unread, [], "every hold can be read");
        (queued, dropped)
    }

    /// The same, with the holds it could not read.
    fn run_leaving(&self, day: Date) -> (usize, usize, Vec<Unread>) {
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::QueueHoldReminders { at: at(day) }),
        );
        let Ok(WriteOutput::Circulation(CirculationOutput::HoldRemindersQueued {
            queued,
            dropped,
            unread,
        })) = done
        else {
            panic!("not run: {done:?}");
        };
        (queued, dropped, unread)
    }

    /// Each reminder stored: card, transport, where it goes, the last day and the barcodes.
    fn queued(&self) -> Vec<String> {
        let connection = self.sql();
        let mut statement = connection
            .prepare(
                "SELECT p.cardnumber || ' ' || n.transport || ' ' || coalesce(n.to_address, '-')
                        || ' ' || b.name || ' ' || n.hold_until || ' ' ||
                        (SELECT group_concat(i.barcode, ',' ORDER BY i.barcode)
                         FROM notice_items x JOIN items i ON i.id = x.item_id
                         WHERE x.notice_id = n.id)
                 FROM notices n JOIN patrons p ON p.id = n.patron_id
                                JOIN branches b ON b.id = n.branch_id
                 WHERE n.kind = 'HOLD_REMINDER' ORDER BY n.id",
            )
            .unwrap();
        statement
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// What the sender of e-mail would take: the last day and the barcodes of each.
    fn to_send(&self) -> Vec<(Date, Vec<String>)> {
        let told = |notice: PendingNotice| {
            let NoticeAbout::HoldReminder(until) = notice.about else {
                panic!("not a reminder: {notice:?}");
            };
            let barcodes = notice.items.into_iter().map(|item| item.barcode).collect();
            (until, barcodes)
        };
        let pending = self.store.pending_emails(10).unwrap();
        pending.into_iter().map(told).collect()
    }

    fn act(&self, hold: HoldId, action: WaitingAction) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ActOnWaitingHolds(WaitingHoldsChange {
                holds: vec![hold],
                action,
                at: at(TODAY),
            })),
        )
        .unwrap();
    }

    fn resend(&self) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        let notice: i64 = self
            .sql()
            .query_row("SELECT max(id) FROM notices", [], |row| row.get(0))
            .unwrap();
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::ResendNotice {
                notice: NoticeId(notice),
            }),
        )
    }
}

/// Items 3 to 5, edge cases 1, 2, 4, 8 and 9.
#[test]
fn the_run_reminds_once_of_the_holds_whose_last_day_is_as_far_as_the_choice() {
    let library = library();
    let ana = library.patron("1", (ANA, None), reminded_by(true, false));
    let bia = library.patron("2", (ANA, None), DueNotices::default());
    let day = TODAY + 2.days();
    for (barcode, until) in [
        ("A1", Some(TODAY + 1.day())),
        ("A2", Some(day)),
        ("A3", Some(TODAY + 3.days())),
        ("A4", Some(day)),
        ("A5", None),
    ] {
        library.waits(ana, library.central, barcode, until);
    }
    library.waits(ana, library.annex, "A6", Some(day));
    library.waits(bia, library.central, "B1", Some(day));
    assert_eq!(library.run(TODAY), (2, 0));
    let told = [
        "1 email ana@example.org Central 2026-12-23 A2,A4",
        "1 email ana@example.org Anexo 2026-12-23 A6",
    ];
    assert_eq!(library.queued(), told);
    assert_eq!(library.run(TODAY), (0, 0));
    assert_eq!(library.queued(), told);
    assert_eq!(
        library.to_send(),
        [
            (day, vec!["A2".to_owned(), "A4".to_owned()]),
            (day, vec!["A6".to_owned()])
        ]
    );
    // The notice center says when the run went through and what it queued.
    let runs = library.store.runs().unwrap();
    let run = runs
        .iter()
        .find(|run| run.name == RunName::HoldReminders)
        .unwrap();
    assert_eq!((run.day, run.queued), (Some(TODAY), Some(2)));
}

/// docs/specs/operations/tasks.md, item 6a.
#[test]
fn a_hold_that_cannot_be_read_is_left_and_the_others_are_reminded() {
    let library = library();
    let day = TODAY + 2.days();
    let holds = [("1", "A1"), ("2", "A2"), ("3", "A3")].map(|(cardnumber, barcode)| {
        let patron = library.patron(cardnumber, (ANA, None), reminded_by(true, false));
        library.waits(patron, library.central, barcode, Some(day))
    });
    assert_eq!(library.run(TODAY - 2.days()), (0, 0));
    // Between the two days this run looks at, and no day at all.
    library
        .sql()
        .execute(
            "UPDATE holds SET expires_on = '2026-12-22x' WHERE id = ?1",
            [holds[1].0],
        )
        .unwrap();
    assert_eq!(
        library.run_leaving(TODAY),
        (2, 0, vec![Unread::Hold(holds[1].0)])
    );
}

/// Item 4 and edge case 3; the choice off sends none, and on again starts at the day.
#[test]
fn a_run_makes_up_for_the_days_off_but_never_for_a_day_past() {
    let library = library();
    let ana = library.patron("1", (ANA, None), reminded_by(true, false));
    for days in 0..=9_i64 {
        let until = Some(TODAY + days.days());
        library.waits(ana, library.central, &format!("A{days}"), until);
    }
    library.days_before(0);
    assert_eq!(library.run(TODAY), (0, 0));
    library.days_before(2);
    assert_eq!(library.run(TODAY), (1, 0));
    // Off for four days: from that day's own last day to two days later, not the 23rd's
    // next days, which are past.
    let later = TODAY + 5.days();
    assert_eq!(library.run(later), (3, 1));
    let days: Vec<Date> = library.to_send().into_iter().map(|told| told.0).collect();
    assert_eq!(
        days,
        [TODAY + 2.days(), later, later + 1.day(), later + 2.days()][1..]
    );
}

/// Item 6 and edge case 7.
#[test]
fn the_reminder_goes_as_the_patron_wants_or_on_one_paper() {
    let library = library();
    let until = Some(TODAY + 2.days());
    for (card, reach) in [
        ("1", (ANA, PHONE)),
        ("2", (None, PHONE)),
        ("3", (None, None)),
    ] {
        let patron = library.patron(card, reach, reminded_by(true, true));
        library.waits(patron, library.central, &format!("I{card}"), until);
    }
    assert_eq!(library.run(TODAY), (5, 0));
    assert_eq!(
        library.queued(),
        [
            "1 email ana@example.org Central 2026-12-23 I1",
            "1 mobile +5571999990000 Central 2026-12-23 I1",
            "2 print - Central 2026-12-23 I2",
            "2 mobile +5571999990000 Central 2026-12-23 I2",
            "3 print - Central 2026-12-23 I3",
        ]
    );
    assert_eq!(
        library
            .store
            .pending_prints(elzevir_app::staff::StaffId(0), 10)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(library.store.pending_mobiles(10).unwrap().len(), 2);
}

/// Item 8 and edge case 5: the staff change the last day before the reminder goes.
#[test]
fn a_reminder_of_a_day_that_changed_is_not_sent_and_the_new_day_has_its_own() {
    let library = library();
    let ana = library.patron("1", (ANA, None), reminded_by(true, false));
    let hold = library.waits(ana, library.central, "A1", Some(TODAY + 2.days()));
    assert_eq!(library.run(TODAY), (1, 0));
    assert_eq!(library.to_send().len(), 1);
    let later = TODAY + 6.days();
    library.act(hold, WaitingAction::ChangeLastDay(later));
    assert_eq!(library.to_send(), []);
    // Taken away by the next hourly run, the same day.
    assert_eq!(library.run(TODAY), (0, 1));
    assert_eq!(library.queued(), Vec::<String>::new());
    assert_eq!(library.run(TODAY + 1.day()), (0, 0));
    assert_eq!(library.run(TODAY + 4.days()), (1, 0));
    assert_eq!(library.to_send(), [(later, vec!["A1".to_owned()])]);
}

/// Items 8 and 9, edge case 6: a hold cancelled, and one picked up.
#[test]
fn a_reminder_tells_only_of_the_holds_that_still_wait() {
    let library = library();
    let ana = library.patron("1", (ANA, None), reminded_by(true, false));
    let until = TODAY + 2.days();
    let first = library.waits(ana, library.central, "A1", Some(until));
    let second = library.waits(ana, library.central, "A2", Some(until));
    assert_eq!(library.run(TODAY), (1, 0));
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::CancelHold(HoldCancellation {
            patron: ana,
            hold: first,
            at: at(TODAY),
            by_patron: false,
            reason: None,
        })),
    )
    .unwrap();
    // It goes with the hold that is left.
    assert_eq!(library.to_send(), [(until, vec!["A2".to_owned()])]);
    assert_eq!(library.run(TODAY), (0, 0));
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::MarkNotice {
            notice: library.store.pending_emails(1).unwrap()[0].id,
            outcome: NoticeOutcome::Sent,
            at: at(TODAY),
        }),
    )
    .unwrap();
    // Still true, it may go again; with the hold picked up, it may not.
    library.resend().unwrap();
    library
        .sql()
        .execute_batch("UPDATE notices SET status = 'sent'")
        .unwrap();
    library.act(second, WaitingAction::Cancel(None));
    let refused = library.resend();
    assert!(
        matches!(
            &refused,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal)))
                if refusal.to_string() == ResendRefusal::NoLongerWaiting.to_string()
        ),
        "{refused:?}"
    );
    // What was sent stays on record.
    assert_eq!(library.run(TODAY), (0, 0));
    assert_eq!(library.queued().len(), 1);
}

/// Item 10 and edge case 8.
#[test]
fn the_preview_counts_the_holds_their_patrons_and_who_would_be_told() {
    let library = library();
    let day = TODAY + 3.days();
    let ana = library.patron("1", (ANA, None), reminded_by(true, false));
    let bia = library.patron("2", (ANA, None), DueNotices::default());
    library.waits(ana, library.central, "A1", Some(day));
    library.waits(ana, library.annex, "A2", Some(day));
    library.waits(bia, library.central, "B1", Some(day));
    let preview = |days| {
        library
            .store
            .impact(
                ChoiceKey::HoldReminderDays,
                ChoiceValue::WholeNumber(days),
                &at(TODAY),
            )
            .unwrap()
    };
    let counted = |day, holds, patrons, told| {
        Some(Impact::HoldsToRemind {
            day,
            holds,
            patrons,
            told,
        })
    };
    assert_eq!(preview(3), counted(day, 3, 2, 1));
    assert_eq!(preview(4), counted(TODAY + 4.days(), 0, 0, 0));
    assert_eq!(preview(0), None);
    assert_eq!(preview(u32::MAX), None);
    library.days_before(u32::MAX);
    assert_eq!(library.run(TODAY), (0, 0));
}

/// The migration adds an empty choice, again without harm: a library that updates sends
/// no reminder until it chooses the days.
#[test]
fn the_migration_leaves_the_reminder_off() {
    let Library { dir, store, .. } = library();
    drop(store);
    let path = dir.path().join("elzevir.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "ALTER TABLE circulation_settings DROP COLUMN hold_reminder_days;
             PRAGMA user_version = 246;",
        )
        .unwrap();
    drop(connection);
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    assert_eq!(
        store.policy_in_force().unwrap().hold_reminder_days().value,
        0
    );
}
