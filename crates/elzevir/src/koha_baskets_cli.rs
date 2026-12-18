// SPDX-License-Identifier: GPL-3.0-or-later
//! The basket groups and baskets of `migrate-koha` and `switch-from-koha`
//! (docs/specs/acquisitions/orders.md, item 27).

use std::fmt::Write as _;

use elzevir_app::baskets::{BasketCommand, BasketOutput, BasketsSwitched};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{BasketLeftOut, BasketsRead, KohaBasketsBatch, KohaPlan};
use elzevir_store::ElzevirStore;

/// Baskets written per command, so one transaction stays short.
const BASKETS_PER_COMMAND: usize = 200;

/// Adds up what each command wrote.
fn add(done: &mut BasketsSwitched, more: BasketsSwitched) {
    done.groups += more.groups;
    done.groups_again += more.groups_again;
    done.baskets += more.baskets;
    done.baskets_again += more.baskets_again;
    done.groups_left.extend(more.groups_left);
    done.baskets_left.extend(more.baskets_left);
    done.branches_missing += more.branches_missing;
    done.contracts_missing += more.contracts_missing;
    done.staff_missing += more.staff_missing;
    done.groups_not_kept += more.groups_not_kept;
}

/// The groups, then the baskets in commands of 200, after the vendors, their contracts,
/// the branches and the staff accounts, and before the order lines.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<(BasketsSwitched, BasketsRead), String> {
    let (batch, read) = plan.baskets_batch();
    let mut commands = vec![KohaBasketsBatch {
        groups: batch.groups,
        baskets: Vec::new(),
    }];
    commands.extend(
        batch
            .baskets
            .chunks(BASKETS_PER_COMMAND)
            .map(|baskets| KohaBasketsBatch {
                groups: Vec::new(),
                baskets: baskets.to_vec(),
            }),
    );
    let mut done = BasketsSwitched::default();
    for command in commands {
        let answer = store
            .submit(WriteCommand::Baskets(BasketCommand::MigrateKoha(Box::new(
                command,
            ))))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Baskets(BasketOutput::Switched(more)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        add(&mut done, *more);
    }
    Ok((done, read))
}

/// Why a basket did not come, in the report's words.
pub(crate) const fn basket_leftover(why: BasketLeftOut) -> &'static str {
    match why {
        BasketLeftOut::NoVendor => "naming no vendor",
        BasketLeftOut::NoDay => "without a creation or closing day",
        BasketLeftOut::Unreadable => "with a field that cannot be kept",
    }
}

/// Koha numbers, joined by commas.
fn numbers(ids: &[u64]) -> String {
    ids.iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The report: counts, and the Koha numbers of what was left out, which are the
/// library's records and not personal data.
pub(crate) fn report(done: &BasketsSwitched, read: &BasketsRead) -> String {
    let mut text = format!(
        "baskets: {} brought, {} already here; basket groups: {} brought, {} already here\n",
        done.baskets, done.baskets_again, done.groups, done.groups_again
    );
    let counts = [
        (
            done.branches_missing,
            "basket and group branches that did not come, left off",
        ),
        (
            done.contracts_missing,
            "basket contracts that did not come, left off",
        ),
        (
            done.staff_missing + read.staff_missing,
            "basket creators and users without a staff account, left off",
        ),
        (
            done.groups_not_kept,
            "baskets kept out of a group that did not come, of another vendor or open",
        ),
        (
            read.named_by_number,
            "baskets and groups without a name, named by their Koha number",
        ),
        (
            read.texts_cut,
            "basket and group names, notes, places and comments cut to fit",
        ),
        (
            read.created_on_closing,
            "baskets without a creation day, given their closing day",
        ),
        (
            read.moments_unknown,
            "baskets with an unknown moment for their Items, given the library's",
        ),
    ];
    // Writing to a String cannot fail.
    for (count, what) in counts {
        if count > 0 {
            writeln!(text, "{what}: {count}").unwrap_or_default();
        }
    }
    for (id, why) in &read.baskets_left {
        writeln!(text, "basket {id} left out {}", basket_leftover(*why)).unwrap_or_default();
    }
    let lists = [
        (
            &done.baskets_left,
            "baskets whose vendor did not come, left out with their lines",
        ),
        (
            &done.groups_left,
            "basket groups whose vendor did not come, left out",
        ),
        (
            &read.groups_left,
            "basket groups naming no vendor, left out",
        ),
    ];
    for (ids, what) in lists {
        if !ids.is_empty() {
            writeln!(text, "{what}: {}", numbers(ids)).unwrap_or_default();
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_counts_and_names_what_needs_a_look() {
        let done = BasketsSwitched {
            groups: 1,
            baskets: 2,
            baskets_again: 1,
            baskets_left: vec![3, 7],
            branches_missing: 1,
            groups_not_kept: 1,
            ..BasketsSwitched::default()
        };
        let read = BasketsRead {
            baskets_left: vec![(4, BasketLeftOut::NoDay)],
            staff_missing: 2,
            ..BasketsRead::default()
        };
        let text = report(&done, &read);
        for line in [
            "baskets: 2 brought, 1 already here; basket groups: 1 brought, 0 already here",
            "basket and group branches that did not come, left off: 1",
            "basket creators and users without a staff account, left off: 2",
            "baskets kept out of a group that did not come, of another vendor or open: 1",
            "basket 4 left out without a creation or closing day",
            "baskets whose vendor did not come, left out with their lines: 3, 7",
        ] {
            assert!(text.contains(line), "{line}: {text}");
        }
        assert!(!text.contains("contracts"), "{text}");
    }
}
