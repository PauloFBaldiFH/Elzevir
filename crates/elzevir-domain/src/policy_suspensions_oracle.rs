// SPDX-License-Identifier: GPL-3.0-or-later
//! The suspension choices of the group "Closed days" against Koha's own code, recorded by
//! `tools/koha-parity/suspensions_closed_days.pl` (docs/specs/circulation/suspension.md,
//! item 13): each value of `finesCalendar`, `SuspensionsCalendar` and
//! `CumulativeRestrictionPeriods`, saved in the institution row as the switch from Koha
//! reads it, gives through the single resolution the day Koha's suspension ends
//! (`_calculate_new_debar_dt`), for a patron not suspended and one suspended until a
//! closed day, around closed days, a loan due on a closed day, two closed days in a row,
//! the grace and the turn of the year.

use elzevir_data::RuleKind;
use jiff::civil::Date;

use super::*;
use crate::calendar::Calendar;
use crate::calendar::DatedEntry;
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::suspension::{LateReturn, late_suspension};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-suspensions-closed-days-oracle.tsv");

/// The fictional branch of the recording: closed every Sunday, on 24, 25 and
/// 31 December 2026 and on 1 January 2027.
fn calendar() -> Calendar {
    let mut calendar = Calendar::always_open().closed_every(jiff::civil::Weekday::Sunday);
    for date in [
        jiff::civil::date(2026, 12, 24),
        jiff::civil::date(2026, 12, 25),
        jiff::civil::date(2026, 12, 31),
        jiff::civil::date(2027, 1, 1),
    ] {
        calendar = calendar.on(date, DatedEntry::Closed);
    }
    calendar
}

fn at(day: &str, hour: i8, minute: i8) -> jiff::Zoned {
    day.parse::<Date>()
        .unwrap()
        .at(hour, minute, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

fn rule(kind: RuleKind, value: &str) -> CirculationRule {
    CirculationRule {
        kind,
        scope: RuleScopeKey::default(),
        value: value.to_owned(),
    }
}

/// Koha: `C4::Circulation::_calculate_new_debar_dt`.
#[test]
fn the_closed_days_choices_end_suspensions_as_koha_ends_them() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    // Two values of each of the three preferences, two patrons, eight loans.
    assert_eq!(lines.len(), 128);
    let calendar = calendar();
    // Two days of suspension for each day late, one day of grace.
    let rules = [
        rule(RuleKind::Finedays, "2"),
        rule(RuleKind::Firstremind, "1"),
        rule(RuleKind::Lengthunit, "days"),
        rule(RuleKind::SuspensionChargeperiod, "1"),
    ];
    for fields in lines {
        let [
            fines_calendar,
            suspensions_calendar,
            cumulative,
            suspended_until,
            due,
            returned,
            until,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            fines_calendar: Some(FinesCalendar::from_koha(fines_calendar).unwrap()),
            suspensions_calendar: Some(
                SuspensionsCalendar::from_koha(suspensions_calendar).unwrap(),
            ),
            cumulative_restriction_periods: Some(cumulative == "1"),
            ..CirculationRow::EMPTY
        };
        let settings = CirculationPolicy::resolve(&CirculationFile::default(), &row).suspension();
        let (due, returned) = (at(due, 23, 59), at(returned, 12, 0));
        let made = late_suspension(
            &LateReturn {
                rules: &rules,
                at: RuleScopeKey::default(),
                due: &due,
                returned: &returned,
                late_until: &returned,
                calendar: &calendar,
                suspended_until: suspended_until.parse::<Date>().ok(),
            },
            &settings,
        );
        let ends = made
            .unwrap()
            .map_or_else(|| "-".to_owned(), |made| made.until.to_string());
        assert_eq!(ends, until, "{fields:?}");
    }
}
