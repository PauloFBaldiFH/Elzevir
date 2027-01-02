// SPDX-License-Identifier: GPL-3.0-or-later
//! A library where the clock changes twice a year lends, charges and tells as one where it never
//! does (docs/specs/circulation/due-date.md, item 14; code quality audit, finding C3).
//!
//! The same days are lived in each zone around a day on which its clock changes, and what the
//! patron is told is compared with a zone whose clock stays.

use elzevir_domain::due_notice::{AdvanceNotice, DueNotice, DueNotices};
use elzevir_domain::notice::{NoticeLevel, OverdueLevel, Transports};
use jiff::ToSpan as _;
use jiff::civil::{Date, Time, time};
use jiff::tz::TimeZone;

use super::*;

/// The clock of this zone does not change.
const STEADY: &str = "America/Sao_Paulo";

/// A zone and a day on which its clock changes, forward (`true`) or back. In Santiago and in
/// Havana it changes at midnight, so that in spring the day has no 00:00.
const CHANGES: [(&str, (i16, i8, i8), bool); 6] = [
    ("America/New_York", (2026, 11, 1), false),
    ("America/New_York", (2027, 3, 14), true),
    ("America/Havana", (2026, 11, 1), false),
    ("America/Havana", (2027, 3, 14), true),
    ("America/Santiago", (2026, 9, 6), true),
    ("Europe/Lisbon", (2026, 10, 25), false),
];

/// A library in the zone, and the day its clock changes.
struct Around {
    library: Library,
    zone: TimeZone,
    turn: Date,
}

impl Around {
    fn new(dir: &tempfile::TempDir, zone: &str, turn: Date, rules: &[(&str, &str)]) -> Self {
        let library = library(dir);
        for barcode in ["0001", "0002", "0003"] {
            library.item(barcode, ItemStatus::default());
        }
        library.rules(&[("maxissueqty", "9"), ("renewalsallowed", "9")]);
        library.rules(rules);
        // Some of the days are after the end of the enrolments of this library.
        rusqlite::Connection::open(dir.path().join("elzevir.db"))
            .unwrap()
            .execute("UPDATE patrons SET expires = '2030-12-31'", [])
            .unwrap();
        Self {
            library,
            zone: TimeZone::get(zone).unwrap(),
            turn,
        }
    }

    /// `days` after the clock changes, at this time of the day.
    fn at(&self, days: i32, time: Time) -> Zoned {
        let day = self.turn.checked_add(days.days()).unwrap();
        day.to_datetime(time).to_zoned(self.zone.clone()).unwrap()
    }

    /// How many days after the clock changes, and when in that day.
    fn told(&self, moment: &Zoned) -> String {
        format!("{} {}", self.days(moment.date()), moment.time())
    }

    fn days(&self, day: Date) -> i32 {
        self.turn.until(day).unwrap().get_days()
    }

    fn run(&self, command: CirculationCommand) -> CirculationOutput {
        match submit(&self.library.store, WriteCommand::Circulation(command)) {
            Ok(WriteOutput::Circulation(done)) => done,
            other => panic!("{other:?}"),
        }
    }

    fn lend(&self, barcode: &str, at: Zoned) -> Zoned {
        let done = self.run(CirculationCommand::Checkout(CheckoutRequest {
            patron: self.library.patron,
            barcode: barcode.to_owned(),
            desk: self.library.annex,
            on_site: false,
            // What the first loan costs is a debt the desk is asked about.
            confirmed: true,
            exception: None,
            keep_loan_period: false,
            later_in_list: false,
            chosen_due: None,
            automatic_renewal: false,
            at,
        }));
        let CirculationOutput::CheckedOut(done) = done else {
            panic!("{done:?}");
        };
        done.due
    }

    fn give_back(&self, barcode: &str, at: Zoned) -> CheckedIn {
        let done = self.run(CirculationCommand::Checkin(CheckinRequest {
            barcode: barcode.to_owned(),
            desk: self.library.annex,
            at,
            returned: None,
            at_desk: false,
            parts_checked: false,
            fill_hold: false,
            branch_desk: None,
        }));
        let CirculationOutput::CheckedIn(done) = done else {
            panic!("{done:?}");
        };
        done
    }

    /// The notices the patron and the category ask for: two days before, on the day, and two
    /// days late.
    fn ask_for_notices(&self) {
        let category = PatronCategoryId(self.library.read("SELECT category_id FROM patrons"));
        let notices = DueNotices {
            advance: Some(AdvanceNotice::email(2, false)),
            due: Some(DueNotice::email(false)),
            ..DueNotices::default()
        };
        submit(
            &self.library.store,
            WriteCommand::Patrons(PatronCommand::SetDueNotices {
                patron: self.library.patron,
                notices,
                read: None,
            }),
        )
        .unwrap();
        self.run(CirculationCommand::SetOverdueNoticeRule(
            elzevir_app::circulation_rules::OverdueNoticeRule {
                branch: None,
                category,
                levels: vec![OverdueLevel {
                    level: NoticeLevel::First,
                    delay: 2,
                    transports: Transports {
                        email: true,
                        print: false,
                    },
                    restrict: false,
                }],
                read: None,
            },
        ));
    }

