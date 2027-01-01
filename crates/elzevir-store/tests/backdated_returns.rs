// SPDX-License-Identifier: GPL-3.0-or-later
//! A check-in with a return date the desk gives, against the cases recorded on the Koha
//! oracle by `tools/koha-parity/backdated_returns.pl`
//! (docs/specs/circulation/check-in.md, items 15 to 21; evolution roadmap item W2-14).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::accounts::{AccountLineId, PaymentRequest, VoidRequest};
use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, ItemData, ItemStatus, NewInstance, NewItem,
    NewRecord, RecordItems,
};
use elzevir_app::circulation_rules::{
    CirculationCommand, CirculationOutput, CirculationRefusal, OverduesCharged, RuleChange,
};
use elzevir_app::clock_hold::{ClockHold, StoredClock as _};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::loans::{
    CheckedIn, CheckinRefusal, CheckinRequest, CheckoutRequest, LoanDesk, ReturnDate,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronFields, PatronOutput, ReadingHistory,
};
use elzevir_app::tasks::TaskCommand;
use elzevir_domain::account::PaymentKind;
use elzevir_domain::calendar::DatedEntry;
use elzevir_domain::catalog::{BranchId, InstanceId, Money};
use elzevir_domain::checkin::LoanOutcome;
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Zoned;
use jiff::civil::date;

const ORACLE: &str = include_str!("data/koha-backdated-returns-oracle.tsv");

/// When the check-ins are made: after every recorded return date but the future one.
const NOW: &str = "2026-12-28T10:00:00";

fn submit(
    store: &ElzevirStore,
    command: WriteCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    store.submit(command).unwrap().wait()
}

fn zoned(at: &str) -> Zoned {
    format!("{at}-03:00[America/Sao_Paulo]").parse().unwrap()
}

struct Library {
    store: ElzevirStore,
    branch: BranchId,
    category: PatronCategoryId,
    instance: InstanceId,
}

/// One branch closed on Sundays, 2026-12-24 and 2026-12-25, with the oracle's rule: 1.00
/// a day, no grace, one day of suspension for each day late, and loans of eleven open
/// days, which fall due on 2026-12-14 when lent on 2026-12-01, as the oracle's did.
fn library(dir: &tempfile::TempDir) -> Library {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code, name) in [
        (CodeTable::Branch, "B1", "Central"),
        (CodeTable::ItemType, "P1", "Livros"),
    ] {
        submit(
            &store,
            WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: code.to_owned(),
                name: name.to_owned(),
            }])),
        )
        .unwrap();
    }
    let branch = store.codes().unwrap().branches.first().unwrap().id;
    closed_days_and_rule(&store, branch);
    let Ok(WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(category)))) = submit(
        &store,
        WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
            name: "Adulto".to_owned(),
            enrolment: Enrolment::Until(date(2099, 12, 31)),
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
    Library {
        store,
        branch,
        category,
        instance,
    }
}

/// The branch's closed days and the oracle's rule.
fn closed_days_and_rule(store: &ElzevirStore, branch: BranchId) {
    let text = |title: &str| HolidayText {
        title: title.to_owned(),
        description: None,
    };
    for action in [
        CalendarAction::CloseWeekday {
            weekday: 0,
            text: text("Domingo"),
        },
        CalendarAction::SetDates {
            first: date(2026, 12, 24),
            last: date(2026, 12, 25),
            entry: DatedEntry::Closed,
            text: text("Fechado"),
        },
    ] {
        submit(
            store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch,
                action,
            })),
        )
        .unwrap();
    }
    let values = [
        ("maxissueqty", "50"),
        ("issuelength", "11"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("firstremind", "0"),
        ("finedays", "1"),
        ("suspension_chargeperiod", "1"),
    ]
    .iter()
    .map(|(rule, value)| ((*rule).to_owned(), Some((*value).to_owned())))
    .collect();
    submit(
        store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values,
        })),
    )
    .unwrap();
}

