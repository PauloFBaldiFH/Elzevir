// SPDX-License-Identifier: GPL-3.0-or-later
//! The fees of loans that Koha keeps on the item type, for the switch
//! (docs/specs/migration/koha-cutover.md, item 7e).

use std::collections::BTreeMap;

use elzevir_data::RuleKind;
use elzevir_domain::account::rule_money;

use super::dump::{Row, Table};
use super::{KohaPlan, KohaRule, text};

/// Whether the fees by day or by hour count the closed days, for the item types that have
/// such a fee. Koha asks it of each item type; here it is one choice of the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaRentalCalendar {
    /// The item types that charge the closed days too, by code.
    pub charge_closed_days: Vec<String>,
    /// Those that leave the closed days out, by code.
    pub skip_closed_days: Vec<String>,
}

impl KohaRentalCalendar {
    /// Whether every fee by day or by hour charges the closed days, so that the library's
    /// choice does too.
    #[must_use]
    pub fn all_charge(&self) -> bool {
        !self.charge_closed_days.is_empty() && self.skip_closed_days.is_empty()
    }

    /// The item types whose closed days begin to cost nothing, because others already
    /// leave them out.
    #[must_use]
    pub fn changed(&self) -> &[String] {
        if self.all_charge() {
            &[]
        } else {
            &self.charge_closed_days
        }
    }
}

/// Reads the fees of each item type as rules of any branch and category.
///
/// Koha: `C4::Circulation::GetIssuingCharges`, `Koha::Charges::Fees::accumulate_rentalcharge`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables.get(&Table::ItemTypes).into_iter().flatten() {
        let Some(item_type) = text(row, "itemtype") else {
            continue;
        };
        for (column, calendar, kind) in [
            ("rentalcharge", None, RuleKind::RentalFee),
            (
                "rentalcharge_daily",
                Some("rentalcharge_daily_calendar"),
                RuleKind::RentalFeeDaily,
            ),
            (
                "rentalcharge_hourly",
                Some("rentalcharge_hourly_calendar"),
                RuleKind::RentalFeeHourly,
            ),
        ] {
            let Some(fee) = text(row, column)
                .and_then(|fee| rule_money(&fee))
                .filter(|fee| fee.0 > 0)
            else {
                continue;
            };
            plan.rules_of_item_types.push(KohaRule {
                id: 0,
                branch: None,
                category: None,
                item_type: Some(item_type.clone()),
                name: kind.koha_name().to_owned(),
                value: format!("{}.{:02}", fee.0 / 100, fee.0 % 100),
            });
            // On when the dump does not say: Koha's column starts at 1.
            let Some(calendar) = calendar else {
                continue;
            };
            let types = if text(row, calendar).as_deref() == Some("0") {
                &mut plan.rental_calendar.charge_closed_days
            } else {
                &mut plan.rental_calendar.skip_closed_days
            };
            if !types.contains(&item_type) {
                types.push(item_type.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    fn read(rows: &str) -> KohaPlan {
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
             CREATE TABLE `itemtypes` (`itemtype` varchar(10), `rentalcharge` decimal(28,6),\
             `rentalcharge_daily` decimal(28,6), `rentalcharge_daily_calendar` tinyint(1),\
             `rentalcharge_hourly` decimal(28,6), `rentalcharge_hourly_calendar` tinyint(1));\n\
             INSERT INTO `itemtypes` VALUES {rows};\n"
        );
        plan(dump.as_bytes(), date(2026, 12, 23), &TimeZone::UTC).unwrap()
    }

    #[test]
    fn a_fee_above_zero_is_a_rule_of_the_item_types_policy() {
        let plan = read(
            "('LIV',0.000000,NULL,1,NULL,1),('DVD',2.500000,0.750000,1,0.333333,1),\
             ('REV',NULL,NULL,1,NULL,1)",
        );
        let rules: Vec<(&str, &str, &str)> = plan
            .rules_of_item_types
            .iter()
            .map(|rule| {
                assert_eq!((&rule.branch, &rule.category), (&None, &None));
                let item_type = rule.item_type.as_deref().unwrap();
                (item_type, rule.name.as_str(), rule.value.as_str())
            })
            .collect();
        assert_eq!(
            rules,
            [
                ("DVD", "rental_fee", "2.50"),
                ("DVD", "rental_fee_daily", "0.75"),
                ("DVD", "rental_fee_hourly", "0.33"),
            ]
        );
        assert_eq!(plan.rules_batch().rules.len(), 3);
        // The policy exists even when no Item and no rule of Koha has the type.
        assert_eq!(
            plan.rule_item_types().into_iter().collect::<Vec<_>>(),
            ["DVD"]
        );
    }

    #[test]
    fn closed_days_are_charged_only_when_every_fee_by_time_charges_them() {
        // The fixed fee has no days, so its flags say nothing.
        let fixed = read("('LIV',1.000000,NULL,0,NULL,0)").rental_calendar;
        assert_eq!(fixed, KohaRentalCalendar::default());
        assert!(!fixed.all_charge());

        let all = read("('DVD',NULL,1.000000,0,NULL,1),('JOG',NULL,NULL,1,2.000000,0)");
        assert!(all.rental_calendar.all_charge());
        assert!(all.rental_calendar.changed().is_empty());

        let some = read("('DVD',NULL,1.000000,0,NULL,1),('JOG',NULL,NULL,1,2.000000,1)");
        assert!(!some.rental_calendar.all_charge());
        assert_eq!(some.rental_calendar.changed(), ["DVD"]);
    }
}
