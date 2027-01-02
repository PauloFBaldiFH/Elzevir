// SPDX-License-Identifier: GPL-3.0-or-later
//! The rotations and the limits of Items by branch in `switch-from-koha`
//! (docs/specs/circulation/rotation.md, items 25 and 26): they come after the Items.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaRotationsMigrated};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;
use jiff::civil::Date;

/// Brings the rotations and the limits and tells what came.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
    today: Date,
) -> Result<String, String> {
    let mut done = KohaRotationsMigrated::default();
    for batch in plan.rotation_batches(today) {
        let answer = store
            .submit(WriteCommand::BringKohaRotations(Box::new(batch)))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaRotationsBrought(write) = answer else {
            return Err("unexpected output for the rotations".to_owned());
        };
        done.add(write);
    }
    let module = if plan.rotations.used {
        crate::koha_cash_cli::turn_on(store, Module::Rotation)?;
        "on"
    } else {
        "off, as in Koha"
    };
    Ok(format!(
        "rotations: {} brought, {} left out; stages left out: {}; items on them: {}, left out: \
         {}\nlimits of items by branch: {} set, {} left out\nthe module of the rotation is \
         {module}\n",
        done.rotations,
        done.rotations_left,
        done.stages_left,
        done.items,
        done.items_left,
        done.limits,
        done.limits_left
    ))
}
