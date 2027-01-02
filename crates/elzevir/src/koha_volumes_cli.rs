// SPDX-License-Identifier: GPL-3.0-or-later
//! What came of Koha's groups of Items (docs/specs/circulation/volume-holds.md, item 18).

use elzevir_app::koha_migration::{KohaCirculationMigrated, KohaPlan};

/// Tells it, by Koha's numbers only; nothing of a Koha without groups.
pub(crate) fn report(plan: &KohaPlan, done: &KohaCirculationMigrated) -> String {
    let read = &plan.volumes;
    if read.off > 0 {
        return format!(
            "groups of Items: {} left out, because EnableItemGroups is off\n",
            read.off
        );
    }
    if read.items.is_empty() && read.unnamed == 0 {
        return String::new();
    }
    let mut lines = vec![
        format!(
            "groups of Items: {} Items say the volume of their group, {} said it already, {} \
             keep an enumeration of their own, {} left out; {} groups have no name",
            done.volumes.said,
            done.volumes.same,
            done.volumes.kept.len(),
            done.volumes.left.len(),
            read.unnamed
        ),
        format!(
            "holds on a volume: {}, and {} on a group whose name no Item says, which are now on \
             the title",
            done.volumes.holds, done.volumes.holds_on_none
        ),
    ];
    for number in &done.volumes.kept {
        lines.push(format!("  item {number}: keeps its own enumeration"));
    }
    for (number, why) in &done.volumes.left {
        let why = crate::koha_migration_cli::circulation_leftover(*why);
        lines.push(format!("  item {number}: {why}"));
    }
    if read.held {
        lines.push(
            "new holds on a volume: turn on circulation.holds.hold_by_volume under \
             Administration, as Koha has them on"
                .to_owned(),
        );
    }
    lines.join("\n") + "\n"
}
