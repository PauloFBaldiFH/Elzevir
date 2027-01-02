// SPDX-License-Identifier: GPL-3.0-or-later
//! Overdue notice rules and the daily queue of notices through the real store
//! (docs/specs/circulation/notices.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, OverdueNoticeRule, RuleChange,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore, Impact,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::{CheckoutRefusal, CheckoutRequest, LoanDesk};
use elzevir_app::notices::{NoticeAbout, NoticeOutcome, NoticeQueue};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::pending::{CirculationPending, PendingCounts, PendingReader};
use elzevir_app::restrictions::{HeldRestriction, RestrictionCause, RuleRestriction};
use elzevir_app::staff::StaffId;
use elzevir_app::tasks::Unread;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::checkout::Impossible;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::long_overdue::LongOverdueSettings;
use elzevir_domain::notice::{LevelsError, NoticeLevel, OverdueLevel, Transports};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::suspension::{
    RestrictingNotice, RestrictionKind, RestrictionOrigin, SuspensionEnd,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

mod notice_branch;
mod notice_center;
mod notices_missed_days;
mod notices_settled;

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

const EMAIL: Transports = Transports {
    email: true,
    print: false,
};

const BOTH: Transports = Transports {
    email: true,
    print: true,
};

fn level(level: NoticeLevel, delay: u16, transports: Transports) -> OverdueLevel {
    OverdueLevel {
        level,
        delay,
        transports,
        restrict: false,
    }
}

struct Library {
    store: ElzevirStore,
    central: BranchId,
    annex: BranchId,
    adults: PatronCategoryId,
    children: PatronCategoryId,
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

fn category(store: &ElzevirStore, name: &str) -> PatronCategoryId {
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: name.to_owned(),
            enrolment: Enrolment::Until(date(2027, 12, 31)),
        })),
    ) else {
        panic!("no category");
    };
    category
}

fn library(dir: &tempfile::TempDir) -> Library {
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
    let (adults, children) = (category(&store, "Adulto"), category(&store, "Infantil"));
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
        store,
        central,
        annex,
        adults,
        children,
        instance,
    }
}

impl Library {
    fn patron(
        &self,
        cardnumber: &str,
        category: PatronCategoryId,
        email: Option<&str>,
    ) -> PatronId {
        self.patron_of(self.central, cardnumber, category, email)
    }

    fn patron_of(
        &self,
        branch: BranchId,
        cardnumber: &str,
        category: PatronCategoryId,
        email: Option<&str>,
    ) -> PatronId {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: cardnumber.to_owned(),
                surname: "Silva".to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: email.map(str::to_owned),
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
    }

    /// Lends a new Item to the patron at the desk on `day`: due 14 days later.
    fn lend(&self, barcode: &str, patron: PatronId, desk: BranchId, day: &str) {
        self.lend_of("B1", barcode, patron, desk, day);
    }