impl Library {
    /// A fictional patron and an Item of their own, lent on 2026-12-01 at 10:00.
    fn loan(&self, number: usize) -> (PatronId, String) {
        let Ok(WriteOutput::Patrons(PatronOutput::Added(patron))) = submit(
            &self.store,
            WriteCommand::Patrons(PatronCommand::Add(Box::new(PatronFields {
                cardnumber: format!("FICT{number:04}"),
                surname: "Ficticio".to_owned(),
                first_name: None,
                preferred_name: None,
                second_email: None,
                external_id: None,
                cpf: None,
                date_of_birth: None,
                email: None,
                phone: None,
                mobile_number: None,
                address: None,
                branch: self.branch,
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
        let barcode = format!("{number:04}");
        submit(
            &self.store,
            WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
                instance: self.instance,
                item: ItemData {
                    barcode: Some(barcode.clone()),
                    status: ItemStatus::default(),
                    ..ItemData::new("B1", "P1")
                },
            }))),
        )
        .unwrap();
        let Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(lent))) = submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
                patron,
                barcode: barcode.clone(),
                desk: self.branch,
                on_site: false,
                confirmed: true,
                exception: None,
                keep_loan_period: false,
                later_in_list: false,
                chosen_due: None,
                automatic_renewal: false,
                at: zoned("2026-12-01T10:00:00"),
            })),
        ) else {
            panic!("the checkout failed");
        };
        assert_eq!(lent.due, zoned("2026-12-14T23:59:00"));
        (patron, barcode)
    }

    fn give_back(
        &self,
        barcode: &str,
        returned: Option<Zoned>,
    ) -> Result<CheckedIn, CheckinRefusal> {
        self.check_in(barcode, returned.map(ReturnDate::Given))
    }

    fn check_in(
        &self,
        barcode: &str,
        returned: Option<ReturnDate>,
    ) -> Result<CheckedIn, CheckinRefusal> {
        match submit(
            &self.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(CheckinRequest {
                barcode: barcode.to_owned(),
                desk: self.branch,
                at: zoned(NOW),
                returned,
                at_desk: false,
                parts_checked: false,
                fill_hold: false,
                branch_desk: None,
            })),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => Ok(done),
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkin(refusal),
            ))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn read<T: rusqlite::types::FromSql>(&self, sql: &str, patron: PatronId) -> Option<T> {
        self.store
            .readers()
            .read(|c| {
                use rusqlite::OptionalExtension;
                c.query_row(sql, [patron.0], |row| row.get(0)).optional()
            })
            .unwrap()
    }
}

/// One recorded case: what the desk gave and what Koha did.
struct Case<'a> {
    name: &'a str,
    on_return: bool,
    grown: &'a str,
    returned: &'a str,
    fine: &'a str,
    status: &'a str,
    returned_on: &'a str,
    suspended_until: &'a str,
}

fn cases() -> Vec<Case<'static>> {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let [
                name,
                on_return,
                _,
                grown,
                returned,
                fine,
                status,
                returned_on,
                suspended,
            ] = fields[..]
            else {
                panic!("{line}");
            };
            Case {
                name,
                on_return: on_return == "1",
                grown,
                returned,
                fine,
                status,
                returned_on,
                suspended_until: suspended,
            }
        })
        .collect()
}

/// Koha's `12.00` in cents.
fn cents(amount: &str) -> i64 {
    let (units, hundredths) = amount.split_once('.').unwrap();
    units.parse::<i64>().unwrap() * 100 + hundredths.parse::<i64>().unwrap()
}

#[test]
fn a_backdated_return_charges_and_suspends_as_koha_does() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let cases = cases();
    assert_eq!(cases.len(), 14, "the recording has its fourteen cases");
    let mut compared = 0;
    for (number, case) in cases.iter().enumerate() {
        // Elzevir always charges on return (decision F-01): the cases with
        // `CalculateFinesOnReturn` off show what Koha does without it, and have no setting
        // here to compare with.
        if !case.on_return || case.name == "before_checkout" || case.name == "future" {
            continue;
        }
        let (patron, barcode) = library.loan(number);
        if case.grown != "-" {
            let run = submit(
                &library.store,
                WriteCommand::Circulation(CirculationCommand::ChargeOverdues {
                    at: zoned("2026-12-21T10:00:00"),
                }),
            );
            let Ok(WriteOutput::Circulation(CirculationOutput::OverduesCharged(OverduesCharged {
                charged: 1,
                ..
            }))) = run
            else {
                panic!("{run:?}");
            };
            assert_eq!(
                library.read::<i64>(
                    "SELECT amount FROM account_lines WHERE patron_id = ?1",
                    patron
                ),
                Some(cents(case.grown)),
                "{}: the daily run grows the fine as Koha's case starts",
                case.name
            );
        }
        let returned = zoned(&format!("{}:00", case.returned.replace(' ', "T")));
        let back = library.give_back(&barcode, Some(returned)).unwrap();
        let fine = (case.fine != "-").then(|| cents(case.fine));
        assert_eq!(back.fine.map(|fine| fine.0), fine, "{}", case.name);
        let line = library.read::<String>(
            "SELECT amount || ' ' || status FROM account_lines WHERE patron_id = ?1",
            patron,
        );
        let koha_line = (case.fine != "-").then(|| format!("{} {}", cents(case.fine), case.status));
        assert_eq!(line, koha_line, "{}", case.name);
        let returned_at = library
            .store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT returned_at FROM returned_loans r
                     JOIN items i ON i.id = r.item_id WHERE i.barcode = ?1",
                    [&barcode],
                    |row| row.get::<_, String>(0),
                )
            })
            .unwrap();
        assert_eq!(
            returned_at.get(..16).unwrap().replace('T', " "),
            case.returned_on,
            "{}",
            case.name
        );
        let until = back
            .suspended_until()
            .unwrap()
            .map_or_else(|| "-".to_owned(), |until| until.to_string());
        assert_eq!(until, case.suspended_until, "{}", case.name);
        compared += 1;
    }
    assert_eq!(compared, 9, "every case with fines on return is compared");
}

