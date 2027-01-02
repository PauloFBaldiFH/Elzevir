// SPDX-License-Identifier: GPL-3.0-or-later
//! The notices before and on the due date through the real store
//! (docs/specs/circulation/due-notices.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, DueNoticeOwner, RuleChange,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::CheckoutRequest;
use elzevir_app::notices::{NoticeAbout, NoticeQueue};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, PatronRefusal, ReadingHistory,
};
use elzevir_app::tasks::Unread;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::{
    AdvanceNotice, DueNotice, DueNotices, DueNoticesError, Transports,
};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn at(day: &str) -> Zoned {
    format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
        .parse()
        .unwrap()
}

fn before(days: u8, digest: bool) -> DueNotices {
    DueNotices {
        advance: Some(AdvanceNotice::email(days, digest)),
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
    submit(
        &store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![
                ("maxissueqty".to_owned(), Some("9".to_owned())),
                ("issuelength".to_owned(), Some("14".to_owned())),
            ],
        })),
    )
    .unwrap();
    Library {
        dir,
        store,
        central,
        annex,
        category,
        instance,
    }
}

impl Library {
    fn patron(&self, cardnumber: &str, email: Option<&str>) -> PatronId {
        self.reached(cardnumber, email, None)
    }

    /// A patron with an e-mail address and a mobile number.
    fn reached(&self, cardnumber: &str, email: Option<&str>, mobile: Option<&str>) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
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
        patron
    }

    /// Lends a new Item to the patron at the desk on `day`: due 14 days later.
    fn lend(&self, barcode: &str, patron: PatronId, desk: BranchId, day: &str) {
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
        let done = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.to_owned(),
                desk,
                on_site: false,
                confirmed: false,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: at(day),
            })),
        );
        assert!(
            matches!(
                done,
                Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(_)))
            ),
            "{done:?}"
        );
    }

    fn set(
        &self,
        owner: DueNoticeOwner,
        notices: DueNotices,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        let command = match owner {
            DueNoticeOwner::Patron(patron) => WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron,
                notices,
                read: None,
            }),
            DueNoticeOwner::Category(category) => {
                WriteCommand::Circulation(CirculationCommand::SetDueNotices {
                    category,
                    notices,
                    read: None,
                })
            }
        };
        submit(&self.store, command)
    }

    fn run(&self, day: &str) -> usize {
        let (queued, unread) = self.run_leaving(day);
        assert_eq!(unread, [], "every loan can be read");
        queued
    }

    /// The same, with the loans it could not read.
    fn run_leaving(&self, day: &str) -> (usize, Vec<Unread>) {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::QueueDueNotices { at: at(day) }),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::DueNoticesQueued {
                queued,
                unread,
            })) => (queued, unread),
            other => panic!("{other:?}"),
        }
    }

    /// Each notice queued: kind, branch, status and its barcodes.
    fn queued(&self) -> Vec<(String, i64, String, String)> {
        let connection = rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap();
        let mut statement = connection
            .prepare(
                "SELECT n.kind, n.branch_id, n.status, group_concat(i.barcode, ',')
                 FROM notices n JOIN notice_items x ON x.notice_id = n.id
                 JOIN items i ON i.id = x.item_id
                 GROUP BY n.id ORDER BY n.id",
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

fn refusal(done: Result<WriteOutput, CommandFailed<WriteRefusal>>) -> WriteRefusal {
    match done {
        Err(CommandFailed::Rejected(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_loan_due_in_the_patrons_days_gives_one_notice_from_its_branch() {
    let library = library();
    let ana = library.patron("1", Some(" ana@example.org "));
    library
        .set(DueNoticeOwner::Patron(ana), before(3, false))
        .unwrap();
    // Due 14 days later: 12-05 for the first two, 3 days after the run; 12-06 and 12-04
    // for the others, 4 and 2 days after it.
    library.lend("0001", ana, library.central, "2026-11-21");
    library.lend("0002", ana, library.annex, "2026-11-21");
    library.lend("0003", ana, library.central, "2026-11-22");
    library.lend("0004", ana, library.central, "2026-11-20");
    assert_eq!(library.run("2026-12-02"), 2);
    assert_eq!(library.run("2026-12-02"), 0, "once a day");
    assert_eq!(
        library.queued(),
        [
            (
                "ADVANCE".to_owned(),
                library.central.0,
                "pending".to_owned(),
                "0001".to_owned()
            ),
            (
                "ADVANCE".to_owned(),
                library.annex.0,
                "pending".to_owned(),
                "0002".to_owned()
            ),
        ]
    );
    let pending = library.store.pending_emails(10).unwrap();
    assert_eq!(pending[0].to.as_deref(), Some("ana@example.org"));
    assert_eq!(pending[0].about, NoticeAbout::Advance);
    assert_eq!(pending[0].library, "Central");
    assert_eq!(pending[0].items[0].barcode, "0001");
    assert_eq!(
        pending[0].items[0].due.as_ref().unwrap().date(),
        date(2026, 12, 5)
    );
}

/// docs/specs/operations/tasks.md, item 6a.
#[test]
fn a_loan_that_cannot_be_read_is_left_and_the_others_get_their_notices() {
    let library = library();
    for (cardnumber, barcode) in [("1", "0001"), ("2", "0002"), ("3", "0003")] {
        let patron = library.patron(cardnumber, Some("ana@example.org"));
        library
            .set(DueNoticeOwner::Patron(patron), before(3, false))
            .unwrap();
        library.lend(barcode, patron, library.central, "2026-11-21");
    }
    let database = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    let bad: i64 = database
        .query_row(
            "UPDATE loans SET due = '' WHERE item_id = (SELECT id FROM items WHERE barcode = '0002')
             RETURNING id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let (queued, unread) = library.run_leaving("2026-12-02");
    assert_eq!((queued, unread), (2, vec![Unread::Loan(bad)]));
    let told: Vec<String> = library
        .queued()
        .into_iter()
        .map(|notice| notice.3)
        .collect();
    assert_eq!(told, ["0001", "0003"]);
}

#[test]
fn a_digest_comes_from_home_and_the_due_day_has_its_own_notice() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"));
    library
        .set(
            DueNoticeOwner::Patron(ana),
            DueNotices {
                advance: Some(AdvanceNotice::email(2, true)),
                due: Some(DueNotice::email(false)),
                renewal: None,
                ..DueNotices::default()
            },
        )
        .unwrap();
    library.lend("0001", ana, library.annex, "2026-11-21");
    library.lend("0002", ana, library.annex, "2026-11-21");
    library.lend("0003", ana, library.annex, "2026-11-19");
    library.lend("0004", ana, library.annex, "2026-11-18");
    assert_eq!(library.run("2026-12-03"), 2);
    assert_eq!(
        library.queued(),
        [
            (
                "DUE".to_owned(),
                library.annex.0,
                "pending".to_owned(),
                "0003".to_owned()
            ),
            (
                "ADVANCE".to_owned(),
                library.central.0,
                "pending".to_owned(),
                "0001,0002".to_owned()
            ),
        ]
    );
}

/// docs/specs/circulation/patrons.md, item 77.
#[test]
fn the_notice_of_the_due_day_goes_to_the_address_of_the_choice() {
    let library = library();
    let ana = library.patron("1", None);
    let notices = DueNotices {
        due: Some(DueNotice::email(true)),
        ..DueNotices::default()
    };
    library.set(DueNoticeOwner::Patron(ana), notices).unwrap();
    library.lend("0001", ana, library.central, "2026-11-19");
    rusqlite::Connection::open(library.dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch("UPDATE patrons SET second_email = 'ana@work.example';")
        .unwrap();
    assert_eq!(library.run("2026-12-03"), 1);
    let sent = library.store.pending_emails(10).unwrap().remove(0);
    assert_eq!(sent.to.as_deref(), Some("ana@work.example"));
}

#[test]
fn a_patron_without_an_address_gets_a_failed_notice() {
    let library = library();
    let ana = library.patron("1", None);
    library
        .set(
            DueNoticeOwner::Patron(ana),
            DueNotices {
                advance: None,
                due: Some(DueNotice::email(true)),
                renewal: None,
                ..DueNotices::default()
            },
        )
        .unwrap();
    library.lend("0001", ana, library.central, "2026-11-19");
    assert_eq!(library.run("2026-12-03"), 1);
    assert_eq!(library.queued()[0].2, "failed");
    assert!(library.store.pending_emails(10).unwrap().is_empty());
}

#[test]
fn each_transport_queues_its_notice_and_mobile_without_a_number_fails() {
    let library = library();
    let ana = library.reached("1", Some("ana@example.org"), Some("+5544998765432"));
    let bia = library.reached("2", Some("bia@example.org"), None);
    let both = DueNotices {
        due: Some(DueNotice {
            digest: false,
            by: Transports {
                email: true,
                sms: true,
            },
        }),
        ..DueNotices::default()
    };
    for patron in [ana, bia] {
        library.set(DueNoticeOwner::Patron(patron), both).unwrap();
    }
    library.lend("0001", ana, library.central, "2026-11-19");
    library.lend("0002", bia, library.central, "2026-11-19");
    assert_eq!(library.run("2026-12-03"), 4);
    let statuses: Vec<String> = library.queued().into_iter().map(|row| row.2).collect();
    assert_eq!(statuses, ["pending", "pending", "pending", "failed"]);
    let mobile = library.store.pending_mobiles(10).unwrap();
    assert_eq!(mobile.len(), 1);
    assert_eq!(mobile[0].to.as_deref(), Some("+5544998765432"));
    assert_eq!(mobile[0].items[0].barcode, "0001");
    assert_eq!(library.store.pending_emails(10).unwrap().len(), 2);
}

#[test]
fn a_new_patron_starts_from_the_category() {
    let library = library();
    let first = library.patron("1", None);
    library
        .set(DueNoticeOwner::Category(library.category), before(2, true))
        .unwrap();
    let second = library.patron("2", None);
    assert_eq!(
        library
            .store
            .due_notices(DueNoticeOwner::Patron(first))
            .unwrap(),
        DueNotices {
            // Every category starts with them (suggestions.md, item 24, and
            // history-and-alerts.md, item 28).
            suggestion: Some(DueNotice::email(false)),
            serial: Some(DueNotice::email(false)),
            request: Some(DueNotice::email(false)),
            recall: Some(DueNotice::email(false)),
            ..DueNotices::default()
        }
    );
    assert_eq!(
        library
            .store
            .due_notices(DueNoticeOwner::Patron(second))
            .unwrap(),
        before(2, true)
    );
    // A later change to the category leaves its patrons as they are.
    library
        .set(
            DueNoticeOwner::Category(library.category),
            DueNotices::default(),
        )
        .unwrap();
    assert_eq!(
        library
            .store
            .due_notices(DueNoticeOwner::Patron(second))
            .unwrap(),
        before(2, true)
    );
}

#[test]
fn bad_days_and_unknown_owners_are_refused_and_a_category_in_use_stays() {
    let library = library();
    let ana = library.patron("1", None);
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(ana), before(31, false))),
        WriteRefusal::Patrons(PatronRefusal::DueNoticeDays)
    );
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Category(library.category), before(0, false))),
        WriteRefusal::Circulation(CirculationRefusal::DueNotices(DueNoticesError::Days))
    );
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(PatronId(999)), before(3, false))),
        WriteRefusal::Patrons(PatronRefusal::UnknownPatron)
    );
    assert_eq!(
        refusal(library.set(
            DueNoticeOwner::Category(PatronCategoryId(999)),
            before(3, false)
        )),
        WriteRefusal::Circulation(CirculationRefusal::UnknownCategory)
    );
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(empty)))) = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Visitante".to_owned(),
            enrolment: Enrolment::Months(1),
        })),
    ) else {
        panic!("no category");
    };
    library
        .set(DueNoticeOwner::Category(empty), before(3, false))
        .unwrap();
    let done = submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Delete(empty))),
    );
    assert!(
        matches!(
            done,
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(
                PatronRefusal::CategoryInUse
            )))
        ),
        "{done:?}"
    );
}

