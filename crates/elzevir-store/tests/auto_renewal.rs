// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily run of automatic renewals through the real store
//! (docs/specs/circulation/automatic-renewal.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{CirculationCommand, CirculationOutput, RuleChange};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldLevel, HoldRequest};
use elzevir_app::loans::{CheckinRequest, CheckoutRequest, LoanDesk, RenewRequest};
use elzevir_app::no_renewal::{NoRenewal, NoRenewalChange};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::tasks::Unread;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::circulation::RenewalBase;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::due_notice::{DueNotice, DueNotices};
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_domain::policy::CirculationFile;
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

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
    central: BranchId,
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
    library_with(CirculationFile::default())
}

/// A library whose `elzevir.toml` sets `circulation`.
fn library_with(circulation: CirculationFile) -> Library {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig {
            circulation,
            ..StoreConfig::default()
        },
        ElzevirHandler,
    )
    .unwrap();
    named(&store, CodeTable::Branch, "B1", "Central");
    named(&store, CodeTable::ItemType, "P1", "Livros");
    let codes = store.codes().unwrap();
    let branch = |name: &str| codes.branches.iter().find(|b| b.name == name).unwrap().id;
    let central = branch("Central");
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
                ("renewalperiod".to_owned(), Some("14".to_owned())),
                ("renewalsallowed".to_owned(), Some("2".to_owned())),
                ("auto_renew".to_owned(), Some("1".to_owned())),
                ("reservesallowed".to_owned(), Some("5".to_owned())),
                ("fine".to_owned(), Some("60".to_owned())),
                ("chargeperiod".to_owned(), Some("1".to_owned())),
            ],
        })),
    )
    .unwrap();
    Library {
        dir,
        store,
        central,
        category,
        instance,
    }
}

