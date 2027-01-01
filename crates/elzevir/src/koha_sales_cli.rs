// SPDX-License-Identifier: GPL-3.0-or-later
//! The point of sale in `switch-from-koha` (docs/specs/circulation/sales.md, items 23 to
//! 25): the articles and the sales come after the cash registers, whose sessions their money
//! goes to, and the module is turned on when Koha had it and the registers on.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, KohaSalesMigrated};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;

/// Brings the articles and the sales and tells what came.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let mut done = KohaSalesMigrated::default();
    for batch in plan.sales_batches() {
        let answer = store
            .submit(WriteCommand::BringKohaSales(Box::new(batch)))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaSalesBrought(write) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.add(write);
    }
    let module = match (plan.sales.used, plan.cash.used) {
        (true, true) => {
            crate::koha_cash_cli::turn_on(store, Module::Sales)?;
            "on, as in Koha"
        }
        (true, false) => "off: it needs the cash registers, which Koha had off",
        (false, _) => "off, as in Koha",
    };
    Ok(format!(
        "point of sale: {} articles brought, {} left out; sales brought: {}, already here: {}, \
         left out: {}\nthe module of the point of sale is {module}\n",
        done.articles, done.articles_left, done.sales, done.sales_existing, done.sales_left
    ))
}
