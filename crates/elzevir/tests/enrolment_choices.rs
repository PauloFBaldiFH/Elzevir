// SPDX-License-Identifier: GPL-3.0-or-later
//! The choices of the group "Enrolment" against the cases recorded on Koha: the warning
//! that an enrolment is about to end (docs/specs/circulation/expiry-notices.md, items 11 to
//! 14; recorder: `tools/koha-parity/enrolment_departure.pl`) and the length of the card
//! numbers (docs/specs/circulation/patrons.md, items 52 to 56; recorder:
//! `tools/koha-parity/card_number_length.pl`) and the age limit of a registration (items 62
//! to 66; recorder: `tools/koha-parity/patron_age.pl`).

use elzevir_app::koha_prefs::koha_card_length;
use elzevir_domain::patron::{
    AgeLimit, CardLength, age_on, enrolment_ends_soon, is_expired, terminal_tells_enrolment_end,
};
use jiff::ToSpan as _;
use jiff::civil::{Date, date};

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
    for ends in [today, date(2099, 12, 31), Date::MAX] {
        assert!(enrolment_ends_soon(ends, today, u32::MAX));
        assert!(terminal_tells_enrolment_end(ends, today, u32::MAX));
    }
    assert!(!enrolment_ends_soon(date(2026, 12, 21), today, u32::MAX));
}

/// Item 56: each form of `CardnumberLength` gives the lengths Koha takes, once brought as
/// the two choices.
#[test]
fn every_recorded_card_length_gives_the_same_range() {
    let mut cases = 0;
    for line in include_str!("data/koha-card-length-oracle.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let [preference, shortest, longest] = line
            .split('\t')
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| panic!("{line}"));
        let (from, to) = koha_card_length(preference.trim_matches('|'));
        let length = CardLength::new(from, to);
        assert_eq!(
            length.range(),
            (shortest.parse().unwrap(), longest.parse().unwrap()),
            "{line}"
        );
        cases += 1;
    }
    assert_eq!(cases, 21);
}

/// Item 55: the zeros take a number the system gives to the shortest length, no further.
#[test]
fn a_number_the_system_gives_is_filled() {
    for ((from, to), number, given) in [
        ((0, 0), "7", "7"),
        ((8, 8), "7", "00000007"),
        ((4, 8), "12345", "12345"),
        ((0, 3), "12345", "12345"),
    ] {
        assert_eq!(CardLength::new(from, to).filled(number), given);
    }
}

/// patrons.md, item 63: the age on every recorded day is Koha's, and so are the limits that
/// refuse it.
#[test]
fn every_recorded_age_is_refused_by_the_same_limits() {
    let mut cases = 0;
    for line in include_str!("data/koha-patron-age-oracle.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let [born, day, age, refusing] = line
            .split('\t')
            .collect::<Vec<_>>()
            .try_into()
            .unwrap_or_else(|_| panic!("{line}"));
        let (born, day): (Date, Date) = (born.parse().unwrap(), day.parse().unwrap());
        assert_eq!(age_on(born, day).to_string(), age, "{line}");
        let refused: Vec<String> = [0, 12, 17, 18]
            .into_iter()
            .filter(|years| AgeLimit::new(*years).refuses(born, day))
            .map(|years| years.to_string())
            .collect();
        assert_eq!(refused.join(","), refusing, "{line}");
        cases += 1;
    }
    assert_eq!(cases, 15);
}