impl Library {
    fn patron(&self, cardnumber: &str, email: Option<&str>) -> PatronId {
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
                mobile_number: None,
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

    /// Lends a new Item to the patron at the central desk on `day`: due 14 days later.
    fn lend(&self, barcode: &str, patron: PatronId, day: &str) {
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
                desk: self.central,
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

    fn rule(&self, kind: &str, value: &str) {
        submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: vec![(kind.to_owned(), Some(value.to_owned()))],
            })),
        )
        .unwrap();
    }

    /// The run on `day`, with the base and notices of the library's file: how many
    /// renewed and refused.
    fn run(&self, day: &str) -> (usize, usize) {
        let (renewed, refused, unread) = self.run_leaving(day);
        assert_eq!(unread, [], "every loan can be read");
        (renewed, refused)
    }

    /// The same, with the loans it could not read.
    fn run_leaving(&self, day: &str) -> (usize, usize, Vec<Unread>) {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::AutoRenew { at: at(day) }),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::AutoRenewed {
                renewed,
                refused,
                unread,
            })) => (renewed, refused, unread),
            other => panic!("{other:?}"),
        }
    }

    fn database(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    /// The loan of the barcode: its due day, renewals and stored result.
    fn loan(&self, barcode: &str) -> (String, u32, Option<String>) {
        self.database()
            .query_row(
                "SELECT substr(l.due, 1, 10), l.renewals, l.auto_renew_result
                 FROM loans l JOIN items i ON i.id = l.item_id WHERE i.barcode = ?1",
                [barcode],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap()
    }
}

impl Library {
    fn set_auto_renew(
        &self,
        patron: PatronId,
        on: bool,
    ) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetAutoRenew { patron, on }),
        )
    }

    /// The patron wants the result notice, as a digest or not.
    fn wants_notice(&self, patron: PatronId, digest: bool) {
        submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron,
                notices: DueNotices {
                    advance: None,
                    due: None,
                    renewal: Some(DueNotice::email(digest)),
                    ..DueNotices::default()
                },
                read: None,
            }),
        )
        .unwrap();
    }

    /// The patron holds the Item.
    fn hold(&self, patron: PatronId, barcode: &str) {
        let placed = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
                exception: None,
                patron,
                barcode: barcode.to_owned(),
                level: HoldLevel::Item,
                pickup: self.central,
                from: None,
                until: None,
                note: None,
                at: at("2026-11-22"),
                send: None,
                by_patron: false,
            })),
        );
        assert!(
            matches!(
                placed,
                Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(_)))
            ),
            "{placed:?}"
        );
    }

    /// Each result notice: patron, branch, status and its Items with their results.
    fn notices(&self) -> Vec<(i64, i64, String, String)> {
        let connection = self.database();
        let mut statement = connection
            .prepare(
                "SELECT n.patron_id, n.branch_id, n.status,
                        group_concat(i.barcode || ' ' || x.renewal, ',')
                 FROM notices n JOIN notice_items x ON x.notice_id = n.id
                 JOIN items i ON i.id = x.item_id
                 WHERE n.kind = 'RENEWAL' GROUP BY n.id ORDER BY n.id",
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

fn result(due: &str, renewals: u32, stored: Option<&str>) -> (String, u32, Option<String>) {
    (due.to_owned(), renewals, stored.map(str::to_owned))
}

#[test]
fn a_loan_is_renewed_once_due_until_its_last_renewal() {
    let library = library();
    let ana = library.patron("1", None);
    // Due on 12-05 at the end of the day.
    library.lend("0001", ana, "2026-11-21");
    assert_eq!(library.run("2026-12-02"), (0, 1));
    assert_eq!(
        library.loan("0001"),
        result("2026-12-05", 0, Some("auto_too_soon"))
    );
    assert_eq!(library.run("2026-12-02"), (0, 0), "once a day");
    // Without `noautorenewalbefore`, the day it is due, before it is late (DEV-0092).
    assert_eq!(library.run("2026-12-04"), (0, 1));
    assert_eq!(library.run("2026-12-05"), (1, 0));
    assert_eq!(library.loan("0001"), result("2026-12-19", 1, None));
    // Two allowed, one made: the next is the last.
    assert_eq!(library.run("2026-12-19"), (1, 0));
    assert_eq!(
        library.loan("0001"),
        result("2027-01-02", 2, Some("auto_renew_final"))
    );
    assert_eq!(library.run("2027-01-03"), (0, 1));
    assert_eq!(
        library.loan("0001"),
        result("2027-01-02", 2, Some("too_many"))
    );
}

/// docs/specs/operations/tasks.md, item 6a.
#[test]
fn a_loan_that_cannot_be_read_is_left_and_the_others_are_renewed() {
    let library = library();
    for (cardnumber, barcode) in [("1", "0001"), ("2", "0002"), ("3", "0003")] {
        let patron = library.patron(cardnumber, None);
        library.lend(barcode, patron, "2026-11-21");
    }
    let bad: i64 = library
        .database()
        .query_row(
            "UPDATE loans SET issued_at = 'once'
             WHERE item_id = (SELECT id FROM items WHERE barcode = '0002') RETURNING id",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        library.run_leaving("2026-12-05"),
        (2, 0, vec![Unread::Loan(bad)])
    );
    assert_eq!(library.loan("0001"), result("2026-12-19", 1, None));
    assert_eq!(library.loan("0002"), result("2026-12-05", 0, None));
    assert_eq!(library.loan("0003"), result("2026-12-19", 1, None));
}

#[test]
fn each_renewal_is_kept_with_who_made_it_after_the_loan_ends() {
    let library = library();
    library.rule("renewalsallowed", "9");
    let ana = library.patron("1", None);
    library.lend("0001", ana, "2026-11-21");
    assert_eq!(library.run("2026-12-06"), (1, 0));
    let request = |day: &str, desk| RenewRequest {
        barcode: "0001".to_owned(),
        override_limit: false,
        exception: None,
        desk,
        at: at(day),
        by_patron: None,
        as_shown: None,
        self_check: false,
        at_desk: false,
        through_api: false,
        chosen_due: None,
    };
    let renew = |day: &str, self_check| {
        let command = CirculationCommand::Renew(RenewRequest {
            self_check,
            ..request(day, Some(library.central))
        });
        submit(&library.store, WriteCommand::Circulation(command)).unwrap();
    };
    renew("2026-12-07", false);
    renew("2026-12-08", true);
    (library.store.renew_own(ana, request("2026-12-09", None))).unwrap();
    // One that is refused leaves nothing.
    library.rule("renewalsallowed", "1");
    let refused = library.store.renew_own(ana, request("2026-12-10", None));
    assert!(refused.is_err());
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0001".to_owned(),
            desk: library.central,
            at: at("2026-12-11"),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    )
    .unwrap();
    let kept: Vec<String> = library
        .database()
        .prepare(
            "SELECT substr(n.renewed_at, 1, 10) || ' ' || n.channel || ' ' || b.name
             FROM loan_renewals n JOIN branches b ON b.id = n.branch_id
             JOIN returned_loans r ON r.loan_id = n.loan_id AND r.item_id = n.item_id
             ORDER BY n.id",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        kept,
        [
            "2026-12-06 4 Central",
            "2026-12-07 1 Central",
            "2026-12-08 3 Central",
            "2026-12-09 2 Central",
        ]
    );
}

#[test]
fn noautorenewalbefore_opens_the_days_before_and_the_base_can_be_now() {
    let library = library_with(CirculationFile {
        automatic_renewal_base: Some(RenewalBase::Now),
        ..CirculationFile::default()
    });
    library.rule("noautorenewalbefore", "3");
    let ana = library.patron("1", None);
    library.lend("0001", ana, "2026-11-21");
    // Three days before 12-05 at the end of the day: 12-02 at the end of the day.
    assert_eq!(library.run("2026-12-02"), (0, 1));
    assert_eq!(library.run("2026-12-03"), (1, 0));
    assert_eq!(library.loan("0001"), result("2026-12-17", 1, None));
}

#[test]
fn a_hold_a_debt_and_age_refuse_and_a_patron_can_turn_it_off() {
    let library = library();
    let (ana, bia, cora, dan) = (
        library.patron("1", None),
        library.patron("2", None),
        library.patron("3", None),
        library.patron("4", None),
    );
    library.lend("0001", ana, "2026-11-21");
    let placed = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron: bia,
            barcode: "0001".to_owned(),
            level: HoldLevel::Item,
            pickup: library.central,
            from: None,
            until: None,
            note: None,
            at: at("2026-11-22"),
            send: None,
            by_patron: false,
        })),
    );
    assert!(
        matches!(
            placed,
            Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(_)))
        ),
        "{placed:?}"
    );
    // Cora returns one loan three days late: 180.00, over the limit of 100.
    library.lend("0002", cora, "2026-11-19");
    library.lend("0003", cora, "2026-11-21");
    let returned = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0002".to_owned(),
            desk: library.central,
            at: at("2026-12-06"),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    );
    assert!(
        matches!(
            returned,
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(_)))
        ),
        "{returned:?}"
    );
    library.lend("0004", dan, "2026-11-21");
    // Dan does not want automatic renewals: the run does not look at the loan.
    library.set_auto_renew(dan, false).unwrap();
    assert_eq!(library.run("2026-12-06"), (0, 2));
    assert_eq!(
        library.loan("0001"),
        result("2026-12-05", 0, Some("on_reserve"))
    );
    assert_eq!(
        library.loan("0003"),
        result("2026-12-05", 0, Some("too_much_owing"))
    );
    assert_eq!(library.loan("0004"), result("2026-12-05", 0, None));

    // Fourteen days after the loan was made, too late comes before the hold.
    library.rule("no_auto_renewal_after", "14");
    assert_eq!(library.run("2026-12-07"), (0, 2));
    assert_eq!(
        library.loan("0001"),
        result("2026-12-05", 0, Some("auto_too_late"))
    );
}