    /// The same with an Item of the branch coded `home`.
    fn lend_of(&self, home: &str, barcode: &str, patron: PatronId, desk: BranchId, day: &str) {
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
                    home_branch: home.to_owned(),
                    holding_branch: home.to_owned(),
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

    fn rule(
        &self,
        branch: Option<BranchId>,
        category: PatronCategoryId,
        levels: Vec<OverdueLevel>,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetOverdueNoticeRule(
                OverdueNoticeRule {
                    branch,
                    category,
                    levels,
                    read: None,
                },
            )),
        )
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
            WriteCommand::Circulation(CirculationCommand::QueueOverdueNotices { at: at(day) }),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::OverdueNoticesQueued {
                queued,
                unread,
            })) => (queued, unread),
            other => panic!("{other:?}"),
        }
    }

    /// Each notice as patron, level, transport, address and the barcodes it lists.
    fn notices(&self) -> Vec<(i64, i64, String, Option<String>, String)> {
        self.store
            .readers()
            .read(|c| {
                let mut statement = c.prepare(
                    "SELECT n.patron_id, n.level, n.transport, n.to_address,
                            group_concat(i.barcode, ' ')
                     FROM notices n JOIN notice_items x ON x.notice_id = n.id
                     JOIN items i ON i.id = x.item_id
                     GROUP BY n.id ORDER BY n.id",
                )?;
                statement
                    .query_map([], |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap()
    }
}

#[test]
fn a_level_goes_out_on_its_exact_day_and_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    // Due 2026-11-16; 3 and 5 days late on the 19th and the 21st.
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend("0002", ana, library.central, "2026-11-04");
    library
        .rule(
            None,
            library.adults,
            vec![
                level(NoticeLevel::Second, 5, EMAIL),
                level(NoticeLevel::First, 3, EMAIL),
            ],
        )
        .unwrap();

    assert_eq!(library.run("2026-11-18"), 0);
    assert_eq!(library.run("2026-11-19"), 1);
    assert_eq!(library.run("2026-11-19"), 0, "not twice on the same day");
    assert_eq!(library.run("2026-11-20"), 0);
    // On the 21st, 0001 is 5 days late and 0002 is 3: one notice of each level.
    assert_eq!(library.run("2026-11-21"), 2);
    let ana = ana.0;
    let mail = Some("ana@example.org".to_owned());
    assert_eq!(
        library.notices(),
        [
            (ana, 1, "email".to_owned(), mail.clone(), "0001".to_owned()),
            (ana, 1, "email".to_owned(), mail.clone(), "0002".to_owned()),
            (ana, 2, "email".to_owned(), mail, "0001".to_owned()),
        ]
    );
}

/// docs/specs/operations/tasks.md, item 6a.
#[test]
fn a_loan_that_cannot_be_read_is_left_and_the_others_get_their_notices() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for (cardnumber, barcode) in [("1", "0001"), ("2", "0002"), ("3", "0003")] {
        let patron = library.patron(cardnumber, library.adults, Some("ana@example.org"));
        library.lend(barcode, patron, library.central, "2026-11-02");
    }
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let bad: i64 = database
        .query_row(
            "UPDATE loans SET due = 'soon'
             WHERE item_id = (SELECT id FROM items WHERE barcode = '0002') RETURNING id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let (queued, unread) = library.run_leaving("2026-11-19");
    assert_eq!((queued, unread), (2, vec![Unread::Loan(bad)]));
    let told: Vec<String> = library
        .notices()
        .into_iter()
        .map(|notice| notice.4)
        .collect();
    assert_eq!(told, ["0001", "0003"]);
}

#[test]
fn the_rules_of_the_loan_branch_win_and_any_branch_only_when_it_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, None);
    let bia = library.patron("2", library.children, None);
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend("0002", bia, library.central, "2026-11-02");
    library.lend("0003", bia, library.annex, "2026-11-02");
    library
        .rule(
            None,
            library.children,
            vec![level(NoticeLevel::First, 3, BOTH)],
        )
        .unwrap();
    // The central branch has a rule, for adults only: children there get nothing.
    library
        .rule(
            Some(library.central),
            library.adults,
            vec![level(NoticeLevel::First, 3, BOTH)],
        )
        .unwrap();

    assert_eq!(library.run("2026-11-19"), 2);
    // No e-mail: one paper notice each, from the central branch for Ana and from any
    // branch's rule at the annex for Bia.
    assert_eq!(
        library.notices(),
        [
            (ana.0, 1, "print".to_owned(), None, "0001".to_owned()),
            (bia.0, 1, "print".to_owned(), None, "0003".to_owned()),
        ]
    );
}

/// docs/specs/circulation/patrons.md, item 77.
#[test]
fn an_overdue_notice_goes_to_the_address_of_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@home.example"));
    library.lend("0001", ana, library.central, "2026-11-02");
    let rule = vec![level(NoticeLevel::First, 3, EMAIL)];
    library.rule(None, library.adults, rule).unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "UPDATE patrons SET second_email = 'ana@work.example';
             UPDATE circulation_settings SET notice_email = 'second_then_first';",
        )
        .unwrap();
    assert_eq!(library.run("2026-11-19"), 1);
    let sent = library.notices().remove(0);
    assert_eq!(sent.3.as_deref(), Some("ana@work.example"));
}

#[test]
fn a_lost_item_gets_no_notice() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    library.lend("0001", ana, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::MarkLongOverdue {
            at: at("2026-11-18"),
            settings: LongOverdueSettings {
                days: 1,
                max_days: 366,
                lost_status: 2,
                charge: false,
                mark_returned: false,
                skip_lost_statuses: Vec::new(),
            },
        }),
    )
    .unwrap();
    assert_eq!(library.run("2026-11-19"), 0);
}

