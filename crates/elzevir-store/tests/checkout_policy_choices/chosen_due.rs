// SPDX-License-Identifier: GPL-3.0-or-later
//! The due date chosen at the desk (evolution roadmap item W2-16, PR 2;
//! docs/specs/circulation/checkout.md, items 33 to 37), replayed against
//! `koha-chosen-due-dates-oracle.tsv`, recorded on the oracle by
//! `tools/koha-parity/chosen_due_dates.pl`, and refused by the server when the account may
//! not choose it, whatever the form sent.

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::staff::Permission;
use elzevir_domain::calendar::DatedEntry;
use jiff::civil::Date;

use super::desk_blocks::{account, written};
use super::*;

const RECORDING: &str = include_str!("../data/koha-chosen-due-dates-oracle.tsv");

/// The moment the recording lends each Item.
const RECORDED_AT: &str = "2099-03-02T10:00:00-03:00[America/Sao_Paulo]";

const AT: &str = "2026-11-11T10:00:00-03:00[America/Sao_Paulo]";

/// What the desk sends with the barcode.
#[derive(Clone, Default)]
struct Asked {
    due: Option<Date>,
    confirmed: bool,
    exception: Option<DeskException>,
    on_site: bool,
}

fn lend_until(
    library: &Library,
    actor: Option<i64>,
    (barcode, at): (&str, &str),
    asked: Asked,
) -> Result<CheckedOut, CheckoutRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::Checkout(CheckoutRequest {
        patron: library.patron,
        barcode: barcode.to_owned(),
        desk: library.annex,
        on_site: asked.on_site,
        confirmed: asked.confirmed,
        exception: asked.exception,
        keep_loan_period: false,
        later_in_list: false,
        chosen_due: asked.due,
        automatic_renewal: false,
        at: at.parse().unwrap(),
    }));
    let done = match actor {
        Some(actor) => library.store.submit_as(actor, command),
        None => library.store.submit(command),
    };
    match done.unwrap().wait() {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedOut(lent))) => Ok(lent),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkout(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn until(due: Date) -> Asked {
    Asked {
        due: Some(due),
        ..Asked::default()
    }
}

/// The recording's library: 14 days counted by the calendar, closed on Sundays and on
/// 2099-03-10, a patron whose enrolment ends on `expires`, and a hard due date that closes
/// every later loan.
fn recorded(dir: &tempfile::TempDir, before_expiry: &str, expires: &str, hard: &str) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    let mut rules = vec![
        ("maxissueqty", "50"),
        ("issuelength", "14"),
        ("lengthunit", "days"),
        ("daysmode", "Calendar"),
    ];
    if hard != "-" {
        rules.extend([("hardduedate", hard), ("hardduedatecompare", "-1")]);
    }
    library.rules(&rules);
    let text = HolidayText {
        title: "Fechado".to_owned(),
        description: None,
    };
    let day = date(2099, 3, 10);
    for action in [
        CalendarAction::CloseWeekday {
            weekday: 0,
            text: text.clone(),
        },
        CalendarAction::SetDates {
            first: day,
            last: day,
            entry: DatedEntry::Closed,
            text,
        },
    ] {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch: library.central,
                action,
            })),
        )
        .unwrap();
    }
    if before_expiry == "1" {
        save(&library, true, 1).unwrap();
    }
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE patrons SET expires = ?1", [expires])
        .unwrap();
    library
}