/// docs/specs/circulation/message-preferences.md, items 1 to 4: the nine messages with
/// their transports, a new patron's copy, and no digest for the checkout, the check-in,
/// the suggestion, the serial issue or the enrolment that ends.
#[test]
fn the_eleven_messages_keep_their_transports() {
    let library = library();
    let sms = Transports {
        email: false,
        sms: true,
    };
    let all = DueNotices {
        advance: Some(AdvanceNotice {
            days: 2,
            digest: true,
            by: Transports {
                email: true,
                sms: true,
            },
        }),
        due: Some(DueNotice::email(false)),
        renewal: Some(DueNotice::email(true)),
        hold: Some(DueNotice {
            digest: true,
            by: sms,
        }),
        checkout: Some(DueNotice::email(false)),
        checkin: Some(DueNotice {
            digest: false,
            by: sms,
        }),
        suggestion: Some(DueNotice {
            digest: false,
            by: sms,
        }),
        serial: Some(DueNotice {
            digest: false,
            by: Transports {
                email: true,
                sms: true,
            },
        }),
        expiry: Some(DueNotice {
            digest: false,
            by: sms,
        }),
        hold_reminder: Some(DueNotice::email(false)),
        request: Some(DueNotice {
            digest: false,
            by: sms,
        }),
        recall: Some(DueNotice::email(false)),
    };
    library
        .set(DueNoticeOwner::Category(library.category), all)
        .unwrap();
    let ana = library.patron("1", Some("ana@example.org"));
    let read = |owner| library.store.due_notices(owner).unwrap();
    assert_eq!(read(DueNoticeOwner::Patron(ana)), all);
    let digest = DueNotices {
        checkin: Some(DueNotice::email(true)),
        ..DueNotices::default()
    };
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(ana), digest)),
        WriteRefusal::Patrons(PatronRefusal::DueNoticeDigest)
    );
    let suggestion_digest = DueNotices {
        suggestion: Some(DueNotice::email(true)),
        ..DueNotices::default()
    };
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(ana), suggestion_digest)),
        WriteRefusal::Patrons(PatronRefusal::DueNoticeDigest)
    );
    let serial_digest = DueNotices {
        serial: Some(DueNotice::email(true)),
        ..DueNotices::default()
    };
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(ana), serial_digest)),
        WriteRefusal::Patrons(PatronRefusal::DueNoticeDigest)
    );
    let expiry_digest = DueNotices {
        expiry: Some(DueNotice::email(true)),
        ..DueNotices::default()
    };
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(ana), expiry_digest)),
        WriteRefusal::Patrons(PatronRefusal::DueNoticeDigest)
    );
    let reminder_digest = DueNotices {
        hold_reminder: Some(DueNotice::email(true)),
        ..DueNotices::default()
    };
    assert_eq!(
        refusal(library.set(DueNoticeOwner::Patron(ana), reminder_digest)),
        WriteRefusal::Patrons(PatronRefusal::DueNoticeDigest)
    );
    assert_eq!(read(DueNoticeOwner::Patron(ana)), all);
}

