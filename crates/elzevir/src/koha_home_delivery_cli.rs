// SPDX-License-Identifier: GPL-3.0-or-later
//! The housebound patrons in `switch-from-koha`
//! (docs/specs/circulation/home-delivery.md, items 18 to 20): they come after the patrons.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaHomeMigrated, KohaPlan};
use elzevir_app::modules::Module;
use elzevir_domain::home_delivery::DAYS_TO_ASK;
use elzevir_store::ElzevirStore;

/// Brings the service and tells what came, by numbers only.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let mut done = KohaHomeMigrated::default();
    for batch in plan.home_batches() {
        let answer = store
            .submit(WriteCommand::BringKohaHomeDelivery(Box::new(batch)))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaHomeDeliveryBrought(write) = answer else {
            return Err("unexpected output for home delivery".to_owned());
        };
        done.add(write);
    }
    let read = &plan.home_delivery;
    let module = if read.used {
        crate::koha_cash_cli::turn_on(store, Module::HomeDelivery)?;
        "on"
    } else {
        "off, as in Koha"
    };
    let mut lines = vec![format!(
        "home delivery: {} patrons brought, {} already here, {} left out because their record did \
         not come; {} helpers; {} visits, {} left out",
        done.patrons,
        done.patrons_existing,
        done.patrons_left,
        done.helpers,
        done.visits,
        done.visits_left + read.visits_incomplete
    )];
    if done.patrons > 0 {
        lines.push(format!(
            "  Koha does not say whether they agreed: ask each one in {DAYS_TO_ASK} days, or the \
             service of who was not asked ends"
        ));
    }
    if read.other_frequencies > 0 {
        lines.push(format!(
            "  {} have a frequency with no number of weeks, and are visited only when they ask",
            read.other_frequencies
        ));
    }
    if read.shortened > 0 {
        lines.push(format!(
            "  {} texts were too long and were cut",
            read.shortened
        ));
    }
    if read.used {
        lines.push(
            "  the permission of home delivery came only to who has every permission: give it by \
             hand to who works with the visits"
                .to_owned(),
        );
    }
    lines.push(format!("the module of home delivery is {module}"));
    Ok(lines.join("\n") + "\n")
}
