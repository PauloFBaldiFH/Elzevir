// SPDX-License-Identifier: GPL-3.0-or-later
//! What came of the Items Koha keeps in others
//! (docs/specs/migration/koha-circulation.md, items 35 to 37).

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaPlan};

/// Tells it, by Koha's numbers only; nothing of a Koha without kits.
pub(crate) fn report(plan: &KohaPlan, done: &KohaCirculationMigrated) -> String {
    let read = &plan.kits;
    if read.rows.is_empty() && read.left.is_empty() {
        return String::new();
    }
    let mut left = read.left.clone();
    left.extend(done.kits_left.iter().copied());
    left.sort_unstable();
    let missing = read.rows.iter().filter(|row| row.missing_since.is_some());
    let mut lines = vec![format!(
        "Items in a kit: {} brought, {} of the kits' Items missing, {} already brought, {} left out",
        done.kits,
        missing.count(),
        done.kits_existing,
        left.len()
    )];
    for (number, why) in &left {
        let why = crate::koha_migration_cli::circulation_leftover(*why);
        lines.push(format!("  item {number}: {why}"));
    }
    lines.join("\n") + "\n"
}