/// Message preferences, item 8: migration 93 keeps the stored notices and turns a
/// category's hold notice, print alone included, into a hold preference by e-mail for the
/// category and each of its patrons.
#[test]
fn migration_93_turns_the_category_hold_notice_into_preferences() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"));
    let bia = library.patron("2", None);
    library
        .set(DueNoticeOwner::Patron(ana), before(3, false))
        .unwrap();
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO hold_notice_preferences (category_id, email, print) VALUES (?1, 0, 1)",
            [library.category.0],
        )
        .unwrap();
    // The suggestion, serial, request and recall messages came after migration 93 (migrations 128,
    // 176, 459, 495).
    connection
        .execute(
            "DELETE FROM due_notice_preferences WHERE kind IN ('SUGGESTION', 'SERIAL', 'REQUEST', 'RECALL')",
            [],
        )
        .unwrap();
    connection
        .execute_batch(include_str!("../src/message_preferences.sql"))
        .unwrap();
    drop(connection);
    let hold = Some(DueNotice::email(false));
    let read = |owner| library.store.due_notices(owner).unwrap();
    assert_eq!(
        read(DueNoticeOwner::Patron(ana)),
        DueNotices {
            hold,
            ..before(3, false)
        }
    );
    assert_eq!(read(DueNoticeOwner::Patron(bia)).hold, hold);
    assert_eq!(read(DueNoticeOwner::Category(library.category)).hold, hold);
}

