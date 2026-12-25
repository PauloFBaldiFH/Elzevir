// SPDX-License-Identifier: GPL-3.0-or-later
//! The day a hold ends by itself, in the queue and waiting to be picked up
//! (docs/specs/circulation/holds.md, items 9a and 18).

use elzevir_domain::hold_days::HoldDaysRefusal;
use jiff::civil::Date;

use super::*;

pub(super) fn choose(library: &Library, choice: ChoiceKey, value: ChoiceValue) {
    change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value,
            row_version: library.store.circulation_row().unwrap().row_version,
            // A choice that lets more go by asks for it.
            reason: Some("A decision of the library".to_owned()),
        },
    )
    .unwrap();
}

/// How many holds the hourly run ends at `at`.
fn expire(library: &Library, at: &str) -> usize {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ExpireHolds {
            at: format!("{at}[America/Sao_Paulo]").parse().unwrap(),
        }),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldsExpired { cancelled, .. })) => {
            cancelled
        }
        other => panic!("{other:?}"),
    }
}

/// A library that takes holds, with `items` Items of one record.
pub(super) fn taking_holds(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.rules(&[("reservesallowed", "9"), ("holds_pickup_period", "3")]);
    library.item("0001", ItemStatus::default());
    library
}

/// Each hold's last day and the one asked for.
fn days(library: &Library) -> String {
    library.read(
        "SELECT group_concat(coalesce(expires_on, '-') || ' ' || coalesce(wanted_until, '-'), ', ')
         FROM (SELECT * FROM holds ORDER BY id)",
    )
}

#[test]
fn a_hold_waiting_past_its_last_day_is_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let (library, _, first, _) = two_holds(&dir);
    choose(
        &library,
        ChoiceKey::ExpireWaitingHolds,
        ChoiceValue::Boolean(true),
    );
    library
        .set_aside(
            first.hold,
            "0001",
            (library.annex, "2026-11-20T11:00:00-03:00"),
        )
        .unwrap();
    // The last day is 2026-11-23: the hold still waits on it.
    assert_eq!(expire(&library, "2026-11-23T23:00:00-03:00"), 0);
    assert_eq!(queue(&library), "0W1 1--");
    assert_eq!(expire(&library, "2026-11-24T00:30:00-03:00"), 1);
    assert_eq!(queue(&library), "1--");
    assert_eq!(
        library.read::<String>("SELECT outcome || ' ' || item_id FROM ended_holds"),
        "CANCELLED 1"
    );
    assert_eq!(expire(&library, "2026-11-25T00:30:00-03:00"), 0);
}

/// A hold gets the day asked for, or the library's time from the day it was placed, and the
/// run ends it in the queue though waiting holds stay.
#[test]
fn a_hold_in_the_queue_ends_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_holds(&dir);
    let place = |card: &str, until: Option<Date>| {
        library.hold_days.lock().unwrap().1 = until;
        let patron = library.another_patron(card, library.central);
        library.hold(patron, "0001", HoldLevel::Record, library.annex)
    };
    place("000201", None).unwrap();
    choose(&library, ChoiceKey::DefaultEnd, ChoiceValue::Boolean(true));
    // Zero is no time at all (DEV-0028).
    place("000202", None).unwrap();
    choose(
        &library,
        ChoiceKey::DefaultEndAfter,
        ChoiceValue::WholeNumber(2),
    );
    choose(
        &library,
        ChoiceKey::DefaultEndUnit,
        ChoiceValue::Option(OptionName("weeks")),
    );
    place("000203", None).unwrap();
    place("000204", Some(date(2026, 11, 20))).unwrap();
    assert_eq!(
        place("000205", Some(date(2026, 11, 19))),
        Err(HoldRefused::Days(HoldDaysRefusal::LastDayPast(date(
            2026, 11, 19
        ))))
    );
    assert_eq!(
        days(&library),
        "- -, - -, 2026-12-04 -, 2026-11-20 2026-11-20"
    );
    assert_eq!(expire(&library, "2026-11-20T23:00:00-03:00"), 0);
    assert_eq!(expire(&library, "2026-11-21T00:30:00-03:00"), 1);
    assert_eq!(expire(&library, "2026-12-04T23:00:00-03:00"), 0);
    assert_eq!(expire(&library, "2026-12-05T00:30:00-03:00"), 1);
    assert_eq!(days(&library), "- -, - -");
    assert_eq!(
        library.read::<String>("SELECT group_concat(priority) FROM holds"),
        "1,2"
    );
}

/// Waiting, the day asked for counts when it comes before the time to pick up, and the
/// library's own time does not; back in the queue, it has its day again.
#[test]
fn a_waiting_hold_ends_at_the_first_of_its_days() {
    for (asked, waits_until, back) in [
        (None, 23, "2026-12-20 -"),
        (Some(date(2026, 11, 22)), 22, "2026-11-22 2026-11-22"),
        (Some(date(2026, 11, 30)), 23, "2026-11-30 2026-11-30"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = taking_holds(&dir);
        choose(&library, ChoiceKey::DefaultEnd, ChoiceValue::Boolean(true));
        choose(
            &library,
            ChoiceKey::DefaultEndAfter,
            ChoiceValue::WholeNumber(1),
        );
        choose(
            &library,
            ChoiceKey::DefaultEndUnit,
            ChoiceValue::Option(OptionName("months")),
        );
        library.hold_days.lock().unwrap().1 = asked;
        let hold = library
            .hold(library.patron, "0001", HoldLevel::Record, library.annex)
            .unwrap()
            .hold;
        let at = "2026-11-20T11:00:00-03:00";
        let aside = library
            .set_aside(hold, "0001", (library.annex, at))
            .unwrap();
        assert_eq!(aside.expires_on, Some(date(2026, 11, waits_until)));
        // Waiting holds stay until the staff cancel them, as at first.
        assert_eq!(expire(&library, "2026-12-30T10:00:00-03:00"), 0);
        library.give_back("0001", library.central, at).unwrap();
        assert_eq!(days(&library), back);
    }
}