#[test]
fn levels_out_of_order_or_an_unknown_scope_are_refused_and_no_level_removes() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let refused = |result| match result {
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => refusal,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        refused(library.rule(
            None,
            library.adults,
            vec![
                level(NoticeLevel::First, 5, EMAIL),
                level(NoticeLevel::Second, 4, EMAIL),
            ]
        )),
        CirculationRefusal::NoticeLevels(LevelsError::OutOfOrder)
    );
    assert_eq!(
        refused(library.rule(
            Some(BranchId(999)),
            library.adults,
            vec![level(NoticeLevel::First, 5, EMAIL)]
        )),
        CirculationRefusal::UnknownBranch
    );
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 5, EMAIL)],
        )
        .unwrap();
    // A category with a notice rule cannot be deleted; with the rule gone, it can.
    let delete = || {
        submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Delete(
                library.adults,
            ))),
        )
    };
    assert!(delete().is_err());
    library.rule(None, library.adults, Vec::new()).unwrap();
    assert!(delete().is_ok());
}

#[test]
fn a_restricting_level_blocks_the_patron_until_the_staff_lift_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, None);
    library.lend("0001", ana, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![OverdueLevel {
                restrict: true,
                ..level(NoticeLevel::First, 3, Transports::default())
            }],
        )
        .unwrap();
    let lift = || {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::LiftRestriction {
                patron: ana,
                kind: RestrictionKind::Overdues,
            }),
        )
    };
    assert!(matches!(
        lift(),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::NoRestriction
        )))
    ));
    // No transport: nothing queued, but the patron is restricted, and the restriction keeps
    // which notice made it and by which rule (suspension.md, item 25).
    assert_eq!(library.run("2026-11-19"), 0);
    assert_eq!(
        library.store.restrictions(ana, date(2026, 11, 20)).unwrap(),
        [HeldRestriction {
            cause: RestrictionCause::Rule(RuleRestriction {
                kind: RestrictionKind::Overdues,
                since: date(2026, 11, 19),
                origin: Some(RestrictionOrigin::OverdueNotice(RestrictingNotice {
                    level: NoticeLevel::First,
                    rule: RuleScopeKey {
                        branch: None,
                        category: Some(library.adults),
                        policy: None,
                    },
                })),
            }),
            end: SuspensionEnd::WhenLifted,
        }]
    );
    let checkout = || {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron: ana,
                barcode: "0001".to_owned(),
                desk: library.central,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: at("2026-11-19"),
            })),
        )
    };
    match checkout() {
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
            CheckoutRefusal::Impossible(impossible),
        )))) => assert!(impossible.contains(&Impossible::Suspended(SuspensionEnd::WhenLifted))),
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        lift(),
        Ok(WriteOutput::Circulation(
            CirculationOutput::RestrictionLifted
        ))
    ));
    // The run that comes back later the same day does not restrict again.
    assert_eq!(library.run("2026-11-19"), 0);
    let restricted: i64 = library
        .store
        .readers()
        .read(|c| {
            c.query_row("SELECT count(*) FROM patron_restrictions", [], |row| {
                row.get(0)
            })
        })
        .unwrap();
    assert_eq!(restricted, 0);
}

#[test]
fn the_sender_and_the_print_screen_read_pending_notices_with_their_items() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    let bia = library.patron("2", library.adults, None);
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend("0002", ana, library.central, "2026-11-02");
    library.lend("0003", bia, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    assert_eq!(library.run("2026-11-19"), 2);

    // Bia has no e-mail: her notice is on paper and the sender does not see it.
    let pending = library.store.pending_emails(10).unwrap();
    assert_eq!(pending.len(), 1);
    let notice = &pending[0];
    assert_eq!(
        (
            notice.to.as_deref(),
            notice.name.as_str(),
            notice.library.as_str()
        ),
        (Some("ana@example.org"), "Silva", "Central")
    );
    // The print screen sees Bia's, with no e-mail address.
    let printed = library.store.pending_prints(StaffId(0), 10).unwrap();
    assert_eq!(printed.len(), 1);
    assert_eq!(printed[0].to, None);
    assert_eq!(printed[0].items[0].barcode, "0003");
    assert_eq!(notice.about, NoticeAbout::Overdue(NoticeLevel::First));
    let barcodes: Vec<_> = notice
        .items
        .iter()
        .map(|item| item.barcode.as_str())
        .collect();
    assert_eq!(barcodes, ["0001", "0002"]);
    assert_eq!(notice.items[0].title, "Dom Casmurro");
    // The staff home counts the desk's work at a time, naming no patron.
    let counts = |day| {
        library
            .store
            .pending(StaffId(0), at(day).timestamp(), None)
            .unwrap()
    };
    assert_eq!(
        counts("2026-11-19"),
        PendingCounts {
            overdue: 3,
            waiting_holds: 0,
            cancellation_requests: 0,
            queued_requests: 0,
            notices_to_print: 1,
        }
    );
    assert_eq!(counts("2026-11-03").overdue, 0);
    // The Circulation hub page counts the print queue the print screen reads
    // (interface §22 item 19).
    let work = library
        .store
        .circulation_work(
            StaffId(0),
            &"2026-11-19T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            None,
        )
        .unwrap();
    assert_eq!(
        work.notices_to_print,
        u64::try_from(library.store.pending_prints(StaffId(0), 10).unwrap().len()).unwrap()
    );

    let mark = |outcome| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice: notice.id,
                outcome,
                at: at("2026-11-19"),
            }),
        )
        .unwrap()
    };
    mark(NoticeOutcome::Sent);
    assert!(library.store.pending_emails(10).unwrap().is_empty());
    // A notice already sent stays sent.
    mark(NoticeOutcome::Failed);
    let status: String = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT status FROM notices WHERE transport = 'email'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(status, "sent");
}

