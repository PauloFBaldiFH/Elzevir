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

#[cfg(test)]
mod tests {
    use elzevir_domain::catalog::Money;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    fn read(used: &str, note: &str) -> KohaPlan {
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `itemtypes` (`itemtype` varchar(10), `defaultreplacecost` decimal(28,6));\n\
             INSERT INTO `itemtypes` VALUES ('LIV',45.000000),('DVD',0.000000),('REV',NULL);\n\
             CREATE TABLE `systempreferences` (`variable` varchar(50), `value` text);\n\
             INSERT INTO `systempreferences` VALUES ('useDefaultReplacementCost','{used}'),\
             ('ProcessingFeeNote','{note}');\n"
        );
        plan(dump.as_bytes(), date(2026, 12, 22), &TimeZone::UTC).unwrap()
    }

    #[test]
    fn a_price_comes_only_when_koha_uses_it_and_the_note_goes_to_every_type() {
        let used = read("1", "");
        assert_eq!(
            used.loss_charges,
            [KohaLossCharge {
                item_type: "LIV".to_owned(),
                charge: LossCharge {
                    default_price: Some(Money(4500)),
                    fee_note: None,
                },
            }]
        );
        assert_eq!(used.replacement_costs_off, 0);
        let off = read("0", " Etiqueta ");
        assert_eq!(off.loss_charges.len(), 3);
        assert!(off.loss_charges.iter().all(|loss| loss.charge
            == LossCharge {
                default_price: None,
                fee_note: Some("Etiqueta".to_owned()),
            }));
        assert_eq!(off.replacement_costs_off, 1);
    }
}
