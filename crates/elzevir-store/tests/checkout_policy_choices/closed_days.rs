// SPDX-License-Identifier: GPL-3.0-or-later
//! The fine choices of the group "Closed days" (evolution roadmap item W1-8d, PR 1;
//! docs/specs/operations/policy-choices.md, item 25; docs/specs/circulation/fines.md,
//! item 23): `finesCalendar`, `FinesIncludeGracePeriod` and `ChargeFinesOnClosedDays`
//! saved with a reason, deciding the daily run and the fine of the next return.

use elzevir_app::calendar::{CalendarAction, CalendarChange, HolidayText};
use elzevir_app::circulation_settings::OptionName;
use elzevir_domain::calendar::DatedEntry;
use jiff::civil::{Date, date};

use super::debt::save_money;
use super::*;

/// A library whose annex closes on Sundays, fining 0.50 a day after two days of grace,
/// with 0001 lent at the annex on Thursday 2026-11-19, due on Thursday the 26th.
pub(super) fn lent(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
        ("firstremind", "2"),
    ]);
    close(
        &library,
        CalendarAction::CloseWeekday {
            weekday: 0,
            text: closing("Domingo"),
        },
    );
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    library
}

pub(super) fn closing(title: &str) -> HolidayText {
    HolidayText {
        title: title.to_owned(),
        description: None,
    }
}

pub(super) fn close(library: &Library, action: CalendarAction) {
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
            branch: library.annex,
            action,
        })),
    )
    .unwrap();
}

/// A day closed after the loan was made still counts as closed: the fine reads the
/// calendar when it is computed, as Koha's `CalcFine` does.
#[test]
fn a_day_closed_after_the_loan_is_not_counted() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    close(
        &library,
        CalendarAction::SetDates {
            first: date(2026, 11, 28),
            last: date(2026, 11, 28),
            entry: DatedEntry::Closed,
            text: closing("Inventário"),
        },
    );
    // Tuesday: the 27th, 30th and 1st count; Saturday the 28th and Sunday the 29th do not.
    let back = library
        .give_back("0001", library.central, "2026-12-01T10:00:00-03:00")
        .unwrap();
    assert_eq!(back.fine, Some(Money(150)));
}

pub(super) fn fine(library: &Library) -> String {
    library.read::<String>("SELECT status || ' ' || amount FROM account_lines")
}

/// Koha's defaults: Sundays do not count and the daily run does not charge on them; a
/// fine past the grace counts the grace days too.
#[test]
fn by_kohas_defaults_closed_days_neither_count_nor_charge() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    // Sunday: closed, so the run charges nothing.
    assert_eq!(
        charge_overdues(&library, "2026-11-29T10:00:00-03:00").charged,
        0
    );
    // Monday: the 27th, 28th and 30th are past the grace of two, and count all three.
    let back = library
        .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
        .unwrap();
    assert_eq!(back.fine, Some(Money(150)));
}

/// The library's values: every day counts, the run charges on Sundays, and the grace days
/// are not charged.
#[test]
fn the_closed_days_choices_saved_decide_the_run_and_the_return() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    let save = |choice, value| {
        save_money(&library, Choice(choice), value, Some("board decision")).unwrap();
    };
    save(
        ChoiceKey::FinesCalendar,
        ChoiceValue::Option(OptionName("ignoreCalendar")),
    );
    save(
        ChoiceKey::FinesIncludeGracePeriod,
        ChoiceValue::Boolean(false),
    );
    save(
        ChoiceKey::ChargeFinesOnClosedDays,
        ChoiceValue::Boolean(true),
    );
    let policy = library.store.circulation_policy().unwrap();
    assert!(matches!(
        policy.fines_calendar().source,
        Source::Institution { .. }
    ));
    // Sunday: three days late, one past the grace, charged on a closed day.
    assert_eq!(
        charge_overdues(&library, "2026-11-29T10:00:00-03:00").charged,
        1
    );
    assert_eq!(fine(&library), "UNRETURNED 50");
    // Monday: four days late, two past the grace.
    let back = library
        .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
        .unwrap();
    assert_eq!(back.fine, Some(Money(100)));
}

/// A choice that changes what patrons pay is saved only with a reason, and a word outside
/// its list never reaches the row.
#[test]
fn the_closed_days_choices_need_a_reason_and_a_word_of_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    assert!(
        save_money(
            &library,
            Choice(ChoiceKey::ChargeFinesOnClosedDays),
            ChoiceValue::Boolean(true),
            None
        )
        .is_err()
    );
    assert!(
        save_money(
            &library,
            Choice(ChoiceKey::FinesCalendar),
            ChoiceValue::Option(OptionName("noSuspensionsWhenClosed")),
            Some("board decision")
        )
        .is_err()
    );
    let policy = library.store.circulation_policy().unwrap();
    assert_eq!(
        policy.charge_fines_on_closed_days().source,
        Source::KohaDefault
    );
    assert_eq!(policy.fines_calendar().source, Source::KohaDefault);
}

/// Two Items lent at the annex, closed on Sundays, on Thursday 2026-11-19 and due on the
/// 26th, with two days of suspension for each day late past one day of grace; the first
/// comes back on Monday the 30th and the second on Tuesday 1 December, both at the annex.
fn suspended(library: &Library) -> (Option<Date>, Option<Date>) {
    library.item("0002", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("finedays", "2"),
        ("firstremind", "1"),
    ]);
    library
        .lend("0002", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    let first = library
        .give_back("0001", library.annex, "2026-11-30T10:00:00-03:00")
        .unwrap();
    let second = library
        .give_back("0002", library.annex, "2026-12-01T10:00:00-03:00")
        .unwrap();
    (
        first.suspended_until().unwrap(),
        second.suspended_until().unwrap(),
    )
}

/// By Koha's defaults closed days count neither in the days late nor in the suspension,
/// the grace days are not suspended, and a second suspension starts at its own return.
#[test]
fn by_kohas_defaults_a_suspension_counts_open_days_from_the_return() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    // Three open days late, two past the grace: four open days from the 30th.
    // The second: four open days late, three past the grace, six open days from the 1st,
    // the Sunday the 6th skipped.
    assert_eq!(
        suspended(&library),
        (Some(date(2026, 12, 4)), Some(date(2026, 12, 8)))
    );
}

/// The library's values: every day of the suspension counts, and a second one starts when
/// the current one ends.
#[test]
fn the_suspension_choices_saved_decide_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent(&dir);
    let save = |choice, value| {
        save_money(&library, Choice(choice), value, Some("board decision")).unwrap();
    };
    save(
        ChoiceKey::SuspensionsCalendar,
        ChoiceValue::Option(OptionName("ignoreCalendar")),
    );
    save(
        ChoiceKey::CumulativeRestrictionPeriods,
        ChoiceValue::Boolean(true),
    );
    let policy = library.store.circulation_policy().unwrap();
    assert!(matches!(
        policy.cumulative_restriction_periods().source,
        Source::Institution { .. }
    ));
    // Four days from the 30th; then six more from the 4th, Sunday included.
    assert_eq!(
        suspended(&library),
        (Some(date(2026, 12, 4)), Some(date(2026, 12, 10)))
    );
}