/// O-4 of the operation audit: a computer in the wrong year charged thousands
/// (docs/specs/operations/clock.md, items 5 to 7).
#[test]
fn a_date_in_doubt_charges_and_suspends_nobody_until_somebody_confirms_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let (before, first) = library.loan(1);
    let hold = ClockHold {
        last: "2009-12-01T10:00:00Z".parse().unwrap(),
        found: "2026-12-01T13:00:00Z".parse().unwrap(),
        loan: 1,
        renewal: 0,
    };
    let clock = |command| submit(&library.store, WriteCommand::Tasks(command));
    let confirm = || {
        clock(TaskCommand::ConfirmClock {
            at: zoned(NOW).timestamp(),
        })
    };
    assert!(confirm().is_err(), "nothing waits for it yet");
    clock(TaskCommand::HoldForClock(hold)).unwrap();
    assert_eq!(library.store.clock_hold(), Ok(Some(hold)));
    let (after, second) = library.loan(2);
    let doubted = library.store.loans_in_doubt(&hold).unwrap();
    assert_eq!(doubted.total, 1);
    assert_eq!(
        doubted.first.first().unwrap().barcode.as_deref(),
        Some("0002")
    );
    assert_eq!(library.store.worked_while_held(), Ok(true));

    let back = library.give_back(&first, None).unwrap();
    assert_eq!((back.fine, back.suspended_until().unwrap()), (None, None));
    let lines = "SELECT count(*) FROM account_lines WHERE patron_id = ?1";
    assert_eq!(library.read::<i64>(lines, before), Some(0));

    confirm().unwrap();
    assert_eq!(library.store.clock_hold(), Ok(None));
    let back = library.give_back(&second, None).unwrap();
    assert!(back.fine.is_some(), "{back:?}");
    assert!(back.suspended_until().unwrap().is_some(), "{back:?}");
    assert_eq!(library.read::<i64>(lines, after), Some(1));
}

#[test]
fn a_return_date_after_now_or_before_the_checkout_is_refused_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let (patron, barcode) = library.loan(1);
    // Koha takes both and charges 17.00 for the future one (DEV-0009).
    assert_eq!(
        library.give_back(&barcode, Some(zoned("2027-01-05T12:00:00"))),
        Err(CheckinRefusal::ReturnedInFuture(
            "2027-01-05T12:00:00".parse().unwrap()
        ))
    );
    assert_eq!(
        library.give_back(&barcode, Some(zoned("2026-11-30T12:00:00"))),
        Err(CheckinRefusal::ReturnedBeforeCheckout(date(2026, 12, 1)))
    );
    // A minute after now is the future too; the moment of the checkout itself is not
    // before it.
    assert_eq!(
        library.give_back(&barcode, Some(zoned("2026-12-28T10:01:00"))),
        Err(CheckinRefusal::ReturnedInFuture(
            "2026-12-28T10:01:00".parse().unwrap()
        ))
    );
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM loans WHERE patron_id = ?1", patron),
        Some(1),
        "the loan is still out"
    );
    assert_eq!(
        library.read::<i64>(
            "SELECT count(*) FROM account_lines WHERE patron_id = ?1",
            patron
        ),
        Some(0)
    );
    let back = library
        .give_back(&barcode, Some(zoned("2026-12-01T10:00:00")))
        .unwrap();
    assert_eq!(back.loan, LoanOutcome::Ended { overdue: false });
    assert_eq!(back.fine, None);
}

