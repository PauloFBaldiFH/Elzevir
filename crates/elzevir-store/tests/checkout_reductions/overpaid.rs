// SPDX-License-Identifier: GPL-3.0-or-later
//! A fine that goes down below what was paid of it gives the difference back as a credit
//! (docs/specs/circulation/account.md, item 5a; finding DIN-1 of the audit of rules).

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::loans::ReturnDate;
use elzevir_domain::calendar::DatedEntry;
use jiff::civil::date;

use super::*;

/// A loan due on Friday, 2026-11-20, that grows 1.00 for each day late until `day` of
/// November at 10:00.
fn late(dir: &tempfile::TempDir, day: u32) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("renewalsallowed", "3"),
        ("renewalperiod", "7"),
    ]);
    library
        .lend("0001", "2026-11-13T10:00:00-03:00", false)
        .unwrap();
    charge_overdues(&library, &format!("2026-11-{day}T10:00:00-03:00"));
    library
}

/// The return at the end of November, dated on `day` of November when there is one.
fn give_back(library: &Library, day: Option<u32>) -> CheckedIn {
    let returned = day.map(|day| {
        let date = format!("2026-11-{day}T12:00:00-03:00[America/Sao_Paulo]");
        ReturnDate::Given(date.parse().unwrap())
    });
    let request = CheckinRequest {
        barcode: "0001".to_owned(),
        desk: library.central,
        at: "2026-11-30T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        returned,
        at_desk: false,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    };
    let command = WriteCommand::Circulation(CirculationCommand::Checkin(request));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => done,
        other => panic!("{other:?}"),
    }
}

/// What the patron would have to spend if every credit paid what is owed; negative when
/// credits are left.
fn balance(library: &Library) -> i64 {
    library.read("SELECT coalesce(sum(outstanding), 0) FROM account_lines")
}

#[test]
fn a_fine_paid_whole_and_brought_down_gives_the_difference_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    assert_eq!(lines(&library), "OVERDUE 800 800");
    pay(&library, PaymentKind::Payment, 800, &[1]).unwrap();
    // The Item was in the return box since the third day late.
    let back = give_back(&library, Some(23));
    assert_eq!(
        (back.fine, back.overpaid),
        (Some(Money(300)), Some(Money(500)))
    );
    assert_eq!(
        lines(&library),
        "OVERDUE 300 0, PAYMENT -800 0, OVERPAYMENT -500 -500"
    );
    // What was given back is given back once: the fine takes a refund of what it kept.
    assert_eq!(refundable(&library, 1), 300);
}

#[test]
fn a_fine_that_should_not_exist_gives_everything_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 23);
    pay(&library, PaymentKind::Payment, 200, &[1]).unwrap();
    let back = give_back(&library, Some(20));
    assert_eq!((back.fine, back.overpaid), (None, Some(Money(200))));
    assert_eq!(
        lines(&library),
        "OVERDUE 0 0, PAYMENT -200 0, OVERPAYMENT -200 -200"
    );
}

#[test]
fn what_is_not_over_or_was_let_go_gives_nothing_back() {
    // Paid less than the new amount: the fine owes the rest, as before.
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Payment, 200, &[1]).unwrap();
    let back = give_back(&library, Some(23));
    assert_eq!((back.fine, back.overpaid), (Some(Money(300)), None));
    assert_eq!(lines(&library), "OVERDUE 300 100, PAYMENT -200 0");

    // Written off whole: nobody gave anything.
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Writeoff, 800, &[1]).unwrap();
    let back = give_back(&library, Some(20));
    assert_eq!((back.fine, back.overpaid), (None, None));
    assert_eq!(lines(&library), "OVERDUE 0 0, WRITEOFF -800 0");

    // Six written off and two paid: only what was paid over the new amount.
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Writeoff, 600, &[1]).unwrap();
    pay(&library, PaymentKind::Payment, 200, &[1]).unwrap();
    let back = give_back(&library, Some(21));
    assert_eq!(
        (back.fine, back.overpaid),
        (Some(Money(100)), Some(Money(100)))
    );
}

