// SPDX-License-Identifier: GPL-3.0-or-later
//! The bookings in `switch-from-koha` (docs/specs/migration/koha-circulation.md, items 30 to
//! 34): they came after the holds, and the module is turned on when Koha had something to book.

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaPlan};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;

/// Turns the module on and tells what came.
pub(crate) fn run(
    store: &ElzevirStore,
    plan: &KohaPlan,
    done: &KohaCirculationMigrated,
) -> Result<String, String> {
    let module = if plan.bookings.used {
        crate::koha_cash_cli::turn_on(store, Module::Bookings)?;
        "on"
    } else {
        "off: Koha had nothing to book, or had them turned off"
    };
    Ok(report(plan, done) + &format!("the module of the bookings is {module}\n"))
}

/// What came of the bookings, by Koha's numbers only.
pub(crate) fn report(plan: &KohaPlan, done: &KohaCirculationMigrated) -> String {
    let read = &plan.bookings;
    let mut left = read.left.clone();
    left.extend(done.bookings_left.iter().copied());
    left.sort_unstable();
    let mut lines = vec![format!(
        "bookings: {} brought open, {} that ended, {} already brought, {} left out",
        done.bookings,
        done.bookings_ended,
        done.bookings_existing,
        left.len()
    )];
    for (number, why) in &left {
        let why = crate::koha_migration_cli::circulation_leftover(*why);
        lines.push(format!("  booking_id {number}: {why}"));
    }
    if done.bookable > 0 {
        lines.push(format!(
            "circulation policies and Items said to be for booking, or not: {}",
            done.bookable
        ));
    }
    if read.asleep > 0 {
        lines.push(format!(
            "bookings open in a Koha that had them turned off, left there: {}",
            read.asleep
        ));
    }
    lines.join("\n") + "\n"
}
