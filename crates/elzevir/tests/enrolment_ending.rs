// SPDX-License-Identifier: GPL-3.0-or-later
//! The warning that an enrolment is about to end, against the cases recorded on Koha
//! (docs/specs/circulation/expiry-notices.md, items 11 to 14; recorder:
//! `tools/koha-parity/enrolment_departure.pl`).

use elzevir_domain::patron::{enrolment_ends_soon, is_expired, terminal_tells_enrolment_end};
use jiff::ToSpan as _;
use jiff::civil::date;

#[test]
fn every_recorded_day_agrees_on_the_desk_and_on_the_terminal() {
    let today = date(2026, 12, 22);
    let mut cases = 0;
    for line in include_str!("data/koha-enrolment-departure-oracle.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let [days, left, desk, message] = line
            .split('\t')
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| panic!("{line}"));
        // An empty preference reads as 0.
        let days: u32 = if days.is_empty() {
            0
        } else {
            days.parse().unwrap()
        };
        let ends = today + left.parse::<i64>().unwrap().days();
        let expired = is_expired(ends, today);
        assert_eq!(
            message.contains("has expired as of DATE"),
            expired,
            "{line}"
        );
        assert_eq!(
            message.contains("Your card will expire on DATE"),
            terminal_tells_enrolment_end(ends, today, days),
            "{line}"
        );
        // Koha's screens ask only of an enrolment that has not ended.
        if !expired {
            assert_eq!(
                desk == "yes",
                enrolment_ends_soon(ends, today, days),
                "{line}"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 28);
}

#[test]
fn a_number_past_the_calendar_warns_of_every_enrolment_not_ended() {
    let today = date(2026, 12, 22);
    for ends in [today, date(2099, 12, 31), jiff::civil::Date::MAX] {
        assert!(enrolment_ends_soon(ends, today, u32::MAX));
        assert!(terminal_tells_enrolment_end(ends, today, u32::MAX));
    }
    assert!(!enrolment_ends_soon(date(2026, 12, 21), today, u32::MAX));
}