#[test]
fn the_return_date_ends_the_loan_and_the_rest_happens_now() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let (patron, barcode) = library.loan(1);
    let back = library
        .give_back(&barcode, Some(zoned("2026-12-18T12:00:00")))
        .unwrap();
    assert_eq!(back.loan, LoanOutcome::Ended { overdue: true });
    assert_eq!(back.patron, Some(patron));
    // The audit entry carries both moments: the check-in's time and the date given.
    let command: String = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT command FROM audit_log WHERE kind = 'circ.checkin'",
                [],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert!(
        command.contains("\"at\":\"2026-12-28T10:00:00-03:00[America/Sao_Paulo]\""),
        "{command}"
    );
    assert!(
        command.contains("\"returned\":\"2026-12-18T12:00:00-03:00[America/Sao_Paulo]\""),
        "{command}"
    );
    // The suspension is recorded when the check-in is made, from the date given.
    assert_eq!(
        library.read::<String>(
            "SELECT expires || ' ' || substr(created_at, 1, 10) FROM patron_restrictions
             WHERE patron_id = ?1",
            patron
        ),
        Some("2026-12-23 2026-12-28".to_owned())
    );
    // An Item not on loan reads no return date: it is simply back.
    let again = library
        .give_back(&barcode, Some(zoned("2026-12-02T12:00:00")))
        .unwrap();
    assert_eq!(again.loan, LoanOutcome::NotOnLoan);
}

#[test]
fn a_reading_of_the_return_box_counts_from_the_last_open_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    // Monday 2026-12-28 at 10:00: Sunday is closed, so the box counts from Saturday, at the
    // same time of day.
    let box_date = library
        .store
        .return_box(library.branch, &zoned(NOW))
        .unwrap()
        .unwrap();
    assert_eq!(box_date, zoned("2026-12-26T10:00:00"));

    let (patron, barcode) = library.loan(1);
    let back = library
        .check_in(&barcode, Some(ReturnDate::ReturnBox(box_date.clone())))
        .unwrap();
    assert_eq!(back.loan, LoanOutcome::Ended { overdue: true });
    assert_eq!(back.returned, Some("2026-12-26T10:00:00".parse().unwrap()));
    // The oracle's `after_holidays` case: the same fine as a return given on that day.
    let given = cases()
        .into_iter()
        .find(|case| case.name == "after_holidays")
        .unwrap();
    assert_eq!(back.fine.map(|fine| fine.0), Some(cents(given.fine)));
    // The audit entry says the box gave the date.
    let command: Option<String> = library.read(
        "SELECT command FROM audit_log WHERE kind = 'circ.checkin' AND ?1 > 0",
        patron,
    );
    assert!(
        command.as_deref().is_some_and(|command| command.contains(
            "\"returned\":{\"ReturnBox\":\"2026-12-26T10:00:00-03:00[America/Sao_Paulo]\"}"
        )),
        "{command:?}"
    );

    // An Item lent after the box's day cannot have waited in it since then: its loan ends
    // at the check-in, where the same date typed by the operator is refused.
    let (_, barcode) = library.loan(2);
    let before = ReturnDate::ReturnBox(zoned("2026-11-30T10:00:00"));
    let back = library.check_in(&barcode, Some(before)).unwrap();
    assert_eq!(back.loan, LoanOutcome::Ended { overdue: true });
    assert_eq!(back.returned, None);
}

#[test]
fn a_terminals_date_that_cannot_be_right_gives_way_to_the_check_in() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for (number, sent, used) in [
        (1, "2026-12-18T12:00:00", true),
        (2, "2026-12-28T10:00:01", false),
        (3, "2026-12-01T09:59:59", false),
    ] {
        let (_, barcode) = library.loan(number);
        let sent = zoned(sent);
        let back = library
            .check_in(&barcode, Some(ReturnDate::Terminal(sent.clone())))
            .unwrap();
        assert_eq!(back.loan, LoanOutcome::Ended { overdue: true });
        assert_eq!(back.returned, used.then(|| sent.datetime()), "{sent}");
    }
    // An Item that was not on loan is not refused either.
    let ahead = ReturnDate::Terminal(zoned("2026-12-29T10:00:00"));
    let back = library.check_in("0001", Some(ahead)).unwrap();
    assert_eq!(back.loan, LoanOutcome::NotOnLoan);
}