/// Every recorded date the field can send comes to Koha's due date: the calendar, the loan
/// period, the hard due date and the end of the enrolment do not move it, and neither does
/// its being past, once confirmed.
#[test]
fn a_chosen_date_is_the_due_date_as_in_koha() {
    let mut replayed = 0;
    for line in RECORDING.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [case, before_expiry, expires, hard, given, _, _, due] = fields.as_slice() else {
            panic!("{line}");
        };
        let day = match *given {
            "-" => None,
            // The field takes a day, which ends at 23:59 as the loan period's does.
            given => match given.strip_suffix(" 23:59") {
                Some(day) => Some(day.parse::<Date>().unwrap()),
                None => continue,
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let library = recorded(&dir, before_expiry, expires, hard);
        let asked = Asked {
            due: day,
            confirmed: true,
            exception: Some(written("recorded case")),
            on_site: false,
        };
        let lent = lend_until(&library, None, ("0001", RECORDED_AT), asked).unwrap();
        let answered = lent.due.strftime("%Y-%m-%d %H:%M").to_string();
        assert_eq!(answered, *due, "{case} {before_expiry}");
        replayed += 1;
    }
    assert_eq!(replayed, 15);
}

/// A date after the loan period is a desk exception, with the account and the reason in
/// the audit entry; up to it, nothing is asked.
#[test]
fn a_date_after_the_loan_period_needs_an_exception() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let clerk = account(&library, "balcao", &[Permission::ChooseDueDate]);
    // 21 days from 2026-11-11: the last day of the period passes.
    let last = lend_until(
        &library,
        Some(clerk),
        ("0001", AT),
        until(date(2026, 12, 2)),
    );
    assert_eq!(last.unwrap().due.date(), date(2026, 12, 2));

    let beyond = until(date(2026, 12, 3));
    let asks = lend_until(&library, Some(clerk), ("0002", AT), beyond.clone());
    let Err(CheckoutRefusal::NeedsConfirmation(confirms)) = asks else {
        panic!("{asks:?}");
    };
    let [Confirm::DueBeyond { chosen, period }] = confirms.as_slice() else {
        panic!("{confirms:?}");
    };
    assert_eq!(chosen.date(), date(2026, 12, 3));
    assert_eq!(period.date(), date(2026, 12, 2));
    // Forged: confirmed without the exception, then with one the account may not open.
    let confirmed = Asked {
        confirmed: true,
        ..beyond
    };
    assert_eq!(
        lend_until(&library, Some(clerk), ("0002", AT), confirmed.clone()),
        Err(CheckoutRefusal::NeedsException(confirms.clone()))
    );
    let excepted = Asked {
        exception: Some(written("Exam period")),
        ..confirmed
    };
    assert_eq!(
        lend_until(&library, Some(clerk), ("0002", AT), excepted.clone()),
        Err(CheckoutRefusal::ExceptionNotPermitted(confirms))
    );
    let head = account(
        &library,
        "chefe",
        &[Permission::ChooseDueDate, Permission::DeskException],
    );
    let lent = lend_until(&library, Some(head), ("0002", AT), excepted).unwrap();
    assert_eq!(lent.due.date(), date(2026, 12, 3));
    let (actor, command): (i64, String) = rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT actor, command FROM audit_log WHERE kind = 'circ.checkout'
                 ORDER BY seq DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(actor, head);
    assert!(command.contains("\"2026-12-03\""), "{command}");
    assert!(command.contains("\"Exam period\""), "{command}");
}

/// Without the permission the server refuses any date, sooner ones too, and lends nothing.
#[test]
fn an_account_without_the_permission_chooses_no_date() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let clerk = account(&library, "balcao", &[Permission::DeskException]);
    for day in [date(2026, 11, 20), date(2027, 6, 30)] {
        let forged = Asked {
            confirmed: true,
            exception: Some(written("forged")),
            ..until(day)
        };
        assert_eq!(
            lend_until(&library, Some(clerk), ("0001", AT), forged),
            Err(CheckoutRefusal::DueDateNotPermitted)
        );
    }
    assert_eq!(library.read::<i64>("SELECT COUNT(*) FROM loans"), 0);
    let lent = lend_until(&library, Some(clerk), ("0001", AT), Asked::default()).unwrap();
    assert_eq!(lent.due.date(), date(2026, 12, 2));
}

