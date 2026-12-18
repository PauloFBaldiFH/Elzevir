// SPDX-License-Identifier: GPL-3.0-or-later
//! The claims of late order lines in `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/late-orders.md, item 15).

use std::fmt::Write as _;

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, ORDER_CLAIMS_PER_COMMAND};
use elzevir_app::late_orders::{ClaimsSwitched, LateOrderCommand, LateOrderOutput};
use elzevir_store::ElzevirStore;

/// The claims in commands of 500 lines, after the lines, which they find by Koha number.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<ClaimsSwitched, String> {
    let mut done = ClaimsSwitched::default();
    for chunk in plan.order_claims.lines.chunks(ORDER_CLAIMS_PER_COMMAND) {
        let answer = store
            .submit(WriteCommand::LateOrders(LateOrderCommand::MigrateKoha(
                chunk.to_vec(),
            )))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::LateOrders(LateOrderOutput::Switched(more)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.claims += more.claims;
        done.lines += more.lines;
        done.lines_again += more.lines_again;
        done.missing.extend(more.missing);
    }
    Ok(done)
}

/// The report: counts, and the Koha numbers of the lines whose claims were left out,
/// which are the library's records and not personal data.
pub(crate) fn report(plan: &KohaPlan, done: &ClaimsSwitched) -> String {
    let mut text = format!(
        "order line claims: {} brought for {} lines, {} lines already with claims\n",
        done.claims, done.lines, done.lines_again
    );
    // Writing to a String cannot fail.
    if plan.order_claims.unreadable > 0 {
        writeln!(
            text,
            "order line claims without a line or a day, left out: {}",
            plan.order_claims.unreadable
        )
        .unwrap_or_default();
    }
    for id in &done.missing {
        writeln!(
            text,
            "claims of order line {id} left out: the line did not come"
        )
        .unwrap_or_default();
    }
    text
}
