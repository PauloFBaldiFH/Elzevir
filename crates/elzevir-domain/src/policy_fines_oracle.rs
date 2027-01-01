// SPDX-License-Identifier: GPL-3.0-or-later
//! The fine choices of the group "Closed days" against Koha's own code, recorded by
//! `tools/koha-parity/fines_closed_days.pl` (docs/specs/circulation/fines.md, items 12 and 13):
//! each value of `finesCalendar`, `FinesIncludeGracePeriod` and `ChargeFinesOnClosedDays`,
//! saved in the institution row as the switch from Koha reads it, gives through the
//! single resolution Koha's fine (`CalcFine`) and Koha's answer to whether the daily run
//! charges on the day it runs (`fines.pl`), around closed days, a fine due on a closed
//! day, two closed days in a row, the grace and the turn of the year.

use jiff::civil::Date;

use super::*;
use crate::calendar::Calendar;
use crate::calendar::DatedEntry;
use crate::due_date::LengthUnit;
use crate::fine::{FineContext, FineRule, calc_fine};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-fines-closed-days-oracle.tsv");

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

/// Koha: `C4::Overdues::CalcFine`, `misc/cronjobs/fines.pl`.
#[test]
fn the_closed_days_choices_count_fines_as_koha_counts_them() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    // Two values of each of the three preferences, eight loans.
    assert_eq!(lines.len(), 64);
    let calendar = calendar();
    // 1.00 a day, two days of grace, charged at the end of each day.
    let rule = FineRule {
        unit: LengthUnit::Days,
        grace: 2,
        charge_period: 1,
        charge_at_start: false,
        fine: Some(Money(100)),
        cap: None,
        cap_to_replacement_price: false,
        recall_fine: None,
    };
    for fields in lines {
        let [
            fines_calendar,
            grace,
            closed_days,
            due,
            end,
            amount,
            units_minus_grace,
            charges,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            fines_calendar: Some(FinesCalendar::from_koha(fines_calendar).unwrap()),
            fines_include_grace_period: Some(grace == "1"),
            charge_fines_on_closed_days: Some(closed_days == "1"),
            ..CirculationRow::EMPTY
        };
        let settings = CirculationPolicy::resolve(&CirculationFile::default(), &row).fine();
        let end = at(end, 12, 0);
        let fine = calc_fine(
            &at(due, 23, 59),
            &end,
            &FineContext {
                rule: &rule,
                calendar: &calendar,
                fines_calendar: settings.calendar,
                include_grace: settings.include_grace,
                replacement_price: None,
                default_replacement_cost: None,
                overdue_recall: false,
            },
        );
        let in_reais = format!("{}.{:02}", fine.amount.0 / 100, fine.amount.0 % 100);
        assert_eq!(in_reais, amount, "{fields:?}");
        assert_eq!(
            fine.units_minus_grace.to_string(),
            units_minus_grace,
            "{fields:?}"
        );
        let daily = settings.daily_run_charges(calendar.is_closed(end.date()));
        assert_eq!(if daily { "1" } else { "0" }, charges, "{fields:?}");
    }
}