/// One loan due on Monday 2026-11-16, then central closed on Sundays (after the loan, so
/// the due date stays), and a first-level rule at six days
/// (docs/specs/circulation/notices.md, item 9).
fn closed_on_sundays(library: &Library) {
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    library.lend("0001", ana, library.central, "2026-11-02");
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
            branch: library.central,
            action: CalendarAction::CloseWeekday {
                weekday: 0,
                text: HolidayText {
                    title: "Domingo".to_owned(),
                    description: None,
                },
            },
        })),
    )
    .unwrap();
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 6, EMAIL)],
        )
        .unwrap();
}

/// By Koha's default (`OverdueNoticeCalendar` off) every day counts and the run goes out
/// on a Sunday.
#[test]
fn by_kohas_default_a_notice_counts_every_day_and_goes_out_when_closed() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    closed_on_sundays(&library);
    assert_eq!(library.run("2026-11-21"), 0);
    assert_eq!(library.run("2026-11-22"), 1);
}

/// With the library's choice saved, the run sends nothing on Sunday and the Sunday does
/// not count: six open days late on Monday the 23rd.
#[test]
fn the_notice_calendar_saved_skips_the_closed_day_and_its_count() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    closed_on_sundays(&library);
    let row_version = library.store.circulation_row().unwrap().row_version;
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::OverdueNoticeCalendar),
            value: ChoiceValue::Boolean(true),
            row_version,
            reason: Some("board decision".to_owned()),
        }),
    )
    .unwrap();
    assert_eq!(library.run("2026-11-22"), 0);
    assert_eq!(library.run("2026-11-23"), 1);
}

/// The library's limit cuts the printed notice when it is printed, says how many Items it
/// left out, and leaves the e-mail whole (notices.md, items 33a to 33c; Koha:
/// `PrintNoticesMaxLines`).
#[test]
fn a_printed_overdue_notice_lists_as_many_items_as_the_library_says() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    for barcode in ["0001", "0002", "0003"] {
        library.lend(barcode, ana, library.central, "2026-11-02");
    }
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, BOTH)],
        )
        .unwrap();
    assert_eq!(library.run("2026-11-19"), 2);

    let limit = |most: u32| {
        submit(
            &library.store,
            WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
                choice: Choice(ChoiceKey::PrintNoticesMaxLines),
                value: ChoiceValue::WholeNumber(most),
                row_version: library.store.circulation_row().unwrap().row_version,
                reason: Some("preprinted form".to_owned()),
            }),
        )
        .unwrap();
    };
    let printed = || {
        let notices = library.store.pending_prints(StaffId(0), 10).unwrap();
        assert_eq!(notices.len(), 1);
        (notices[0].items.len(), notices[0].left_out)
    };
    let impact = |most: u32| {
        library
            .store
            .impact(
                ChoiceKey::PrintNoticesMaxLines,
                ChoiceValue::WholeNumber(most),
                &at("2026-11-19"),
            )
            .unwrap()
    };
    assert_eq!(printed(), (3, 0), "Koha's default lists them all");
    for (most, shortened) in [(0, 0), (2, 1), (3, 0)] {
        assert_eq!(
            impact(most),
            Some(Impact::PrintsShortened {
                waiting: 1,
                shortened
            }),
            "{most}"
        );
    }
    limit(2);
    assert_eq!(printed(), (2, 1));
    let sent = library.store.pending_emails(10).unwrap();
    assert_eq!((sent[0].items.len(), sent[0].left_out), (3, 0));
    limit(3);
    assert_eq!(printed(), (3, 0), "as many as the limit are all listed");
    limit(0);
    assert_eq!(printed(), (3, 0));
}

