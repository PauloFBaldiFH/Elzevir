// SPDX-License-Identifier: GPL-3.0-or-later
//! `ReturnBeforeExpiry` at both values against Koha's own `CalcDateDue`, recorded by
//! `tools/koha-parity/return_before_expiry.pl` (docs/specs/operations/policy-choices.md,
//! item 22): the choice saved in the institution row gives, through the single
//! resolution, the due date Koha gives with the preference at the same value.

use crate::calendar::Calendar;
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use super::*;
use crate::calendar::DatedEntry;
use crate::due_date::{DaysMode, LengthUnit, LibraryHours, LoanRule, calc_date_due};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-return-before-expiry-oracle.tsv");

/// The fictional branch of the script: closed on weekends and on 2027-03-12.
fn calendar() -> Calendar {
    Calendar::always_open()
        .closed_every(Weekday::Saturday)
        .closed_every(Weekday::Sunday)
        .on(jiff::civil::date(2027, 3, 12), DatedEntry::Closed)
}

fn mode(name: &str) -> DaysMode {
    match name {
        "Calendar" => DaysMode::Calendar,
        "Datedue" => DaysMode::Datedue,
        "Days" => DaysMode::Days,
        other => panic!("unknown days mode {other}"),
    }
}

#[test]
fn the_saved_choice_gives_the_due_date_koha_gives_at_the_same_value() {
    // The zone Koha read the start times in, which the script names first.
    let zone = ORACLE
        .lines()
        .find_map(|line| line.strip_prefix("tz\t"))
        .map(|name| TimeZone::get(name).unwrap())
        .unwrap();
    let calendar = calendar();
    let mut cases = 0;
    let mut stopped = 0;
    let mut unreachable = 0;
    for line in ORACLE
        .lines()
        .filter(|line| !line.starts_with('#') && !line.starts_with("tz\t"))
    {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            case,
            days_mode,
            renewal,
            preference,
            start,
            expiry,
            koha_due,
        ] = fields[..]
        else {
            panic!("unexpected line {line}");
        };
        let rule = LoanRule {
            issue_length: 14,
            renewal_period: Some(7),
            unit: LengthUnit::Days,
            days_mode: mode(days_mode),
            hard_due_date: None,
        };
        let start = jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", start)
            .unwrap()
            .to_zoned(zone.clone())
            .unwrap();
        let expiry: Option<Date> = (expiry != "NULL").then(|| expiry.parse().unwrap());
        if expiry.is_none() && preference == "1" {
            // Koha reads an empty enrolment end as now (`dt_from_string(undef)`), so the
            // due date stops at 23:59 of the day the script ran, seconds kept. No Elzevir
            // patron lacks an enrolment end (`patrons.expires` is required, and the switch
            // derives an empty one from the category), so the input cannot reach the
            // Elzevir (policy-choices.md, edge cases).
            assert!(koha_due.starts_with("2026-12-21T23:59:"), "{line}");
            unreachable += 1;
            continue;
        }
        let row = CirculationRow {
            return_before_expiry: Some(preference == "1"),
            row_version: 2,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let due = calc_date_due(
            &start,
            renewal == "1",
            &policy.due_date(&rule, (&calendar, &LibraryHours::default()), expiry),
        )
        .unwrap();
        let koha: Zoned = Timestamp::strptime("%Y-%m-%dT%H:%M:%S%z", koha_due)
            .unwrap()
            .to_zoned(zone.clone());
        assert_eq!(
            due.timestamp(),
            koha.timestamp(),
            "{case}, {days_mode}, renewal {renewal}, ReturnBeforeExpiry {preference}"
        );
        cases += 1;
        stopped += usize::from(preference == "1" && expiry.is_some_and(|e| due.date() <= e));
    }
    // 7 cases, 3 days modes, checkout and renewal, both values; 6 lines of them read an
    // absent enrolment end as now.
    assert_eq!((cases, unreachable), (78, 6));
    assert!(stopped > 0, "no case stopped at the enrolment end");
}
