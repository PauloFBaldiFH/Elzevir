// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's branch transfer limits (`branch_transfer_limits`) for the switch
//! (docs/specs/circulation/transfers.md, item 14). They come only as Koha applies them:
//! switched on, by item type, which a circulation policy stands for in the Elzevir.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, number, text};

/// A limit: Items of `item_type` may not go from `from` to `to`, by Koha's codes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KohaTransferLimit {
    /// `fromBranch`.
    pub from: String,
    /// `toBranch`.
    pub to: String,
    /// `itemtype`.
    pub item_type: String,
}

/// Why limits do not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TransferLimitsLeft {
    /// `UseBranchTransferLimits` is off, so Koha ignores them.
    SwitchedOff,
    /// `BranchTransferLimitsType` is `ccode`: the Elzevir limits by policy only.
    ByCollection,
    /// A row without a branch, an item type, or with one branch twice.
    Incomplete,
}

/// The value of a preference the switch reads ([`super::dump::READ_PREFERENCES`]).
pub(super) fn preference(tables: &BTreeMap<Table, Vec<Row>>, name: &str) -> Option<String> {
    tables
        .get(&Table::Preferences)?
        .iter()
        .find(|row| text(row, "variable").as_deref() == Some(name))
        .and_then(|row| text(row, "value"))
}

/// Reads the limits into the plan. Koha's defaults: `UseBranchTransferLimits` off and
/// `BranchTransferLimitsType` `ccode`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let rows = tables
        .get(&Table::TransferLimits)
        .map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        return;
    }
    let left = if preference(tables, "UseBranchTransferLimits").as_deref() != Some("1") {
        Some(TransferLimitsLeft::SwitchedOff)
    } else if preference(tables, "BranchTransferLimitsType").as_deref() != Some("itemtype") {
        Some(TransferLimitsLeft::ByCollection)
    } else {
        None
    };
    if let Some(why) = left {
        *plan.transfer_limits_left.entry(why).or_default() += rows.len();
        return;
    }
    for row in rows {
        let limit = (|| {
            number(text(row, "limitid").as_deref())?;
            let from = text(row, "frombranch")?;
            let to = text(row, "tobranch").filter(|to| *to != from)?;
            Some(KohaTransferLimit {
                from,
                to,
                item_type: text(row, "itemtype")?,
            })
        })();
        match limit {
            Some(limit) => plan.transfer_limits.push(limit),
            None => {
                *plan
                    .transfer_limits_left
                    .entry(TransferLimitsLeft::Incomplete)
                    .or_default() += 1;
            }
        }
    }
    plan.transfer_limits.sort();
    plan.transfer_limits.dedup();
}
