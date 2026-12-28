// SPDX-License-Identifier: GPL-3.0-or-later
//! A fine that had grown and is worth less, or nothing, later on
//! (docs/specs/circulation/account.md, item 5b; finding DIN-3 of the audit of rules), against
//! the cases recorded on the Koha oracle by `tools/koha-parity/fines_worth_nothing.pl`.

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_domain::calendar::DatedEntry;
use jiff::ToSpan;
use jiff::civil::{Date, date};

use super::*;

const ORACLE: &str = include_str!("../data/koha-fines-worth-nothing-oracle.tsv");

/// Koha closes these fines with their old amount (DEV-0057).
const GOES_TO_NOTHING: [(&str, &str); 2] = [
    ("renewed, nothing left", "-"),
    (
        "renewed, paid",
        "OVERDUE RENEWED 0 0, PAYMENT - -400 0, OVERPAYMENT - -400 -400",
    ),
];

/// One library for every case: each has a patron and an Item of its own, and starts from the
/// same rule and no closed day.
struct Cases {
    library: Library,
    made: u32,
}

/// A loan due on Friday, 2026-11-20, and the moment of every step, some days after it.
struct Late<'a> {
    library: &'a Library,
    patron: PatronId,
    barcode: String,
    now: String,
}

impl Cases {
    fn new(dir: &tempfile::TempDir) -> Self {
        Self {
            library: library(dir),
            made: 0,
        }
    }

    /// With 1.00 a day and one day of grace, as recorded.
    fn late(&mut self, days: i64) -> Late<'_> {
        self.made += 1;
        let barcode = format!("{:04}", self.made);
        let library = &self.library;
        library.item(&barcode, ItemStatus::default());
        library.rules(&[
            ("maxissueqty", "5"),
            ("issuelength", "7"),
            ("fine", "1.00"),
            ("chargeperiod", "1"),
            ("firstremind", "1"),
            ("renewalsallowed", "5"),
            ("renewalperiod", "14"),
        ]);
        change_dates(library, |first, last| CalendarAction::RemoveDates {
            first,
            last,
        });
        let patron = library.another_patron(&format!("FICT{barcode}"), library.central);
        library
            .lend_to(patron, &barcode, "2026-11-13T10:00:00-03:00", false)
            .unwrap();
        let day = date(2026, 11, 20).checked_add(days.days()).unwrap();
        Late {
            library,
            patron,
            barcode,
            now: format!("{day}T10:00:00-03:00"),
        }
    }
}

/// Changes the calendar of both branches in the ten days after the due date.
fn change_dates(library: &Library, action: impl Fn(Date, Date) -> CalendarAction) {
    for branch in [library.central, library.annex] {
        let change = CalendarChange {
            branch,
            action: action(date(2026, 11, 21), date(2026, 11, 30)),
        };
        let command = WriteCommand::Circulation(CirculationCommand::ChangeCalendar(change));
        submit(&library.store, command).unwrap();
    }
}

impl Late<'_> {
    fn step(&self, what: &str, value: &str) {
        match what {
            "run" => {
                charge_overdues(self.library, &self.now);
            }
            "close" => self.close(value.parse().unwrap()),
            "week" => self
                .library
                .rules(&[("chargeperiod", "7"), ("firstremind", "0")]),
            "grace" => self.library.rules(&[("firstremind", value)]),
            "fine" => self.library.rules(&[("fine", value)]),
            "pay" => self.settle(PaymentKind::Payment, value),
            "writeoff" => self.settle(PaymentKind::Writeoff, value),
            "back" => {
                self.back();
            }
            "renew" => {
                self.renew();
            }
            other => panic!("no step {other}"),
        }
    }

    fn settle(&self, kind: PaymentKind, amount: &str) {
        let paid = CirculationCommand::Pay(PaymentRequest {
            patron: self.patron,
            kind,
            amount: Money(amount.replace('.', "").parse().unwrap()),
            lines: Vec::new(),
            desk: self.library.central,
            at: AT.parse().unwrap(),
            method: None,
            send: None,
            register: None,
            terminal: None,
        });
        submit(&self.library.store, WriteCommand::Circulation(paid)).unwrap();
    }

    fn back(&self) -> CheckedIn {
        self.library
            .give_back(&self.barcode, self.library.central, &self.now)
            .unwrap()
    }

    fn renew(&self) -> Renewed {
        self.library.renew(&self.barcode, &self.now, false).unwrap()
    }

    /// Records that the branches were closed on that many days after the due date.
    fn close(&self, days: i64) {
        change_dates(self.library, |first, _| CalendarAction::SetDates {
            first,
            last: first.checked_add((days - 1).days()).unwrap(),
            entry: DatedEntry::Closed,
            text: HolidayText {
                title: "Fechado".to_owned(),
                description: None,
            },
        });
    }

    /// The account as the recording writes it.
    fn account(&self) -> String {
        self.library.read(&format!(
            "SELECT coalesce(group_concat(coalesce(debit_type, credit_type) || ' '
                 || coalesce(status, '-') || ' ' || amount || ' ' || outstanding, ', '), '-')
             FROM (SELECT * FROM account_lines WHERE patron_id = {} ORDER BY id)",
            self.patron.0
        ))
    }
}

#[test]
fn a_fine_worth_less_or_nothing_later_on_ends_as_koha_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut cases = Cases::new(&dir);
    for case in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let [name, late, steps, koha] = case.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        let loan = cases.late(late.parse().unwrap());
        for step in steps.split(", ") {
            let (what, value) = step.split_once(' ').unwrap_or((step, ""));
            loan.step(what, value);
        }
        let ours = GOES_TO_NOTHING.iter().find(|(ours, _)| *ours == name);
        if let Some((_, lines)) = ours {
            assert_ne!(*lines, koha, "{name}: Koha keeps the old fine");
        }
        assert_eq!(
            loan.account(),
            ours.map_or(koha, |(_, lines)| lines),
            "{name}: {steps}"
        );
    }
    assert_eq!(cases.made, 16);
}

/// The desk hears of no fine when nothing is left of it, and of what goes back; of a fine
/// settled while it grew it hears how much is left to pay (account.md, item 9; finding DIN-12).
#[test]
fn the_return_and_the_renewal_say_what_is_left_of_the_fine() {
    let dir = tempfile::tempdir().unwrap();
    let mut cases = Cases::new(&dir);
    for (settled, owed) in [
        (None, 400),
        (Some(("pay", "4.00")), 0),
        (Some(("writeoff", "4.00")), 0),
        (Some(("pay", "1.50")), 250),
    ] {
        for renews in [false, true] {
            let loan = cases.late(4);
            loan.step("run", "");
            if let Some((how, amount)) = settled {
                loan.step(how, amount);
            }
            let told = if renews {
                let renewed = loan.renew();
                (renewed.fine, renewed.fine_owed)
            } else {
                let back = loan.back();
                (back.fine, back.fine_owed)
            };
            let expected = (Some(Money(400)), Money(owed));
            assert_eq!(told, expected, "{settled:?}, renews: {renews}");
        }
    }

    let loan = cases.late(4);
    loan.step("run", "");
    loan.step("pay", "4.00");
    loan.step("close", "3");
    let back = loan.back();
    assert_eq!((back.fine, back.overpaid), (None, Some(Money(400))));

    let loan = cases.late(4);
    loan.step("run", "");
    loan.step("close", "3");
    let renewed = loan.renew();
    assert_eq!((renewed.fine, renewed.overpaid), (None, None));
}
