// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's desks inside each branch (`desks`), and the desk where a hold waits
//! (docs/specs/circulation/branch-desks.md, items 16 to 18).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, number, text};
use crate::branch_desks::MAX_NAME_CHARS;

/// A desk, by its name and its branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaDesk {
    /// `desk_name`.
    pub name: String,
    /// `branchcode`.
    pub branch: String,
}

/// Each desk that comes, by `desk_id`. Koha lets two of a branch have one name, which are one
/// desk here, for nobody tells them apart. Without the preference nobody is at any.
pub(super) fn by_number(tables: &BTreeMap<Table, Vec<Row>>) -> BTreeMap<u64, KohaDesk> {
    if !used(tables) {
        return BTreeMap::new();
    }
    let mut desks: BTreeMap<u64, KohaDesk> = BTreeMap::new();
    for row in tables.get(&Table::Desks).into_iter().flatten() {
        let (Some(id), Some((name, branch))) = (
            number(text(row, "desk_id").as_deref()),
            named(row).zip(text(row, "branchcode")),
        ) else {
            continue;
        };
        let known = (desks.values())
            .find(|desk| desk.branch == branch && elzevir_domain::names::same(&desk.name, &name))
            .cloned();
        desks.insert(id, known.unwrap_or(KohaDesk { name, branch }));
    }
    desks
}

/// Whether Koha has the desks on (`UseCirculationDesks`).
fn used(tables: &BTreeMap<Table, Vec<Row>>) -> bool {
    preference(tables, "UseCirculationDesks").is_some_and(|value| value != "0")
}

/// Its name as the registry takes it; `None` when Koha has none.
fn named(row: &Row) -> Option<String> {
    let name = text(row, "desk_name")?;
    let name: String = (name.trim().chars())
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_NAME_CHARS)
        .collect();
    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

/// Reads the desks, each name of a branch once.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables.get(&Table::Desks).map_or(0, Vec::len);
    for desk in by_number(tables).into_values() {
        if !plan.desks.contains(&desk) {
            plan.desks.push(desk);
        }
    }
    if used(tables) {
        let unnamed =
            (tables.get(&Table::Desks).into_iter().flatten()).filter(|row| named(row).is_none());
        plan.desks_left = unnamed.count();
    } else {
        plan.desks_off = rows;
    }
}