/// Records, later than the fines, that the branches closed from the 24th to the 26th.
fn close_three_days(library: &Library) {
    for branch in [library.central, library.annex] {
        let change = CalendarChange {
            branch,
            action: CalendarAction::SetDates {
                first: date(2026, 11, 24),
                last: date(2026, 11, 26),
                entry: DatedEntry::Closed,
                text: HolidayText {
                    title: "Fechado".to_owned(),
                    description: None,
                },
            },
        };
        let command = WriteCommand::Circulation(CirculationCommand::ChangeCalendar(change));
        submit(&library.store, command).unwrap();
    }
}

#[test]
fn the_daily_run_gives_back_what_a_closure_takes_off_and_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Payment, 800, &[1]).unwrap();
    close_three_days(&library);
    charge_overdues(&library, "2026-11-28T18:00:00-03:00");
    let down = "OVERDUE 500 0, PAYMENT -800 0, OVERPAYMENT -300 -300";
    assert_eq!(lines(&library), down);
    // Run again, nothing moves. The next day is owed, and the credit waits for the desk.
    charge_overdues(&library, "2026-11-28T19:00:00-03:00");
    assert_eq!(lines(&library), down);
    charge_overdues(&library, "2026-11-29T10:00:00-03:00");
    assert_eq!(
        lines(&library),
        "OVERDUE 600 100, PAYMENT -800 0, OVERPAYMENT -300 -300"
    );
}

#[test]
fn a_renewal_gives_back_what_was_paid_over_the_fine_it_stops() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Payment, 800, &[1]).unwrap();
    close_three_days(&library);
    let renewed = library
        .renew("0001", "2026-11-28T18:00:00-03:00", false)
        .unwrap();
    assert_eq!(
        (renewed.fine, renewed.overpaid),
        (Some(Money(500)), Some(Money(300)))
    );
}

/// Koha takes what was let go off each time the fine goes down, and gives nothing back the
/// second time (DEV-0056).
#[test]
fn a_fine_that_goes_down_twice_gives_back_all_that_was_paid_over_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Writeoff, 200, &[1]).unwrap();
    pay(&library, PaymentKind::Payment, 600, &[1]).unwrap();
    close_three_days(&library);
    charge_overdues(&library, "2026-11-28T18:00:00-03:00");
    let back = give_back(&library, Some(23));
    assert_eq!(
        (back.fine, back.overpaid),
        (Some(Money(300)), Some(Money(200)))
    );
    assert_eq!(
        lines(&library),
        "OVERDUE 300 0, WRITEOFF -200 0, PAYMENT -600 0, OVERPAYMENT -100 -100, \
         OVERPAYMENT -200 -200"
    );
}

/// Koha gives the difference back whole, over what the desk had handed already (DEV-0056).
#[test]
fn what_the_desk_refunded_before_is_not_given_back_again() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Payment, 800, &[1]).unwrap();
    reduce(&library, asked(&library, 1, HANDED, 200, 1)).unwrap();
    let back = give_back(&library, Some(23));
    assert_eq!(
        (back.fine, back.overpaid),
        (Some(Money(300)), Some(Money(300)))
    );

    // A refund left on the fine itself was not taken away.
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Payment, 400, &[1]).unwrap();
    reduce(&library, asked(&library, 1, CREDITED, 100, 1)).unwrap();
    let back = give_back(&library, Some(23));
    assert_eq!(
        (back.fine, back.overpaid),
        (Some(Money(300)), Some(Money(100)))
    );
}

/// The payment void, the fine owes again what it had paid, and the credit is there for it.
#[test]
fn voiding_the_payment_afterwards_leaves_the_fine_to_pay_and_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir, 28);
    pay(&library, PaymentKind::Payment, 800, &[1]).unwrap();
    give_back(&library, Some(23));
    void(&library, 2, None).unwrap();
    assert_eq!(balance(&library), 300);
    let used = UseCredits {
        patron: library.patron,
        desk: library.central,
        at: AT.parse().unwrap(),
    };
    let command = WriteCommand::Circulation(CirculationCommand::UseCredits(used));
    submit(&library.store, command).unwrap();
    assert_eq!(
        library.read::<i64>("SELECT outstanding FROM account_lines WHERE id = 1"),
        300
    );
}
