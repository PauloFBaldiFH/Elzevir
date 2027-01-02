// SPDX-License-Identifier: GPL-3.0-or-later
//! The EDIFACT accounts of Koha in `switch-from-koha` (docs/specs/acquisitions/edifact.md,
//! items 100 to 107): they come after the vendors, the funds and the baskets.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{
    KohaEdi, KohaEdiFilesMigrated, KohaEdiMigrated, KohaPlan, MESSAGES_PER_COMMAND,
};
use elzevir_app::modules::Module;
use elzevir_store::ElzevirStore;

/// Brings them and tells what came, by numbers only.
pub(crate) fn migrate(store: &ElzevirStore, plan: &KohaPlan) -> Result<String, String> {
    let read = &plan.edi;
    let mut done = KohaEdiMigrated::default();
    if !read.batch.is_empty() {
        let answer = store
            .submit(WriteCommand::BringKohaEdi(Box::new(read.batch.clone())))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaEdiBrought(write) = answer else {
            return Err("unexpected output for the EDIFACT accounts".to_owned());
        };
        done = write;
    }
    let mut files = KohaEdiFilesMigrated::default();
    for some in read.files.chunks(MESSAGES_PER_COMMAND) {
        let answer = store
            .submit(WriteCommand::BringKohaEdiFiles(some.to_vec()))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::KohaEdiFilesBrought(write) = answer else {
            return Err("unexpected output for the messages of vendors".to_owned());
        };
        files.add(write);
    }
    let used = read.used || done.rules > 0;
    if used {
        crate::koha_cash_cli::turn_on(store, Module::Edi)?;
    }
    Ok(report(read, &done) + &rules(read, &done) + &messages(read, files) + &module(used))
}

/// What came, what did not, and what is left for somebody to do.
fn report(read: &KohaEdi, done: &KohaEdiMigrated) -> String {
    let mut lines = vec![format!(
        "EDIFACT: {} connections with vendors brought, {} already here; {} servers; {} codes of \
         the library, {} already here",
        done.connections, done.existing, done.servers, done.codes, done.codes_existing
    )];
    for (why, count) in &read.left {
        lines.push(format!("  {count} accounts left out: {}", why.words()));
    }
    let said = [
        (
            done.without_vendor,
            "accounts left out: their vendor did not come",
        ),
        (
            done.left,
            "accounts left out: no connection takes what they say",
        ),
        (
            read.without_orders + done.without_orders,
            "connections came without the orders: another one of the same vendor takes them, as \
             in Koha",
        ),
        (
            done.without_fund,
            "connections came without the fund of the delivery, which did not come",
        ),
        (
            read.codes_left + done.codes_left,
            "codes of the library left out: a branch has one code, and no code is there twice",
        ),
        (
            read.servers_left,
            "connections came without the server: Koha says no user, or an address that is not \
             taken here",
        ),
        (
            read.by_folder,
            "connections came by hand: their files were in a folder of the computer of Koha; \
             choose a folder on the page of each one",
        ),
        (
            read.with_plugin,
            "accounts have a plugin of Koha, which does not come: look over the first order of \
             each",
        ),
        (
            read.order_alone,
            "accounts ordered the baskets of quotes by themselves: here that is off until \
             somebody turns it on for the connection",
        ),
    ];
    for (count, what) in said {
        if count > 0 {
            lines.push(format!("  {count} {what}"));
        }
    }
    if done.servers > 0 {
        lines.push(
            "  passwords and keys do not come: type each one on the page of its server, and \
             confirm the key of the server; until then nothing goes or comes"
                .to_owned(),
        );
    }
    if done.connections > 0 && read.invoices_alone {
        lines.push(
            "  invoices waited for nobody in Koha: here each message waits until somebody \
             applies it, unless the connection says otherwise"
                .to_owned(),
        );
    }
    lines.join("\n") + "\n"
}

/// What came of the accounts of MARC files of orders (order-files.md, items 13 and 14).
fn rules(read: &KohaEdi, done: &KohaEdiMigrated) -> String {
    let left = read.rules_left + done.rules_left;
    if done.rules + done.rules_existing + left == 0 {
        return String::new();
    }
    let mut lines = vec![format!(
        "rules for MARC files of orders: {} brought, {} already here; {} connections made for \
         them",
        done.rules, done.rules_existing, done.connections_for_files
    )];
    let said = [
        (
            left,
            "accounts left out: their vendor did not come, or they look at what is no field",
        ),
        (
            done.rules_without_fund,
            "rules came without their fund, which did not come",
        ),
    ];
    for (count, what) in said {
        if count > 0 {
            lines.push(format!("  {count} {what}"));
        }
    }
    if done.rules > 0 {
        lines.extend(read.folders.iter().map(|(rule, folder)| {
            format!("  {rule}: its files were in {folder}, in the server of Koha")
        }));
        lines.push(
            "  choose the folder on the page of each connection; no basket is made by itself \
             until somebody turns it on there"
                .to_owned(),
        );
    }
    lines.join("\n") + "\n"
}

/// What came of the messages (item 107).
fn messages(read: &KohaEdi, done: KohaEdiFilesMigrated) -> String {
    let mut lines = vec![format!(
        "messages of vendors: {} brought, {} of them wait for somebody; {} already here, {} left \
         out",
        done.messages, done.waiting, done.existing, done.left
    )];
    let said = [
        (
            read.files_unread,
            "files do not read as EDIFACT, and stay in Koha",
        ),
        (
            read.messages_halfway,
            "messages stopped halfway in Koha: look over what they did, in the baskets and in the \
             invoices",
        ),
        (read.orders_sent, "orders sent stay in Koha"),
    ];
    for (count, what) in said {
        if count > 0 {
            lines.push(format!("  {count} {what}"));
        }
    }
    lines.join("\n") + "\n"
}

fn module(used: bool) -> String {
    let state = if used { "on" } else { "off, as in Koha" };
    format!("the module of EDIFACT is {state}\n")
}
