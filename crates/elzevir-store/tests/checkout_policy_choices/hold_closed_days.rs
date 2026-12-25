// SPDX-License-Identifier: GPL-3.0-or-later
//! Closed days in the pickup of a hold (evolution roadmap item W2-28;
//! docs/specs/circulation/holds.md, items 12a and 18a).

use elzevir_app::calendar::CalendarAction;
use elzevir_app::holds::SetAside;

use super::closed_days::{close, closing};
use super::*;

/// Friday.
const AT: &str = "2026-11-20T11:00:00-03:00";

fn choose(library: &Library, choice: ChoiceKey, on: bool) {
    let row_version = library.store.circulation_row().unwrap().row_version;
    change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(on),
            row_version,
            reason: None,
        },
    )
    .unwrap();
}

/// Item `0001` set aside on Friday 20 for a hold at the annex, which closes on Sundays,
/// with `days` to pick it up.
fn waiting(library: &Library, days: &str) -> SetAside {
    library.item("0001", ItemStatus::default());
    library.rules(&[("reservesallowed", "5"), ("holds_pickup_period", days)]);
    close(
        library,
        CalendarAction::CloseWeekday {
            weekday: 0,
            text: closing("Domingo"),
        },
    );
    let bia = library.another_patron("000124", library.central);
    let hold = library
        .hold(bia, "0001", HoldLevel::Record, library.annex)
        .unwrap()
        .hold;
    library
        .set_aside(hold, "0001", (library.annex, AT))
        .unwrap()
}

#[test]
fn closed_days_stay_out_of_the_pickup_period_when_the_library_chose_so() {
    for (skips, last) in [(false, 23), (true, 24)] {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        choose(&library, ChoiceKey::PickupSkipsClosedDays, skips);
        assert_eq!(
            waiting(&library, "3").expires_on,
            Some(date(2026, 11, last))
        );
    }
}

#[test]
fn a_hold_past_its_last_day_waits_for_an_open_day_when_the_library_chose_so() {
    for (on_closed_days, sunday) in [(true, 1), (false, 0)] {
        let dir = tempfile::tempdir().unwrap();
        let library = library(&dir);
        choose(&library, ChoiceKey::ExpireHoldsOnClosedDays, on_closed_days);
        choose(&library, ChoiceKey::ExpireWaitingHolds, true);
        // Saturday is the last day, and the annex is closed on the next one.
        waiting(&library, "1");
        let expire = |at: &str| match submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::ExpireHolds {
                at: format!("{at}[America/Sao_Paulo]").parse().unwrap(),
            }),
        ) {
            Ok(WriteOutput::Circulation(CirculationOutput::HoldsExpired { cancelled, .. })) => {
                cancelled
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(expire("2026-11-22T10:00:00-03:00"), sunday);
        assert_eq!(expire("2026-11-23T10:00:00-03:00"), 1 - sunday);
    }
}