/// Suggestions, item 24: migration 128 gives every category and every patron the
/// suggestion message by e-mail, keeping the others; a new category starts with it.
#[test]
fn migration_128_gives_everyone_the_suggestion_message() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"));
    let read = |owner| library.store.due_notices(owner).unwrap();
    let suggestion = Some(DueNotice::email(false));
    assert_eq!(read(DueNoticeOwner::Patron(ana)).suggestion, suggestion);
    library
        .set(DueNoticeOwner::Patron(ana), before(3, false))
        .unwrap();
    library
        .set(
            DueNoticeOwner::Category(library.category),
            DueNotices::default(),
        )
        .unwrap();
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    // The serial and request messages came after migration 128 (migrations 176, 459).
    connection
        .execute(
            "DELETE FROM due_notice_preferences WHERE kind IN ('SERIAL', 'REQUEST', 'RECALL')",
            [],
        )
        .unwrap();
    connection
        .execute_batch(include_str!("../src/suggestion_notices.sql"))
        .unwrap();
    drop(connection);
    assert_eq!(
        read(DueNoticeOwner::Patron(ana)),
        DueNotices {
            suggestion,
            ..before(3, false)
        }
    );
    assert_eq!(
        read(DueNoticeOwner::Category(library.category)),
        DueNotices {
            suggestion,
            ..DueNotices::default()
        }
    );
}

