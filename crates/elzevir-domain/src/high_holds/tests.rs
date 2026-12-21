// SPDX-License-Identifier: GPL-3.0-or-later
use jiff::civil::{Weekday, date};

use super::*;
use crate::checkout::perl_whole;

/// Thursday 12 November 2026, 10:30.
fn issued() -> Zoned {
    date(2026, 11, 12)
        .at(10, 30, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

/// The loan's own due date: 14 days, at 23:59.
fn due() -> Zoned {
    date(2026, 11, 26)
        .at(23, 59, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

fn weekends_closed() -> Calendar {
    Calendar::always_open()
        .closed_every(Weekday::Saturday)
        .closed_every(Weekday::Sunday)
}

const SHELF: RecordItem = RecordItem {
    damaged: 0,
    lost: 0,
    withdrawn: 0,
    not_for_loan: 0,
    holdable: true,
};

fn on(control: HighHoldsControl, threshold: u32, duration: u32) -> HighHoldsSettings {
    HighHoldsSettings {
        enabled: true,
        control: Some(control),
        threshold,
        duration,
        ignored: IgnoredStatuses::NONE,
    }
}

fn shortened(
    other_holds: usize,
    items: &[RecordItem],
    rule: Option<&str>,
    settings: &HighHoldsSettings,
) -> Option<HighHolds> {
    let calendar = weekends_closed();
    let issued = issued();
    let due = due();
    high_holds(
        &HighHoldsFacts {
            other_holds,
            items,
            rule,
            issued_at: &issued,
            due: &due,
            days_mode: DaysMode::Days,
            calendar: &calendar,
        },
        settings,
    )
    .unwrap()
}

fn day(shorter: Option<HighHolds>) -> Option<String> {
    shorter.map(|shorter| shorter.due.strftime("%F %H:%M").to_string())
}

#[test]
fn off_or_without_other_holds_nothing_is_shortened() {
    assert_eq!(
        shortened(5, &[SHELF], None, &HighHoldsSettings::default()),
        None
    );
    assert_eq!(
        shortened(0, &[SHELF], None, &on(HighHoldsControl::Static, 0, 7)),
        None
    );
}

#[test]
fn static_shortens_above_the_threshold_at_the_due_time() {
    let settings = on(HighHoldsControl::Static, 2, 7);
    assert_eq!(shortened(2, &[SHELF], None, &settings), None);
    let shorter = shortened(3, &[SHELF], None, &settings).unwrap();
    assert_eq!((shorter.holds, shorter.duration), (3, 7));
    assert_eq!(
        day(Some(shorter)).as_deref(),
        Some("2026-11-19 23:59"),
        "the shorter loan keeps the hour of the loan's own due date"
    );
}

#[test]
fn dynamic_adds_the_holdable_items_not_ignored() {
    let lost = RecordItem { lost: 1, ..SHELF };
    let ordered = RecordItem {
        not_for_loan: -1,
        ..SHELF
    };
    let unholdable = RecordItem {
        holdable: false,
        ..SHELF
    };
    let items = [SHELF, lost, ordered, unholdable];
    let mut settings = on(HighHoldsControl::Dynamic, 1, 7);
    // Three holdable Items plus one: four holds wait without shortening, five shorten.
    assert_eq!(shortened(4, &items, None, &settings), None);
    assert!(shortened(5, &items, None, &settings).is_some());
    // Ignoring lost and not for loan (a negative value is set, as in Perl) leaves one.
    settings.ignored = [IgnoredStatus::Lost, IgnoredStatus::NotForLoan]
        .into_iter()
        .collect();
    assert_eq!(shortened(2, &items, None, &settings), None);
    assert!(shortened(3, &items, None, &settings).is_some());
}

/// Koha's text of the statuses reads as a set, in Koha's order, an unknown name left out.
#[test]
fn ignored_statuses_read_kohas_names() {
    let set = IgnoredStatuses::from_koha("notforloan,itemlost,shelved,itemlost");
    assert_eq!(
        set.iter().map(IgnoredStatus::koha_name).collect::<Vec<_>>(),
        ["itemlost", "notforloan"]
    );
    assert!(!set.contains(IgnoredStatus::Damaged));
    assert_eq!(IgnoredStatuses::from_koha(""), IgnoredStatuses::NONE);
}

#[test]
fn the_rule_wins_over_the_preference_unless_empty() {
    let settings = on(HighHoldsControl::Static, 0, 7);
    assert_eq!(
        day(shortened(1, &[SHELF], Some("3"), &settings)).as_deref(),
        Some("2026-11-15 23:59")
    );
    assert_eq!(
        day(shortened(1, &[SHELF], Some(""), &settings)).as_deref(),
        Some("2026-11-19 23:59")
    );
    // A rule of 0 shortens the loan to today.
    assert_eq!(
        day(shortened(1, &[SHELF], Some("0"), &settings)).as_deref(),
        Some("2026-11-12 23:59")
    );
}

#[test]
fn a_shorter_loan_that_is_not_shorter_changes_nothing() {
    let settings = on(HighHoldsControl::Static, 0, 14);
    assert_eq!(shortened(1, &[SHELF], None, &settings), None);
    let settings = on(HighHoldsControl::Static, 0, 30);
    assert_eq!(shortened(1, &[SHELF], None, &settings), None);
}

/// The loan's own due date keeps the seconds of the checkout and the shorter one has none,
/// so a shorter loan as long as the loan still counts as shorter, as in Koha.
#[test]
fn the_same_length_counts_as_shorter_when_the_checkout_had_seconds() {
    let calendar = weekends_closed();
    let issued = date(2026, 11, 12)
        .at(10, 30, 15, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let due = date(2026, 11, 26)
        .at(23, 59, 15, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let shorter = high_holds(
        &HighHoldsFacts {
            other_holds: 1,
            items: &[SHELF],
            rule: None,
            issued_at: &issued,
            due: &due,
            days_mode: DaysMode::Days,
            calendar: &calendar,
        },
        &on(HighHoldsControl::Static, 0, 14),
    )
    .unwrap();
    assert_eq!(day(shorter).as_deref(), Some("2026-11-26 23:59"));
}

/// The recording of `tools/koha-parity/high_holds.pl`.
const ORACLE: &str = include_str!("koha-high-holds-oracle.tsv");

/// The preferences of a recorded case, as Koha reads them.
fn recorded_settings([enabled, control, value, duration, ignored]: [&str; 5]) -> HighHoldsSettings {
    HighHoldsSettings {
        enabled: enabled == "1",
        control: HighHoldsControl::from_koha(control),
        threshold: perl_whole(value),
        duration: perl_whole(duration),
        ignored: IgnoredStatuses::from_koha(ignored),
    }
}

/// Koha: `C4::Circulation::checkHighHolds`. Every case of the recording, for a record with
/// one Item on the shelf, one lost, one ordered and one damaged, comes to Koha's answer.
#[test]
fn the_loan_is_shortened_as_koha_shortens_it() {
    let cases: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(cases.len(), 18);
    let items = [
        SHELF,
        RecordItem { lost: 1, ..SHELF },
        RecordItem {
            not_for_loan: -1,
            ..SHELF
        },
        RecordItem {
            damaged: 1,
            ..SHELF
        },
    ];
    let calendar = Calendar::always_open();
    // Koha's checkout has the seconds of the moment it runs; the recording ran at some.
    let issued = date(2026, 11, 12)
        .at(10, 30, 15, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    for fields in cases {
        let [
            enabled,
            control,
            value,
            duration,
            ignored,
            rule,
            others,
            own_days,
            own_time,
            exceeded,
            _outstanding,
            koha_duration,
            days,
            time,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        let settings = recorded_settings([enabled, control, value, duration, ignored]);
        assert_eq!((own_days, own_time), ("14", "23:59"), "{fields:?}");
        let due = date(2026, 11, 26)
            .at(23, 59, 15, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap();
        let rule = match rule {
            "none" => None,
            "empty" => Some(""),
            value => Some(value),
        };
        let shorter = high_holds(
            &HighHoldsFacts {
                other_holds: others.parse().unwrap(),
                items: &items,
                rule,
                issued_at: &issued,
                due: &due,
                days_mode: DaysMode::Days,
                calendar: &calendar,
            },
            &settings,
        )
        .unwrap();
        let got = shorter.map_or_else(
            || {
                (
                    "0".to_owned(),
                    "0".to_owned(),
                    "-".to_owned(),
                    "-".to_owned(),
                )
            },
            |shorter| {
                (
                    "1".to_owned(),
                    shorter.duration.to_string(),
                    (shorter.due.date() - issued.date()).get_days().to_string(),
                    shorter.due.strftime("%H:%M").to_string(),
                )
            },
        );
        assert_eq!(
            got,
            (
                exceeded.to_owned(),
                koha_duration.to_owned(),
                days.to_owned(),
                time.to_owned()
            ),
            "{fields:?}"
        );
    }
}

#[test]
fn an_unknown_control_shortens_with_no_threshold() {
    let settings = HighHoldsSettings {
        control: None,
        ..on(HighHoldsControl::Static, 9, 7)
    };
    assert!(shortened(1, &[SHELF], None, &settings).is_some());
}

#[test]
fn the_calendar_counts_open_days_in_calendar_mode() {
    let calendar = weekends_closed();
    let issued = issued();
    let due = due();
    let shorter = high_holds(
        &HighHoldsFacts {
            other_holds: 1,
            items: &[SHELF],
            rule: Some("3"),
            issued_at: &issued,
            due: &due,
            days_mode: DaysMode::Calendar,
            calendar: &calendar,
        },
        &on(HighHoldsControl::Static, 0, 7),
    )
    .unwrap();
    // Friday, Monday, Tuesday.
    assert_eq!(day(shorter).as_deref(), Some("2026-11-17 23:59"));
}
