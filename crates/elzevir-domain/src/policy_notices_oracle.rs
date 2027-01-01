// SPDX-License-Identifier: GPL-3.0-or-later
//! The notice choice of the group "Closed days" against Koha's own code, recorded by
//! `tools/koha-parity/notices_closed_days.pl` (docs/specs/circulation/notices.md, item
//! 9): each value of `OverdueNoticeCalendar`, saved in the institution row as the switch
//! from Koha reads it, gives through the single resolution Koha's answer to whether the
//! notices run skips the branch on the day it runs and the days a loan is late
//! (`overdue_notices.pl`), around closed days, a loan due on a closed day, two closed days
//! in a row, a run on a closed day and the turn of the year.

use jiff::civil::Date;

use super::*;
use crate::calendar::Calendar;
use crate::calendar::DatedEntry;
use crate::notice::{days_overdue, sends_on};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-notices-closed-days-oracle.tsv");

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

/// Koha: `misc/cronjobs/overdue_notices.pl`.
#[test]
fn the_notice_calendar_counts_and_skips_as_koha_does() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    // Two values of the preference, eight loans.
    assert_eq!(lines.len(), 16);
    let calendar = calendar();
    for fields in lines {
        let [notice_calendar, due, run, sends, days_late] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            overdue_notice_calendar: Some(notice_calendar == "1"),
            ..CirculationRow::EMPTY
        };
        let settings = CirculationPolicy::resolve(&CirculationFile::default(), &row).notice();
        let (due, run) = (due.parse::<Date>().unwrap(), run.parse::<Date>().unwrap());
        assert_eq!(
            sends_on(run, &calendar, settings),
            sends == "1",
            "{fields:?}"
        );
        assert_eq!(
            days_overdue(due, run, &calendar, settings).map(|days| days.to_string()),
            Some(days_late.to_owned()),
            "{fields:?}"
        );
    }
}
