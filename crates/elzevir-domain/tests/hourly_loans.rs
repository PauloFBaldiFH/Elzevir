// SPDX-License-Identifier: GPL-3.0-or-later
//! Loans by the hour and the opening hours of the branch (docs/specs/circulation/due-date.md,
//! items 5 to 7a), against what Koha answered and by the value of our own.
#![expect(clippy::unwrap_used, reason = "a test helper fails the test on error")]

use elzevir_domain::calendar::{Calendar, DatedEntry};
use elzevir_domain::due_date::{
    ConsiderLibraryHours, DaysMode, DueDateContext, LengthUnit, LibraryHours, LoanRule,
    OpeningHours, calc_date_due,
};
use jiff::Zoned;
use jiff::civil::{date, time};

/// Koha's own answers, by `tools/koha-parity/hourly_loans.pl`.
const ORACLE: &str = include_str!("data/koha-hourly-loans-oracle.tsv");

/// Monday to Friday from 8 to 18, Saturday from 9 to 12, nothing on Sunday.
fn hours() -> LibraryHours {
    let on = |open, close| {
        Some(OpeningHours {
            open: Some(time(open, 0, 0, 0)),
            close: Some(time(close, 0, 0, 0)),
        })
    };
    let weekday = on(8, 18);
    LibraryHours([None, weekday, weekday, weekday, weekday, weekday, on(9, 12)])
}

/// Thursday, 4 March 2027, is closed.
fn calendar() -> Calendar {
    Calendar::always_open().on(date(2027, 3, 4), DatedEntry::Closed)
}

fn moment(text: &str) -> Zoned {
    let form = if text.len() > 16 {
        "%Y-%m-%d %H:%M:%S %Q"
    } else {
        "%Y-%m-%d %H:%M %Q"
    };
    Zoned::strptime(form, format!("{text} America/Sao_Paulo")).unwrap()
}

struct Loan<'a> {
    mode: DaysMode,
    consider: ConsiderLibraryHours,
    hours: &'a LibraryHours,
    calendar: &'a Calendar,
    renewal: bool,
}

impl Loan<'_> {
    fn due(&self, start: &str, length: u32) -> Zoned {
        let rule = LoanRule {
            issue_length: length,
            renewal_period: Some(length),
            unit: LengthUnit::Hours,
            days_mode: self.mode,
            hard_due_date: None,
        };
        let context = DueDateContext {
            rule: &rule,
            calendar: self.calendar,
            hours: self.hours,
            consider_hours: self.consider,
            return_before_expiry: false,
            patron_expiry: None,
        };
        calc_date_due(&moment(start), self.renewal, &context).unwrap()
    }
}

#[test]
fn a_loan_by_the_hour_is_due_when_koha_says() {
    let (with_hours, no_hours, calendar) = (hours(), LibraryHours::default(), calendar());
    let (mut checked, mut fractions) = (0, 0);
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let cells: Vec<&str> = line.split('\t').collect();
        let [act, mode, consider, branch, start, length, due] = cells.as_slice() else {
            panic!("{line}");
        };
        // The circulation rule of Elzevir takes whole hours (due-date.md, item 5).
        let Ok(length) = length.parse() else {
            fractions += 1;
            continue;
        };
        let loan = Loan {
            mode: match *mode {
                "Days" => DaysMode::Days,
                "Calendar" => DaysMode::Calendar,
                "Datedue" => DaysMode::Datedue,
                "Dayweek" => DaysMode::Dayweek,
                other => panic!("{other}"),
            },
            consider: ConsiderLibraryHours::from_koha(consider).unwrap(),
            hours: match *branch {
                "with hours" => &with_hours,
                "no hours" => &no_hours,
                other => panic!("{other}"),
            },
            calendar: &calendar,
            renewal: *act == "renewal",
        };
        assert_eq!(loan.due(start, length), moment(due), "{line}");
        checked += 1;
    }
    assert_eq!((checked, fractions), (138, 12));
}

#[test]
fn the_next_opening_takes_the_loan_to_when_the_library_opens() {
    let (hours, calendar) = (hours(), calendar());
    let loan = Loan {
        mode: DaysMode::Calendar,
        consider: ConsiderLibraryHours::NextOpening,
        hours: &hours,
        calendar: &calendar,
        renewal: false,
    };
    for (start, length, due) in [
        // Still open, up to the closing time itself.
        ("2027-03-01 09:00", 2, "2027-03-01 11:00"),
        ("2027-03-01 16:00", 2, "2027-03-01 18:00"),
        // Two days later, open: a long loan keeps its period.
        ("2027-03-01 09:00", 48, "2027-03-03 09:00"),
        // After closing, and before opening on the same day.
        ("2027-03-01 17:00", 2, "2027-03-02 08:00"),
        ("2027-03-01 19:00", 10, "2027-03-02 08:00"),
        // Over a closed day.
        ("2027-03-03 17:00", 2, "2027-03-05 08:00"),
        ("2027-03-03 09:00", 24, "2027-03-05 08:00"),
        // Friday evening to Saturday morning.
        ("2027-03-05 17:00", 2, "2027-03-06 09:00"),
    ] {
        assert_eq!(loan.due(start, length), moment(due), "{start} + {length}");
    }
}

#[test]
fn a_day_without_hours_counts_as_open_for_the_next_opening() {
    let (hours, no_hours) = (hours(), LibraryHours::default());
    let sunday_closed = Calendar::always_open().on(date(2027, 3, 7), DatedEntry::Closed);
    let loan = |hours, calendar| Loan {
        mode: DaysMode::Calendar,
        consider: ConsiderLibraryHours::NextOpening,
        hours,
        calendar,
        renewal: false,
    };
    let open = Calendar::always_open();
    // Nothing says when Sunday opens: from Saturday it goes to 10 o'clock of that day, the
    // hour of Koha for a loan moved off a closed day.
    assert_eq!(
        loan(&hours, &open).due("2027-03-06 11:00", 2),
        moment("2027-03-07 10:00")
    );
    assert_eq!(
        loan(&hours, &sunday_closed).due("2027-03-06 11:00", 2),
        moment("2027-03-08 08:00")
    );
    assert_eq!(
        loan(&no_hours, &open).due("2027-03-01 21:00", 2),
        moment("2027-03-01 23:00")
    );
    assert_eq!(
        loan(&no_hours, &sunday_closed).due("2027-03-06 23:00", 2),
        moment("2027-03-08 10:00")
    );
}
