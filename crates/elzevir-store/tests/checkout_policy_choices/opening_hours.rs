// SPDX-License-Identifier: GPL-3.0-or-later
//! Loans by the hour meet the opening hours of the branch as the library chose
//! (docs/specs/circulation/due-date.md, items 5 to 7a): the date told, the date the checkout
//! gives and the date of a renewal.

use elzevir_app::calendar::{CalendarAction, CalendarChange, DayHours};
use elzevir_app::circulation_settings::OptionName;
use jiff::civil::time;

use super::*;

const OPENING_HOURS: ChoiceKey = ChoiceKey::OpeningHours;

/// A library that lends for two hours and is open from 8 to 18, every day but Sunday, whose
/// hours are not written.
fn by_the_hour(dir: &tempfile::TempDir) -> Library {
    let library = lending(dir);
    library.rules(&[
        ("issuelength", "2"),
        ("renewalperiod", "2"),
        ("lengthunit", "hours"),
    ]);
    let day = Some(DayHours {
        opens: Some(time(8, 0, 0, 0)),
        closes: Some(time(18, 0, 0, 0)),
    });
    // Lent at the annex, the Item is held there, and its renewal reads the hours of the annex.
    for branch in [library.central, library.annex] {
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ChangeCalendar(CalendarChange {
                branch,
                action: CalendarAction::SetHours([None, day, day, day, day, day, day]),
            })),
        )
        .unwrap();
    }
    library
}

fn choose(library: &Library, value: &'static str) {
    let row_version = library.store.rows().unwrap().version(OPENING_HOURS);
    change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(OPENING_HOURS),
            value: ChoiceValue::Option(OptionName(value)),
            row_version,
            reason: None,
        },
    )
    .unwrap();
}

/// The date told and the date given, the same one, for a loan of the afternoon of Tuesday,
/// 15 December 2026, that ends an hour after closing.
fn late_loan(library: &Library) -> String {
    let at = "2026-12-15T17:00:00-03:00";
    let now: Zoned = format!("{at}[America/Sao_Paulo]").parse().unwrap();
    let told = library
        .store
        .due_preview(library.patron, library.annex, Some("0001"), &now)
        .unwrap()
        .unwrap()
        .due;
    let given = library.lend("0001", at, false).unwrap().due;
    assert_eq!(told, given);
    given.strftime("%F %H:%M").to_string()
}

#[test]
fn a_loan_past_closing_time_is_due_when_the_library_chose() {
    for (chosen, due) in [
        // Nothing saved: as Koha installs it.
        (None, "2026-12-15 18:00"),
        (Some("ignore"), "2026-12-15 19:00"),
        (Some("close"), "2026-12-15 18:00"),
        (Some("open"), "2026-12-16 08:00"),
        (Some("next_opening"), "2026-12-16 08:00"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let library = by_the_hour(&dir);
        if let Some(chosen) = chosen {
            choose(&library, chosen);
        }
        assert_eq!(late_loan(&library), due, "{chosen:?}");
    }
}

#[test]
fn a_renewal_by_the_hour_meets_the_same_hours() {
    let dir = tempfile::tempdir().unwrap();
    let library = by_the_hour(&dir);
    let lent = library
        .lend("0001", "2026-12-15T15:00:00-03:00", false)
        .unwrap();
    assert_eq!(
        lent.due.strftime("%F %H:%M").to_string(),
        "2026-12-15 17:00"
    );
    choose(&library, "next_opening");
    let renewed = library
        .renew("0001", "2026-12-15T16:30:00-03:00", false)
        .unwrap();
    assert_eq!(
        renewed.due.strftime("%F %H:%M").to_string(),
        "2026-12-16 08:00"
    );
}

/// The due date of a loan by the day does not read the hours.
#[test]
fn a_loan_by_the_day_keeps_its_last_minute() {
    let dir = tempfile::tempdir().unwrap();
    let library = by_the_hour(&dir);
    library.rules(&[("lengthunit", "days")]);
    choose(&library, "next_opening");
    assert_eq!(late_loan(&library), "2026-12-17 23:59");
}
