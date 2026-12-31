// SPDX-License-Identifier: GPL-3.0-or-later
//! The recalls in `switch-from-koha` (docs/specs/migration/koha-circulation.md, items 24 to
//! 29): they came with the holds, as holds, and the module is turned on when Koha had them on.

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaPlan};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;

/// Turns the module on and tells what came.
pub(crate) fn run(
    store: &ElzevirStore,
    plan: &KohaPlan,
    done: &KohaCirculationMigrated,
) -> Result<String, String> {
    if plan.recalls.used {
        crate::koha_cash_cli::turn_on(store, Module::Recalls)?;
    }
    let module = if plan.recalls.used {
        "on"
    } else {
        "off, as in Koha"
    };
    Ok(report(plan, done) + &format!("the module of the recalls is {module}\n"))
}

/// What came of the recalls, by Koha's numbers only.
pub(crate) fn report(plan: &KohaPlan, done: &KohaCirculationMigrated) -> String {
    let read = &plan.recalls;
    let mut left = read.left.clone();
    left.extend(done.recalls_left.iter().copied());
    left.sort_unstable();
    let mut lines = vec![format!(
        "recalls: {} brought as holds in the queue, {} as holds set aside or on their way, {} \
         already brought, {} left out",
        done.recalls_queued.len(),
        done.recalls_set_aside,
        done.recalls_existing,
        left.len()
    )];
    for (number, place) in &done.recalls_queued {
        let loan = if done.recalls_without_loan.contains(number) {
            ", and nothing to ask back: no copy it could take is on loan to somebody else"
        } else {
            ""
        };
        lines.push(format!(
            "  recall_id {number}: place {place} of its queue{loan}"
        ));
    }
    for (number, why) in &left {
        let why = crate::koha_migration_cli::circulation_leftover(*why);
        lines.push(format!("  recall_id {number}: {why}"));
    }
    if read.ended + read.ended_left > 0 {
        lines.push(format!(
            "recalls that ended: {} among the ended holds above, {} incomplete, left out",
            read.ended, read.ended_left
        ));
    }
    if read.asleep > 0 {
        lines.push(format!(
            "recalls open in a Koha that had them turned off, left there: {}",
            read.asleep
        ));
    }
    lines.join("\n") + "\n"
}