/// The library is told once a day, by branch, of the overdue notices that wait on paper for
/// want of an e-mail address, and not of those a level prints by itself (notices.md, items
/// 33d to 33f; Koha: `EmailOverduesNoEmail`).
#[test]
fn the_library_is_told_once_a_day_of_the_notices_that_wait_on_paper() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let without = library.patron("1", library.adults, None);
    let blank = library.patron("2", library.adults, Some("  "));
    let with = library.patron("3", library.adults, Some("ana@example.org"));
    let child = library.patron("4", library.children, None);
    library.lend("0001", without, library.central, "2026-11-02");
    library.lend("0002", blank, library.central, "2026-11-02");
    library.lend("0003", with, library.central, "2026-11-02");
    library.lend("0004", child, library.central, "2026-11-02");
    library.lend("0005", without, library.annex, "2026-11-02");
    let print = Transports {
        email: false,
        print: true,
    };
    for (category, transports) in [(library.adults, BOTH), (library.children, print)] {
        library
            .rule(
                None,
                category,
                vec![level(NoticeLevel::First, 3, transports)],
            )
            .unwrap();
    }
    let reports = |day: jiff::civil::Date| {
        library
            .store
            .overdue_reports(day)
            .unwrap()
            .into_iter()
            .map(|report| (report.library, report.notices))
            .collect::<Vec<_>>()
    };
    let today = date(2026, 11, 19);
    assert_eq!(reports(today), []);
    library.run("2026-11-19");
    let (annex, central) = (("Anexo".to_owned(), 1), ("Central".to_owned(), 2));
    assert_eq!(reports(today), [annex.clone(), central.clone()]);
    assert_eq!(
        reports(date(2026, 11, 20)),
        [],
        "only the notices of the day"
    );

    let mark = |branch: BranchId, day| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::MarkOverdueReport { branch, day }),
        )
        .unwrap();
    };
    mark(library.central, today);
    assert_eq!(reports(today), [annex], "one branch told, the other not");
    // Printed before the message goes: nothing waits any more.
    for notice in library.store.pending_prints(StaffId(0), 10).unwrap() {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::MarkNotice {
                notice: notice.id,
                outcome: NoticeOutcome::Sent,
                at: at("2026-11-19"),
            }),
        )
        .unwrap();
    }
    assert_eq!(reports(today), []);
}

/// An overdue notice waits on paper for want of the address the library sends notices to: a
/// patron with only the first address counts when the library sends only to the second, and
/// not when it sends to either (patrons.md, item 76).
#[test]
fn the_report_follows_the_address_the_library_sends_to() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let ana = library.patron("1", library.adults, Some("ana@example.org"));
    let bia = library.patron("2", library.adults, Some("bia@example.org"));
    let sql = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    sql.execute(
        "UPDATE patrons SET second_email = 'bia@example.net' WHERE id = ?1",
        [bia.0],
    )
    .unwrap();
    sql.execute(
        "UPDATE circulation_settings SET notice_email = 'second'",
        [],
    )
    .unwrap();
    library.lend("0001", ana, library.central, "2026-11-02");
    library.lend("0002", bia, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    library.run("2026-11-19");
    let today = date(2026, 11, 19);
    let reports = library.store.overdue_reports(today).unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].notices, 1, "only the patron without the second");
}

/// With the choice off nobody is told, and turning it on says how many branches have no
/// e-mail address.
#[test]
fn a_library_that_turns_the_report_off_is_told_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let without = library.patron("1", library.adults, None);
    library.lend("0001", without, library.central, "2026-11-02");
    library
        .rule(
            None,
            library.adults,
            vec![level(NoticeLevel::First, 3, EMAIL)],
        )
        .unwrap();
    library.run("2026-11-19");
    let today = date(2026, 11, 19);
    assert_eq!(library.store.overdue_reports(today).unwrap().len(), 1);
    submit(
        &library.store,
        WriteCommand::CirculationSettings(CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::EmailOverduesNoEmail),
            value: ChoiceValue::Boolean(false),
            row_version: library.store.circulation_row().unwrap().row_version,
            reason: Some("the staff open the screen every morning".to_owned()),
        }),
    )
    .unwrap();
    assert_eq!(library.store.overdue_reports(today).unwrap(), []);
    assert_eq!(
        library
            .store
            .impact(
                ChoiceKey::EmailOverduesNoEmail,
                ChoiceValue::Boolean(true),
                &at("2026-11-19"),
            )
            .unwrap(),
        Some(Impact::BranchesWithoutEmail {
            branches: 2,
            without: 2
        })
    );
}
