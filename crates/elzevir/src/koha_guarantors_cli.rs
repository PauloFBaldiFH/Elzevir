// SPDX-License-Identifier: GPL-3.0-or-later
//! The guarantors of `migrate-koha` and `switch-from-koha`: Koha's relationships and the
//! links of guarantees to guarantors, after the patrons
//! (docs/specs/circulation/guarantors.md, item 15).

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaGuarantorsMigrated, KohaPlan, LinkLeftover};
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_store::ElzevirStore;

/// The relationships and links, in batches.
pub(crate) fn migrate(
    store: &ElzevirStore,
    plan: &KohaPlan,
) -> Result<KohaGuarantorsMigrated, String> {
    let mut done = KohaGuarantorsMigrated::default();
    for batch in plan.guarantor_batches() {
        let answer = store
            .submit(WriteCommand::Patrons(PatronCommand::MigrateKohaGuarantors(
                Box::new(batch),
            )))
            .map_err(|e| e.to_string())?
            .wait()
            .map_err(|e| e.to_string())?;
        let WriteOutput::Patrons(PatronOutput::KohaGuarantorsMigrated(write)) = answer else {
            return Err("unexpected answer from the store".to_owned());
        };
        done.add(&write);
    }
    Ok(done)
}

const fn leftover(why: LinkLeftover) -> &'static str {
    match why {
        LinkLeftover::Patron => "guarantee or guarantor not migrated",
        LinkLeftover::Itself => "guarantee is their own guarantor",
        LinkLeftover::Category => "guarantee's category has no guarantors",
        LinkLeftover::TooMany => "beyond the five guarantors a patron has",
    }
}

/// The report: counts only, never a name.
pub(crate) fn report(plan: &KohaPlan, done: &KohaGuarantorsMigrated) -> String {
    let read = &plan.guarantors_read;
    let left: usize = read.links_left.values().sum();
    let listed = plan
        .relationships
        .len()
        .saturating_sub(done.relationships + done.relationships_full);
    let mut lines = vec![
        format!(
            "guarantor categories: {} allowed, {} required, {} with a debt limit",
            read.categories_allowed, read.categories_required, read.categories_limited
        ),
        format!(
            "relationships: {} added to the list, {listed} already listed, {} left out",
            done.relationships,
            read.relationships_left + done.relationships_full
        ),
        format!(
            "guarantor links: {} migrated, {} already migrated, {} left out",
            done.links,
            done.already,
            left + done.missing
        ),
    ];
    for (why, count) in &read.links_left {
        lines.push(format!("  {count} {}", leftover(*why)));
    }
    if done.missing > 0 {
        lines.push(format!("  {} patron not in this store", done.missing));
    }
    lines.push(format!(
        "guarantors outside the library: {} migrated, {} left out (category has no guarantors)",
        read.outside, read.outside_left
    ));
    lines.push(format!(
        "patrons letting their guarantors see loans or fines: {}",
        read.views
    ));
    let mut text = lines.join("\n");
    text.push('\n');
    text
}
