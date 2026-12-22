// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds for a later day: who may ask for one, and what it does before that day
//! (docs/specs/circulation/holds.md, item 3b; renewal.md, item 2b).

use elzevir_app::holds::HoldPlaced;
use elzevir_domain::hold_days::HoldDaysRefusal;
use jiff::civil::Date;

use super::hold_end::{choose, taking_holds};
use super::*;

const NOW: &str = "2026-11-20T11:00:00-03:00";

/// The first day of the later holds, five days after the holds are placed.
fn later() -> Date {
    date(2026, 11, 25)
}

fn yes(library: &Library, choice: ChoiceKey) {
    choose(library, choice, ChoiceValue::Boolean(true));
}

/// A hold of another patron, `card`, on the record or on the very Item, from `first` to
/// `last`.
fn ask(
    library: &Library,
    (card, level): (&str, HoldLevel),
    days: (Option<Date>, Option<Date>),
    by_patron: bool,
) -> Result<HoldPlaced, HoldRefused> {
    *library.hold_days.lock().unwrap() = days;
    let patron = library.another_patron(card, library.central);
    library.hold_asked(patron, "0001", (level, library.annex), by_patron)
}

fn refused(answer: Result<HoldPlaced, HoldRefused>) -> HoldDaysRefusal {
    match answer {
        Err(HoldRefused::Days(refusal)) => refusal,
        other => panic!("{other:?}"),
    }
}

/// A library that takes holds for a later day at the desk.
fn taking_later_holds(dir: &tempfile::TempDir) -> Library {
    let library = taking_holds(dir);
    yes(&library, ChoiceKey::LaterDay);
    library
}

#[test]
fn who_may_ask_for_a_later_day_and_what_a_patron_must_give() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_holds(&dir);
    let record = HoldLevel::Record;
    let from_later = (Some(later()), None);
    // At first nobody may, as in Koha; the patrons' own choice needs the first one.
    yes(&library, ChoiceKey::PatronsChooseLaterDay);
    for by_patron in [false, true] {
        let card = if by_patron { "000201" } else { "000202" };
        assert_eq!(
            refused(ask(&library, (card, record), from_later, by_patron)),
            HoldDaysRefusal::LaterDayNotAllowed
        );
    }
    yes(&library, ChoiceKey::LaterDay);
    ask(&library, ("000203", record), from_later, false).unwrap();
    ask(&library, ("000204", record), from_later, true).unwrap();
    choose(
        &library,
        ChoiceKey::PatronsChooseLaterDay,
        ChoiceValue::Boolean(false),
    );
    assert_eq!(
        refused(ask(&library, ("000205", record), from_later, true)),
        HoldDaysRefusal::LaterDayNotAllowed
    );
    // The days required bind the patron, and the first one only where it may be chosen.
    choose(
        &library,
        ChoiceKey::RequiredDays,
        ChoiceValue::Option(OptionName("both")),
    );
    assert_eq!(
        refused(ask(&library, ("000206", record), (None, None), true)),
        HoldDaysRefusal::LastDayMissing
    );
    yes(&library, ChoiceKey::PatronsChooseLaterDay);
    assert_eq!(
        refused(ask(&library, ("000207", record), (None, None), true)),
        HoldDaysRefusal::FirstDayMissing
    );
    ask(&library, ("000208", record), (None, None), false).unwrap();
    assert_eq!(
        library.read::<String>(
            "SELECT group_concat(placed_on || ' ' || coalesce(starts_on, '-'), ', ')
             FROM (SELECT * FROM holds ORDER BY id)"
        ),
        "2026-11-20 2026-11-25, 2026-11-20 2026-11-25, 2026-11-20 -"
    );
}

