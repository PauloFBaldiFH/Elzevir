// SPDX-License-Identifier: GPL-3.0-or-later
//! What closed days do to a waiting hold against Koha's own code, recorded by
//! `tools/koha-parity/hold_closed_days.pl` (docs/specs/circulation/holds.md, items 12a and
//! 18a), with each value of `ExcludeHolidaysFromMaxPickUpDelay` and
//! `ExpireReservesOnHolidays` saved in the institution row.

use jiff::civil::{Date, Weekday, date};

use super::*;
use crate::calendar::{Calendar, DatedEntry};
use crate::due_date::DaysMode;
use crate::hold::{expires_despite_closed_days, last_pickup_day};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-hold-closed-days-oracle.tsv");

/// The recorder's branch: closed on Sundays, on 24, 25 and 31 December and on 1 January.
fn branch() -> Calendar {
    [
        date(2026, 12, 24),
        date(2026, 12, 25),
        date(2026, 12, 31),
        date(2027, 1, 1),
    ]
    .into_iter()
    .fold(
        Calendar::always_open().closed_every(Weekday::Sunday),
        |calendar, day| calendar.on(day, DatedEntry::Closed),
    )
}

fn cases(kind: &str) -> Vec<Vec<&'static str>> {
    ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .collect()
}

/// Koha: `Koha::Hold::set_waiting`.
#[test]
fn the_last_day_to_pick_up_is_the_one_koha_gives() {
    let calendar = branch();
    let cases = cases("last");
    assert_eq!(cases.len(), 160);
    for fields in cases {
        let [_, skips, mode, since, days, last] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            pickup_skips_closed_days: Some(skips == "1"),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let open_days = policy
            .pickup_skips_closed_days()
            .value
            .then_some((DaysMode::from_koha(mode), &calendar));
        assert_eq!(
            last_pickup_day(since.parse().unwrap(), days.parse().unwrap(), open_days).to_string(),
            last,
            "{fields:?}"
        );
    }
}

/// Koha: `C4::Reserves::CancelExpiredReserves`.
#[test]
fn a_closed_day_defers_the_end_of_a_hold_as_in_koha() {
    let calendar = branch();
    let cases = cases("cancel");
    assert_eq!(cases.len(), 24);
    for fields in cases {
        let [_, on_closed, last, today, cancelled] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            expire_holds_on_closed_days: Some(on_closed == "1"),
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let (last, today): (Date, Date) = (last.parse().unwrap(), today.parse().unwrap());
        let ends = last < today
            && (policy.expire_holds_on_closed_days().value
                || expires_despite_closed_days(last, today, &calendar));
        assert_eq!(ends, cancelled == "1", "{fields:?}");
    }
}