/// History and alerts, item 28: migration 176 gives every category and every patron the
/// new serial issue message by e-mail, keeping the others; a new category starts with it.
#[test]
fn migration_176_gives_everyone_the_serial_message() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"));
    let read = |owner| library.store.due_notices(owner).unwrap();
    let serial = Some(DueNotice::email(false));
    assert_eq!(read(DueNoticeOwner::Patron(ana)).serial, serial);
    library
        .set(DueNoticeOwner::Patron(ana), before(3, false))
        .unwrap();
    library
        .set(
            DueNoticeOwner::Category(library.category),
            DueNotices::default(),
        )
        .unwrap();
    let connection = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(include_str!("../src/serial_notices.sql"))
        .unwrap();
    drop(connection);
    assert_eq!(
        read(DueNoticeOwner::Patron(ana)),
        DueNotices {
            serial,
            ..before(3, false)
        }
    );
    assert_eq!(
        read(DueNoticeOwner::Category(library.category)),
        DueNotices {
            serial,
            ..DueNotices::default()
        }
    );
    let bia = library.patron("2", None);
    assert_eq!(read(DueNoticeOwner::Patron(bia)).serial, serial);
}

/// due-notices.md, item 6a: the audit's probe of finding RES-3 with its assertions inverted.
#[test]
fn a_notice_missed_with_the_server_off_goes_out_while_the_due_date_is_ahead() {
    let library = library();
    let ana = library.patron("1", Some("ana@example.org"));
    library
        .set(DueNoticeOwner::Patron(ana), before(3, false))
        .unwrap();
    // Due on 2026-12-05: the notice is for the 2nd, a day the server is off.
    library.lend("0001", ana, library.central, "2026-11-21");
    assert_eq!(library.run("2026-12-01"), 0);
    assert_eq!(library.run("2026-12-04"), 1);
    assert_eq!(library.run("2026-12-05"), 0, "once for each loan");

    // Due on 2026-12-12, and the server is off from the 6th to the 12th: too late for a
    // notice before the due date.
    library.lend("0002", ana, library.central, "2026-11-28");
    assert_eq!(library.run("2026-12-13"), 0);
}