/// Before its day the hold keeps its place and no Item fills it, unless the library counts it
/// some days ahead.
#[test]
fn a_check_in_passes_over_a_hold_for_a_later_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_later_holds(&dir);
    let record = HoldLevel::Record;
    let first = ask(&library, ("000201", record), (Some(later()), None), false).unwrap();
    let second = ask(&library, ("000202", record), (None, None), false).unwrap();
    let answered = |at: &str| {
        let back = library.give_back("0001", library.annex, at).unwrap();
        back.hold.unwrap().found
    };
    assert_eq!(answered(NOW), HoldMatch::Reserved(second.hold));
    assert_eq!(
        answered("2026-11-24T23:00:00-03:00"),
        HoldMatch::Reserved(second.hold)
    );
    assert_eq!(
        answered("2026-11-25T09:00:00-03:00"),
        HoldMatch::Reserved(first.hold)
    );
    choose(
        &library,
        ChoiceKey::CountDaysAhead,
        ChoiceValue::WholeNumber(4),
    );
    assert_eq!(answered(NOW), HoldMatch::Reserved(second.hold));
    choose(
        &library,
        ChoiceKey::CountDaysAhead,
        ChoiceValue::WholeNumber(5),
    );
    assert_eq!(answered(NOW), HoldMatch::Reserved(first.hold));
    // Set aside before its day, the Item is that patron's (DEV-0022).
    library
        .set_aside(first.hold, "0001", (library.annex, NOW))
        .unwrap();
    assert!(matches!(
        library.lend("0001", NOW, false),
        Err(CheckoutRefusal::NeedsConfirmation(_))
    ));
    assert_eq!(answered(NOW), HoldMatch::Waiting(first.hold));
}

/// The patron who borrows another copy before the day keeps the hold for that day.
#[test]
fn a_checkout_fills_the_patrons_later_hold_only_when_it_counts() {
    for (ahead, left) in [(4, 1), (5, 0)] {
        let dir = tempfile::tempdir().unwrap();
        let library = taking_later_holds(&dir);
        library.rules(&[("maxissueqty", "5"), ("issuelength", "21")]);
        choose(
            &library,
            ChoiceKey::CountDaysAhead,
            ChoiceValue::WholeNumber(ahead),
        );
        *library.hold_days.lock().unwrap() = (Some(later()), None);
        library
            .hold(library.patron, "0001", HoldLevel::Record, library.annex)
            .unwrap();
        library.lend("0001", NOW, true).unwrap();
        let holds: i64 = library.read("SELECT count(*) FROM holds");
        assert_eq!(holds, left, "{ahead} days ahead");
    }
}

/// A hold for a later day stops a renewal from that day on; a hold on the very Item also
/// does some days ahead, where the library chose so.
#[test]
fn a_later_hold_stops_a_renewal_when_it_counts() {
    for (level, blocks, renews) in [
        (HoldLevel::Record, false, true),
        (HoldLevel::Record, true, true),
        (HoldLevel::Item, false, true),
        (HoldLevel::Item, true, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = taking_later_holds(&dir);
        library.rules(&[
            ("maxissueqty", "5"),
            ("issuelength", "21"),
            ("renewalperiod", "21"),
            ("renewalsallowed", "2"),
        ]);
        choose(
            &library,
            ChoiceKey::CountDaysAhead,
            ChoiceValue::WholeNumber(5),
        );
        choose(
            &library,
            ChoiceKey::LaterDayBlocksRenewal,
            ChoiceValue::Boolean(blocks),
        );
        library.lend("0001", NOW, true).unwrap();
        ask(&library, ("000201", level), (Some(later()), None), false).unwrap();
        let early = library.renew("0001", NOW, false);
        assert_eq!(early.is_ok(), renews, "{level:?} {blocks}: {early:?}");
        let on_the_day = library.renew("0001", "2026-11-25T09:00:00-03:00", false);
        assert!(on_the_day.is_err(), "{level:?} {blocks}: {on_the_day:?}");
    }
}

/// The library's own time counts from the first day.
#[test]
fn a_later_hold_ends_after_the_librarys_time_from_its_first_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_later_holds(&dir);
    yes(&library, ChoiceKey::DefaultEnd);
    choose(
        &library,
        ChoiceKey::DefaultEndAfter,
        ChoiceValue::WholeNumber(7),
    );
    ask(
        &library,
        ("000201", HoldLevel::Record),
        (Some(later()), None),
        false,
    )
    .unwrap();
    assert_eq!(
        library.read::<String>("SELECT expires_on FROM holds"),
        "2026-12-02"
    );
}