/// A day before the checkout asks to be confirmed, by any account that may choose the date,
/// and then lends until it, already overdue; today asks nothing; and an on-site loan ends
/// today whatever the field says.
#[test]
fn a_past_day_is_confirmed_and_an_on_site_loan_ignores_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let clerk = account(&library, "balcao", &[Permission::ChooseDueDate]);
    let yesterday = until(date(2026, 11, 10));
    let asks = lend_until(&library, Some(clerk), ("0003", AT), yesterday.clone());
    let Err(CheckoutRefusal::NeedsConfirmation(confirms)) = asks else {
        panic!("{asks:?}");
    };
    assert!(
        matches!(confirms.as_slice(), [Confirm::DuePast(chosen)] if chosen.date() == date(2026, 11, 10)),
        "{confirms:?}"
    );
    let confirmed = Asked {
        confirmed: true,
        ..yesterday
    };
    let past = lend_until(&library, Some(clerk), ("0003", AT), confirmed).unwrap();
    assert_eq!(
        past.due.to_string(),
        "2026-11-10T23:59:00-03:00[America/Sao_Paulo]"
    );
    let today = lend_until(&library, None, ("0001", AT), until(date(2026, 11, 11))).unwrap();
    assert_eq!(
        today.due.to_string(),
        "2026-11-11T23:59:00-03:00[America/Sao_Paulo]"
    );
    let on_site = Asked {
        on_site: true,
        ..until(date(2027, 6, 30))
    };
    let lent = lend_until(&library, None, ("0002", AT), on_site).unwrap();
    assert_eq!(lent.due.date(), date(2026, 11, 11));
}

/// EMP-2 of the audit of 2026-12 (item 34a): a hard due date nobody changed after the term
/// lent the Item already overdue, without a word. The desk is asked now, whatever the
/// comparison, unless the date is a floor.
#[test]
fn a_hard_due_date_that_has_passed_asks_before_lending_overdue() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let rule = |name: &str, value: Option<&str>| {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
                scope: RuleScopeKey::default(),
                values: vec![(name.to_owned(), value.map(str::to_owned))],
            })),
        )
        .unwrap();
    };
    let term = date(2026, 6, 30);
    rule("hardduedate", Some("2026-06-30"));
    for compare in [None, Some("0"), Some("-1")] {
        rule("hardduedatecompare", compare);
        let asks = lend_until(&library, None, ("0001", AT), Asked::default());
        let Err(CheckoutRefusal::NeedsConfirmation(confirms)) = asks else {
            panic!("{compare:?}: {asks:?}");
        };
        assert!(
            matches!(confirms.as_slice(), [Confirm::RulesDuePast(due)] if due.date() == term),
            "{compare:?}: {confirms:?}"
        );
    }
    assert_eq!(library.read::<i64>("SELECT COUNT(*) FROM loans"), 0);
    // Another date chosen does not start overdue: it only asks for the exception of a date after
    // the period. Nor does a loan that ends today.
    let chosen = lend_until(&library, None, ("0002", AT), until(date(2026, 11, 20)));
    assert!(
        matches!(&chosen, Err(CheckoutRefusal::NeedsConfirmation(asked))
            if matches!(asked.as_slice(), [Confirm::DueBeyond { .. }])),
        "{chosen:?}"
    );
    let on_site = Asked {
        on_site: true,
        ..Asked::default()
    };
    lend_until(&library, None, ("0003", AT), on_site).unwrap();
    // As a floor the date changes nothing.
    rule("hardduedatecompare", Some("1"));
    let floor = lend_until(&library, None, ("0001", AT), Asked::default()).unwrap();
    assert_eq!(floor.due.date(), date(2026, 12, 2));
    // Whoever confirms lends it overdue, as in Koha.
    library
        .give_back("0001", library.annex, "2026-11-11T11:00:00-03:00")
        .unwrap();
    rule("hardduedatecompare", Some("0"));
    let confirmed = Asked {
        confirmed: true,
        ..Asked::default()
    };
    let past = lend_until(&library, None, ("0001", AT), confirmed).unwrap();
    assert_eq!(past.due.date(), term);
}
