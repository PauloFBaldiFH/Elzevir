// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash registers in `switch-from-koha` (docs/specs/circulation/cash-register.md, items
//! 44 and 45): the registers and the cash-ups come before the accounts, whose lines name
//! them, and the module is turned on when Koha had it on.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaCashMigrated, KohaPlan};
use elzevir_app::modules::{Module, ModuleCommand, ModuleSettings as _};
use elzevir_domain::catalog::Money;
use elzevir_store::ElzevirStore;

/// Brings the registers and tells what came.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let mut done = KohaCashMigrated::default();
    for register in plan.cash_batches() {
        let answer = store
            .submit(WriteCommand::BringKohaCash(Box::new(register)))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaCashBrought(write) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.add(write);
    }
    if plan.cash.used {
        turn_on(store, Module::Cash)?;
    }
    Ok(report(plan, &done))
}

/// Turns a module of Koha on, when it is not (item 45).
pub(crate) fn turn_on(store: &ElzevirStore, module: Module) -> Result<(), String> {
    turn(store, module, true).map(|_| ())
}

/// Leaves `module` on or off, and says whether it was the other way.
pub(crate) fn turn(store: &ElzevirStore, module: Module, on: bool) -> Result<bool, String> {
    let modules = store.modules().map_err(|e| e.to_string())?;
    let Some(other) = modules
        .into_iter()
        .find(|state| state.module == module && state.on != on)
    else {
        return Ok(false);
    };
    store
        .submit(WriteCommand::Modules(ModuleCommand::Switch {
            module,
            on,
            row_version: other.row_version,
        }))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?;
    // The commands that follow ask these switches and not the database.
    store.module_switches().set(module, on);
    Ok(true)
}

fn report(plan: &KohaPlan, done: &KohaCashMigrated) -> String {
    let read = &plan.cash;
    let mut lines = vec![format!(
        "cash registers: {} brought, {} left out; cash-ups brought as sessions that were not \
         counted: {}, left out: {}",
        done.registers,
        read.registers_left + done.registers_left,
        done.cash_ups,
        read.cash_ups_left
    )];
    lines.push(format!(
        "the module of the cash registers is {}",
        if read.used {
            "on, as in Koha"
        } else {
            "off, as in Koha"
        }
    ));
    if done.opened > 0 {
        lines.push(format!(
            "registers left open with the money received since the last cash-up: {}; count each \
             one at the desk",
            done.opened
        ));
    }
    if read.loose_lines > 0 {
        lines.push(format!(
            "account lines since the last cash-up that belong to no session: {}",
            read.loose_lines
        ));
    }
    if read.sales > 0 {
        lines.push(format!(
            "account lines of sales to nobody that cannot come, and stay in Koha: {}",
            read.sales
        ));
    }
    if let Some(sold) = read.sales_in_drawer {
        lines.push(format!(
            "they left {} in the drawers that come open, which the first count shows as money \
             too much",
            amount(sold)
        ));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

fn amount(Money(cents): Money) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{}.{:02}", cents / 100, cents % 100)
}
