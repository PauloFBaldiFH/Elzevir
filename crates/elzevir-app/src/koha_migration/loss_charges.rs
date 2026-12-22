// SPDX-License-Identifier: GPL-3.0-or-later
//! What Koha charges for a lost item of each item type, for the switch
//! (docs/specs/circulation/lost-items.md, item 4a).

use std::collections::BTreeMap;

use elzevir_domain::account::rule_money;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference;
use super::{KohaPlan, text};
use crate::loss_charges::{LossCharge, MAX_FEE_NOTE_CHARS};

/// The charge of the lost Items of `item_type`, by Koha's code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaLossCharge {
    /// `itemtype`.
    pub item_type: String,
    /// What the policy that stands for it says.
    pub charge: LossCharge,
}

/// Reads the default replacement costs, which count only with `useDefaultReplacementCost`
/// on, and `ProcessingFeeNote`, which Koha has once and each policy gets.
///
/// Koha: `C4::Accounts::chargelostitem`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let costs = preference(tables, "useDefaultReplacementCost").as_deref() == Some("1");
    let fee_note = preference(tables, "ProcessingFeeNote")
        .map(|note| {
            note.trim()
                .chars()
                .take(MAX_FEE_NOTE_CHARS)
                .collect::<String>()
        })
        .filter(|note| !note.is_empty());
    for row in tables.get(&Table::ItemTypes).into_iter().flatten() {
        let Some(item_type) = text(row, "itemtype") else {
            continue;
        };
        let cost = text(row, "defaultreplacecost")
            .and_then(|cost| rule_money(&cost))
            .filter(|cost| cost.0 > 0);
        if cost.is_some() && !costs {
            plan.replacement_costs_off += 1;
        }
        let charge = LossCharge {
            default_price: cost.filter(|_| costs),
            fee_note: fee_note.clone(),
        };
        if !charge.is_empty() {
            plan.loss_charges.push(KohaLossCharge { item_type, charge });
        }
    }
}