    /// What the runs of one day leave: the notices written so far, by kind, and the fines.
    fn night(&self, days: i32) -> String {
        // Right after midnight, and again late in the evening: each day is told once.
        for time in [time(0, 5, 0, 0), time(23, 55, 0, 0)] {
            let at = self.at(days, time);
            self.run(CirculationCommand::ChargeOverdues { at: at.clone() });
            self.run(CirculationCommand::QueueDueNotices { at: at.clone() });
            self.run(CirculationCommand::QueueOverdueNotices { at });
        }
        let notices: String = self.library.read(
            "SELECT coalesce(group_concat(one, ' '), '-') FROM (
                 SELECT n.kind || ':' || i.barcode AS one FROM notices n
                 JOIN notice_items x ON x.notice_id = n.id JOIN items i ON i.id = x.item_id
                 ORDER BY n.id, i.barcode)",
        );
        let fines: String = self.library.read(
            "SELECT coalesce(group_concat(amount, ' '), '-')
             FROM (SELECT amount FROM account_lines ORDER BY id)",
        );
        format!("{days}: {notices}; {fines}")
    }
}

/// Three loans in days, due the day before the clock changes, the day it does and the day after:
/// what the patron hears of them, a day at a time.
fn days_around(zone: &str, turn: Date) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let rules = [
        ("issuelength", "10"),
        ("renewalperiod", "5"),
        ("fine", "1.00"),
        ("chargeperiod", "1"),
        ("finedays", "1"),
    ];
    let around = Around::new(&dir, zone, turn, &rules);
    around.ask_for_notices();
    let mut told = Vec::new();
    for (days, barcode) in [(-11, "0001"), (-10, "0002"), (-9, "0003")] {
        let due = around.lend(barcode, around.at(days, time(10, 0, 0, 0)));
        told.push(format!("{barcode} due {}", around.told(&due)));
    }
    told.extend((-3..=2).map(|days| around.night(days)));
    let back = around.give_back("0002", around.at(2, time(9, 0, 0, 0)));
    let until = back.suspended_until().unwrap().unwrap();
    told.push(format!("0002 suspends until {}", around.days(until)));
    told.push(around.night(3));
    told
}

#[test]
fn the_days_around_a_change_of_the_clock_are_as_any_other() {
    let expected = [
        "0001 due -1 23:59:00",
        "0002 due 0 23:59:00",
        "0003 due 1 23:59:00",
    ];
    for (zone, (year, month, day), _) in CHANGES {
        let turn = date(year, month, day);
        let steady = days_around(STEADY, turn);
        assert_eq!(steady.get(..3).unwrap(), expected);
        assert_eq!(days_around(zone, turn), steady, "{zone}, {turn}");
    }
}

/// What a loan of three hours made before the clock changes lasts and costs, in time gone by, and
/// what it owes when it comes back late.
#[test]
fn a_loan_by_the_hour_lasts_its_hours_while_the_clock_changes() {
    for (zone, (year, month, day), _) in CHANGES {
        let dir = tempfile::tempdir().unwrap();
        let rules = [
            ("lengthunit", "hours"),
            ("issuelength", "3"),
            ("rental_fee_hourly", "0.10"),
            ("fine", "1.00"),
            ("chargeperiod", "1"),
        ];
        let around = Around::new(&dir, zone, date(year, month, day), &rules);
        // The fine of a night goes by the clock, as in Koha: from 23:45 to 04:00, four hours.
        let night = around.lend("0002", around.at(-1, time(20, 45, 0, 0)));
        assert_eq!(around.told(&night), "-1 23:45:00", "{zone}");
        let lent = around.at(-1, time(23, 30, 0, 0));
        let due = around.lend("0001", lent.clone());
        assert_eq!(hours(&lent, &due), "PT3H", "{zone}: {lent} to {due}");
        around.give_back("0002", around.at(0, time(4, 0, 0, 0)));
        around.give_back("0001", around.at(0, time(12, 0, 0, 0)));
        let charged = |barcode: &str, debit: &str| -> i64 {
            around.library.read(&format!(
                "SELECT l.amount FROM account_lines l JOIN items i ON i.id = l.item_id
                 WHERE i.barcode = '{barcode}' AND l.debit_type = '{debit}'"
            ))
        };
        assert_eq!(charged("0001", "RENT_DAILY"), 30, "{zone}");
        assert_eq!(charged("0002", "OVERDUE"), 400, "{zone}");
    }
}

/// The time between two moments, whatever the clock said.
fn hours(from: &Zoned, to: &Zoned) -> String {
    from.timestamp()
        .until((jiff::Unit::Hour, to.timestamp()))
        .unwrap()
        .to_string()
}