#[test]
fn a_rule_without_automatic_renewal_leaves_the_loan_unmarked() {
    let library = library();
    library.rule("auto_renew", "0");
    let ana = library.patron("1", None);
    library.lend("0001", ana, "2026-11-21");
    assert_eq!(library.run("2026-12-06"), (0, 0));
    // A later change of the rule does not mark the loan already made.
    library.rule("auto_renew", "1");
    assert_eq!(library.run("2026-12-07"), (0, 0));
    assert_eq!(library.loan("0001"), result("2026-12-05", 0, None));
}

#[test]
fn a_notice_per_loan_for_a_renewal_or_a_changed_refusal_the_cron_names() {
    let library = library();
    let (ana, bia, cora) = (
        library.patron("1", Some(" ana@example.org ")),
        library.patron("2", None),
        library.patron("3", None),
    );
    library.wants_notice(ana, false);
    library.wants_notice(cora, false);
    library.lend("0001", ana, "2026-11-21");
    library.lend("0002", ana, "2026-11-21");
    library.hold(bia, "0002");
    // Cora owes 180.00: refused, but Koha's cron sends no notice for it.
    library.lend("0003", cora, "2026-11-19");
    library.lend("0004", cora, "2026-11-21");
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
            barcode: "0003".to_owned(),
            desk: library.central,
            at: at("2026-12-06"),
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        })),
    )
    .unwrap();
    assert_eq!(library.run("2026-12-06"), (1, 2));
    let central = library.central.0;
    let sent = vec![
        (
            ana.0,
            central,
            "pending".to_owned(),
            "0001 auto_renew".to_owned(),
        ),
        (
            ana.0,
            central,
            "pending".to_owned(),
            "0002 on_reserve".to_owned(),
        ),
    ];
    assert_eq!(library.notices(), sent);
    // The same hold again, and a renewed loan too soon: nothing new.
    assert_eq!(library.run("2026-12-07"), (0, 3));
    assert_eq!(library.notices(), sent);
}