#[test]
fn a_branch_that_never_opens_has_no_return_box_date() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for weekday in 1..=6 {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch: library.branch,
                action: CalendarAction::CloseWeekday {
                    weekday,
                    text: HolidayText {
                        title: "Fechado".to_owned(),
                        description: None,
                    },
                },
            })),
        )
        .unwrap();
    }
    assert_eq!(
        library.store.return_box(library.branch, &zoned(NOW)),
        Ok(None)
    );
}

/// What Koha leaves on the account when a fine that was paid goes down, recorded on the
/// oracle by `tools/koha-parity/overpaid_fines.pl` (docs/specs/circulation/account.md, item
/// 5a).
const OVERPAID: &str = include_str!("data/koha-overpaid-fines-oracle.tsv");

impl Library {
    /// The run of the day of December when the loan's fine is `amount`, with 1.00 for each
    /// day late but Sunday the 20th.
    fn fine_becomes(&self, amount: &str) {
        let day = match amount {
            "3.00" => 17,
            "5.00" => 19,
            "6.00" => 21,
            other => panic!("no day for {other}"),
        };
        let at = zoned(&format!("2026-12-{day}T10:00:00"));
        let run = CirculationCommand::ChargeOverdues { at };
        submit(&self.store, WriteCommand::Circulation(run)).unwrap();
    }

    fn settle(&self, patron: PatronId, kind: PaymentKind, amount: &str) {
        let line = self.line(patron, 1);
        let paid = CirculationCommand::Pay(PaymentRequest {
            patron,
            kind,
            amount: Money(cents(amount)),
            lines: vec![line],
            desk: self.branch,
            at: zoned("2026-12-21T11:00:00"),
            method: None,
            send: None,
            register: None,
            terminal: None,
        });
        submit(&self.store, WriteCommand::Circulation(paid)).unwrap();
    }

    fn void(&self, patron: PatronId, number: usize) {
        let void = CirculationCommand::VoidCredit(VoidRequest {
            patron,
            line: self.line(patron, number),
            note: None,
            desk: self.branch,
            at: zoned("2026-12-28T11:00:00"),
            register: None,
            no_money_left: false,
        });
        submit(&self.store, WriteCommand::Circulation(void)).unwrap();
    }

    /// The patron's line of this number, the first being 1.
    fn line(&self, patron: PatronId, number: usize) -> AccountLineId {
        let mut account = self.store.account(patron).unwrap();
        account.sort_by_key(|line| line.id.0);
        account.get(number - 1).unwrap().id
    }

    /// The lines of the account, as the recording writes them.
    fn account(&self, patron: PatronId) -> String {
        self.read(
            "SELECT group_concat(coalesce(debit_type, credit_type) || ' ' || coalesce(status, '-')
                 || ' ' || amount || ' ' || outstanding, ', ')
             FROM (SELECT * FROM account_lines WHERE patron_id = ?1 ORDER BY id)",
            patron,
        )
        .unwrap_or_default()
    }
}

#[test]
fn a_paid_fine_that_goes_down_leaves_the_account_as_koha_does() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let mut cases = 0;
    let recorded = OVERPAID.lines().filter(|line| !line.starts_with('#'));
    for (number, case) in recorded.enumerate() {
        let [name, steps, lines] = case.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        let (patron, barcode) = library.loan(number);
        for step in steps.split(", ") {
            match step.split_once(' ').unwrap() {
                ("fine", amount) => library.fine_becomes(amount),
                ("pay", amount) => library.settle(patron, PaymentKind::Payment, amount),
                ("writeoff", amount) => library.settle(patron, PaymentKind::Writeoff, amount),
                ("back", day) => {
                    let returned = zoned(&format!("2026-12-{day}T12:00:00"));
                    library.give_back(&barcode, Some(returned)).unwrap();
                }
                ("void", line) => library.void(patron, line.parse().unwrap()),
                other => panic!("{other:?}"),
            }
        }
        // Koha takes what was let go off the fine again each time it goes down (DEV-0056).
        let lines = if name == "goes down twice, let go" {
            format!("{lines}, OVERPAYMENT - -100 -100")
        } else {
            lines.to_owned()
        };
        assert_eq!(library.account(patron), lines, "{name}: {steps}");
        // The next case's runs are of its own loan alone.
        library.give_back(&barcode, None).unwrap();
        cases += 1;
    }
    assert_eq!(cases, 10, "every recorded case is compared");
}
