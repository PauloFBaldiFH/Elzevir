// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's groups of Items (`item_groups`), which are the volumes of a title
//! (docs/specs/circulation/volume-holds.md, items 16 to 18).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::circulation::barcodes;
use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{CirculationLeftover, KohaItem, KohaPlan, number, text};
use crate::item_list::MAX_FIELD_CHARS;

/// An Item and the name of its group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaItemVolume {
    /// `item_id`.
    pub item: KohaItem,
    /// `item_groups.description`.
    pub volume: String,
}

/// What reading the groups gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaVolumes {
    /// The Items of a group with a name, by their number.
    pub items: Vec<KohaItemVolume>,
    /// Groups with no name, which say nothing of their Items.
    pub unnamed: usize,
    /// Groups of a Koha with `EnableItemGroups` off, which do not come.
    pub off: usize,
    /// Whether Koha took holds on a group (`EnableItemGroupHolds`).
    pub held: bool,
}

/// What the groups of Items brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaVolumesBrought {
    /// Items that now say the volume of their group.
    pub said: usize,
    /// Items that said it already.
    pub same: usize,
    /// Items that keep an enumeration of their own, by `itemnumber`.
    pub kept: Vec<u64>,
    /// Items of a group left out, by `itemnumber`.
    pub left: Vec<(u64, CirculationLeftover)>,
    /// Holds on a volume.
    pub holds: usize,
    /// Holds on a group whose name no Item says.
    pub holds_on_none: usize,
}

impl KohaVolumesBrought {
    /// Adds what another write did.
    pub(super) fn add(&mut self, other: Self) {
        self.said += other.said;
        self.same += other.same;
        self.kept.extend(other.kept);
        self.left.extend(other.left);
        self.holds += other.holds;
        self.holds_on_none += other.holds_on_none;
    }
}

/// The name of each group, when Koha has them on.
pub(super) fn names(tables: &BTreeMap<Table, Vec<Row>>) -> BTreeMap<u64, String> {
    if !on(tables, "EnableItemGroups") {
        return BTreeMap::new();
    }
    (tables.get(&Table::ItemGroups).into_iter().flatten())
        .filter_map(|row| {
            let id = number(text(row, "item_group_id").as_deref())?;
            Some((id, named(&text(row, "description")?)?))
        })
        .collect()
}

fn on(tables: &BTreeMap<Table, Vec<Row>>, name: &str) -> bool {
    preference(tables, name).is_some_and(|value| value != "0")
}

/// A name in one line, no longer than the text of an Item may be.
fn named(name: &str) -> Option<String> {
    let words: Vec<&str> = name.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(MAX_FIELD_CHARS).collect();
    Some(name).filter(|name| !name.is_empty())
}

/// Reads the Items of each group.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let groups = tables.get(&Table::ItemGroups).map_or(0, Vec::len);
    if !on(tables, "EnableItemGroups") {
        plan.volumes.off = groups;
        return;
    }
    let names = names(tables);
    let barcodes = barcodes(tables);
    plan.volumes.unnamed = groups - names.len().min(groups);
    plan.volumes.held = on(tables, "EnableItemGroupHolds");
    plan.volumes.items = (tables.get(&Table::ItemGroupItems).into_iter().flatten())
        .filter_map(|row| {
            let itemnumber = number(text(row, "item_id").as_deref())?;
            let group = number(text(row, "item_group_id").as_deref())?;
            Some(KohaItemVolume {
                item: KohaItem {
                    itemnumber,
                    barcode: barcodes.get(&itemnumber).cloned(),
                },
                volume: names.get(&group)?.clone(),
            })
        })
        .collect();
    (plan.volumes.items).sort_by_key(|row| row.item.itemnumber);
}
