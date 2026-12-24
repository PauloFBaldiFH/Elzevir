// SPDX-License-Identifier: GPL-3.0-or-later
//! What is kept of why a rule suspended a patron (docs/specs/circulation/suspension.md,
//! items 25, 26 and 30; evolution roadmap item W2-32).

use elzevir_app::restrictions::RuleRestriction;
use elzevir_domain::suspension::{LateSuspension, RestrictionKind, RestrictionOrigin};

use super::*;

/// Two Items lent on 12 November and due on the 19th; two days of suspension for each late.
fn suspending(dir: &tempfile::TempDir) -> Library {
    let library = lending(dir);
    library.rules(&[("finedays", "2"), ("firstremind", "1")]);
    library.lend("0001", PLACED, false).unwrap();
    library.lend("0002", PLACED, false).unwrap();
    library
}

/// The only restriction that holds on `day`, made by a rule.
fn made(library: &Library, day: jiff::civil::Date) -> (RuleRestriction, SuspensionEnd) {
    match held(library, day).as_slice() {
        [
            HeldRestriction {
                cause: RestrictionCause::Rule(made),
                end,
            },
        ] => (*made, *end),
        other => panic!("{other:?}"),
    }
}

fn late(returned: jiff::civil::Date, days_late: i64, until: jiff::civil::Date) -> LateSuspension {
    LateSuspension {
        until,
        due: date(2026, 11, 19),
        returned,
        claimed: None,
        days_late,
        grace: 1,
        days: 2,
        period: 1,
        limited_to: None,
        added_to: None,
        open_days_only: true,
        rule: RuleScopeKey::default(),
    }
}

#[test]
fn a_suspension_keeps_the_values_of_its_day_after_the_rule_changes() {
    let dir = tempfile::tempdir().unwrap();
    let library = suspending(&dir);
    library
        .give_back("0001", library.central, "2026-11-24T10:00:00-03:00")
        .unwrap();
    library.rules(&[("finedays", "9"), ("firstremind", "0")]);
    // Five days late, one of grace, two each: eight days from the 24th.
    let until = date(2026, 12, 2);
    assert_eq!(
        made(&library, date(2026, 11, 25)),
        (
            RuleRestriction {
                kind: RestrictionKind::Suspension,
                since: date(2026, 11, 24),
                origin: Some(RestrictionOrigin::LateReturn(late(
                    date(2026, 11, 24),
                    5,
                    until
                ))),
            },
            SuspensionEnd::Day(until)
        )
    );
}

#[test]
fn the_origin_follows_the_end_that_stays() {
    let dir = tempfile::tempdir().unwrap();
    let library = suspending(&dir);
    library
        .give_back("0001", library.central, "2026-11-24T10:00:00-03:00")
        .unwrap();
    // A shorter one leaves the first: at one day each, the second ends earlier.
    library.rules(&[("finedays", "1")]);
    library
        .give_back("0002", library.central, "2026-11-25T10:00:00-03:00")
        .unwrap();
    let first = late(date(2026, 11, 24), 5, date(2026, 12, 2));
    let (held_now, _) = made(&library, date(2026, 11, 26));
    assert_eq!(held_now.origin, Some(RestrictionOrigin::LateReturn(first)));

    // One that ends later brings its own; the patron is suspended since the first.
    let dir = tempfile::tempdir().unwrap();
    let library = suspending(&dir);
    for (barcode, day) in [("0001", 24), ("0002", 27)] {
        library
            .give_back(
                barcode,
                library.central,
                &format!("2026-11-{day}T10:00:00-03:00"),
            )
            .unwrap();
    }
    // Eight days late, one of grace: fourteen days from the 27th.
    let second = late(date(2026, 11, 27), 8, date(2026, 12, 11));
    let (held_now, end) = made(&library, date(2026, 11, 28));
    assert_eq!(held_now.origin, Some(RestrictionOrigin::LateReturn(second)));
    assert_eq!(held_now.since, date(2026, 11, 24));
    assert_eq!(end, SuspensionEnd::Day(date(2026, 12, 11)));
}

#[test]
fn a_suspension_after_the_last_ended_counts_from_its_own_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = suspending(&dir);
    for (barcode, at) in [
        ("0001", "2026-11-24T10:00:00-03:00"),
        ("0002", "2026-12-10T10:00:00-03:00"),
    ] {
        library.give_back(barcode, library.central, at).unwrap();
    }
    assert_eq!(
        made(&library, date(2026, 12, 11)).0.since,
        date(2026, 12, 10)
    );
}

#[test]
fn a_suspension_from_before_says_nothing_of_its_origin() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "INSERT INTO patron_restrictions (patron_id, kind, expires, created_at)
             VALUES (?1, 'SUSPENSION', '2026-12-01', ?2)",
            rusqlite::params![library.patron.0, at(PLACED).to_string()],
        )
        .unwrap();
    let (kept, _) = made(&library, date(2026, 11, 13));
    assert_eq!((kept.since, kept.origin), (date(2026, 11, 12), None));
}

#[test]
fn an_anonymized_patron_leaves_no_late_return_behind() {
    let dir = tempfile::tempdir().unwrap();
    let library = suspending(&dir);
    for barcode in ["0001", "0002"] {
        library
            .give_back(barcode, library.central, "2026-11-24T10:00:00-03:00")
            .unwrap();
    }
    assert_eq!(
        library.read::<i64>("SELECT count(origin) FROM patron_restrictions"),
        1
    );
    submit(
        &library.store,
        WriteCommand::Patrons(PatronCommand::Anonymize(library.patron)),
    )
    .unwrap();
    assert_eq!(
        library.read::<String>("SELECT count(*) || ' ' || count(origin) FROM patron_restrictions"),
        "1 0"
    );
}