#[test]
fn a_digest_lists_the_patrons_loans_but_those_too_soon() {
    let library = library();
    let (dan, bia, eva) = (
        library.patron("1", None),
        library.patron("2", None),
        library.patron("3", Some("eva@example.org")),
    );
    library.wants_notice(dan, true);
    library.wants_notice(eva, true);
    library.lend("0001", dan, "2026-11-21");
    library.lend("0002", dan, "2026-11-25");
    library.lend("0003", dan, "2026-11-21");
    library.hold(bia, "0003");
    // Eva's only loan is too soon: no notice.
    library.lend("0004", eva, "2026-11-25");
    assert_eq!(library.run("2026-12-06"), (1, 3));
    // Dan has no e-mail address: the notice is failed, as Koha's queue ends.
    assert_eq!(
        library.notices(),
        [(
            dan.0,
            library.central.0,
            "failed".to_owned(),
            "0001 auto_renew,0003 on_reserve".to_owned(),
        )]
    );
}

#[test]
fn with_the_notices_off_the_run_queues_nothing() {
    let library = library_with(CirculationFile {
        automatic_renewal_notices: Some(false),
        ..CirculationFile::default()
    });
    let ana = library.patron("1", Some("ana@example.org"));
    library.wants_notice(ana, false);
    library.lend("0001", ana, "2026-11-21");
    assert_eq!(library.run("2026-12-06"), (1, 0));
    assert!(library.notices().is_empty());
}

#[test]
fn the_loans_show_the_automatic_renewal_while_the_patron_has_it_on() {
    use elzevir_app::loans::{LoanDesk, ScheduledRenewal};
    use elzevir_app::patrons::{PatronDesk, PatronRefusal};
    use elzevir_domain::auto_renewal::{AutoRenewal, AutoRenewalRefusal};
    let library = library();
    let (ana, bia) = (library.patron("1", None), library.patron("2", None));
    library.lend("0001", ana, "2026-11-21");
    library.lend("0002", ana, "2026-11-21");
    library.hold(bia, "0002");
    let shown = |library: &Library| {
        LoanDesk::loans(&library.store, ana, None, date(2026, 11, 20))
            .unwrap()
            .into_iter()
            .map(|loan| loan.auto_renewal)
            .collect::<Vec<_>>()
    };
    assert_eq!(shown(&library), [Some(ScheduledRenewal { last: None }); 2]);
    library.run("2026-12-06");
    let held = ScheduledRenewal {
        last: Some(AutoRenewal::Refused(AutoRenewalRefusal::OnHold)),
    };
    // The renewed loan is due later, so it comes second.
    assert_eq!(
        shown(&library),
        [Some(held), Some(ScheduledRenewal { last: None })]
    );
    library.set_auto_renew(ana, false).unwrap();
    assert_eq!(shown(&library), [None, None]);
    assert!(
        !PatronDesk::patron(&library.store, ana)
            .unwrap()
            .unwrap()
            .auto_renew
    );
    assert!(matches!(
        library.set_auto_renew(PatronId(999), true),
        Err(CommandFailed::Rejected(WriteRefusal::Patrons(
            PatronRefusal::UnknownPatron
        )))
    ));
}

/// A loan the library leaves out does not renew itself, and says so once in the notice
/// (docs/specs/circulation/renewal.md, item 9b).
#[test]
fn an_item_left_out_of_renewals_does_not_renew_itself() {
    let library = library();
    let ana = library.patron("1", None);
    library.lend("0001", ana, "2026-11-21");
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeNoRenewal(NoRenewalChange {
            items: NoRenewal::Collection(None),
            renews: false,
        })),
    )
    .unwrap();
    assert_eq!(library.run("2026-12-06"), (0, 1));
    assert_eq!(
        library.loan("0001"),
        result("2026-12-05", 0, Some("item_denied_renewal"))
    );
}
