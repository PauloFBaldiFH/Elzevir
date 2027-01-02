// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's circulation rules (`circulation_rules`) for the switch
//! (docs/specs/migration/koha-cutover.md, item 7a). The Elzevir's rule kinds are Koha's
//! own names, so a rule comes as it is; its scope is found by Koha's codes at the writer.

use std::collections::BTreeMap;

use elzevir_data::RuleKind;
use elzevir_domain::account::rule_money;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::circulation_rules::{
    RuleScopeKey, RuleValueError, checked_value, rule_amount_fits,
};
use elzevir_domain::patron::PatronCategoryId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::transfer_limits::preference as preference_value;
use super::{KohaPlan, number, text};

/// A rule of `circulation_rules`, with its scope as Koha's codes (`None` is "any").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRule {
    /// `id`.
    pub id: u64,
    /// `branchcode`.
    pub branch: Option<String>,
    /// `categorycode`.
    pub category: Option<String>,
    /// `itemtype`, which a circulation policy stands for in the Elzevir.
    pub item_type: Option<String>,
    /// `rule_name`, one of the Elzevir's rule kinds.
    pub name: String,
    /// `rule_value`, preserved for import. An excluded synthetic fee has no value.
    pub value: String,
}

/// Why a rule does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RuleLeftover {
    /// No `id`, or no `rule_name`.
    Incomplete,
    /// A `rule_name` that Koha 26.05 does not have.
    UnknownKind,
    /// A scope with a dimension the kind is not set by.
    OutOfScope,
    /// A value that is too long or, for money, not a plain decimal.
    BadValue,
    /// The amount would overflow when read in cents.
    AmountOutOfRange,
    /// An empty value for a kind that cannot be blank: Koha deletes such a rule.
    Empty,
    /// A `branchcode` the Elzevir does not have.
    UnknownBranch,
    /// A `categorycode` the Elzevir does not have.
    UnknownCategory,
    /// An `itemtype` the Elzevir does not have as a circulation policy.
    UnknownItemType,
    /// A fine value of a library whose `finesMode` is not `production`: Koha charges none.
    FinesOff,
}

/// One write of rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRulesBatch {
    /// The rules to set.
    pub rules: Vec<KohaRule>,
    /// The branch transfer limits (transfers.md, item 14).
    #[serde(default)]
    pub transfer_limits: Vec<super::KohaTransferLimit>,
    /// The groups of branches (branch-groups.md, item 19).
    #[serde(default)]
    pub branch_groups: Vec<super::KohaBranchGroup>,
    /// The desks inside the branches (branch-desks.md, item 16).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub desks: Vec<super::KohaDesk>,
    /// The branches asked for the copy of a hold, by code (holds-to-pull.md, item 29).
    #[serde(default)]
    pub pull_order: Vec<String>,
    /// What the item types say of their lost items (lost-items.md, item 4a).
    #[serde(default)]
    pub loss_charges: Vec<super::KohaLossCharge>,
    /// The status an item gets at the desk (lost-items.md, item 2a).
    #[serde(default)]
    pub desk_statuses: Vec<super::KohaDeskStatus>,
    /// The statuses below zero whose items fill no hold (holds.md, item 13).
    #[serde(default)]
    pub statuses_without_holds: Vec<i64>,
    /// The statuses whose items are read at the library (search-and-record.md, item 4a).
    #[serde(default)]
    pub statuses_read_here: Vec<i64>,
    /// The overdue notice rules (item 7d).
    #[serde(default)]
    pub overdue_rules: Vec<super::KohaOverdueRule>,
    /// The day whose daily runs are Koha's: its cron went through it before the switch
    /// (item 7h).
    #[serde(default)]
    pub notified_by_koha: Option<Date>,
}

/// What a write of rules did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaRulesMigrated {
    /// Rules set.
    pub rules: usize,
    /// Rules the new library started with, taken out before Koha's were set.
    pub starting_rules_removed: usize,
    /// Rules left out at the writer, by `id`.
    pub left: Vec<(u64, RuleLeftover)>,
    /// Branch transfer limits set.
    pub transfer_limits: usize,
    /// Limits left out at the writer: a branch or item type the Elzevir does not have.
    pub transfer_limits_unknown: usize,
    /// Groups of branches made.
    pub branch_groups: usize,
    /// Those not made, by name: the Elzevir has a group with the name, or none of the
    /// branches.
    pub branch_groups_kept: Vec<String>,
    /// Desks made.
    pub desks: usize,
    /// Those not made, by name: their branch did not come, or it has one with the name.
    pub desks_kept: Vec<String>,
    /// Branches that got a place in the order of who pulls.
    pub pull_order: usize,
    /// Codes of that order the Elzevir has no branch for.
    pub pull_order_unknown: Vec<String>,
    /// The branches Koha's list leaves out, by name: Koha never asks them, and here they are
    /// asked last.
    pub pull_order_last: Vec<String>,
    /// Policies that got what their item type says of lost items. An item type that no Item
    /// and no rule has is no policy here, so it gets nothing.
    pub loss_charges: usize,
    /// Rules of the status an item gets at the desk set.
    pub desk_statuses: usize,
    /// Those of an item type that is no policy here.
    pub desk_statuses_unknown: usize,
    /// Overdue notice rules set.
    pub overdue_rules: usize,
    /// Overdue notice rules left out at the writer, by `overduerules_id`.
    pub overdue_left: Vec<(u64, super::OverdueLeftover)>,
}

/// A raw cell: the rule value keeps its spaces and its emptiness, which mean something.
fn raw(row: &Row, column: &str) -> Option<String> {
    let value = row.iter().find(|(name, _)| *name == column)?.1.as_deref()?;
    std::str::from_utf8(value).ok().map(str::to_owned)
}

/// A code, `NULL` or empty being "any".
fn code(row: &Row, column: &str) -> Option<String> {
    raw(row, column)
        .map(|code| code.trim().to_owned())
        .filter(|code| !code.is_empty())
}

/// The scope with stand-in ids: the check only asks which dimensions are named.
fn shape(rule: &KohaRule) -> RuleScopeKey {
    RuleScopeKey {
        branch: rule.branch.as_ref().map(|_| BranchId(0)),
        category: rule.category.as_ref().map(|_| PatronCategoryId(0)),
        policy: rule.item_type.as_ref().map(|_| PolicyId(0)),
    }
}

/// The rule as the switch would take it, or why not.
///
/// # Errors
/// The [`RuleLeftover`] that keeps the rule out.
///
/// Koha: `Koha::CirculationRules::set_rule`
pub fn checked(rule: &KohaRule) -> Result<(), RuleLeftover> {
    let kind = RuleKind::from_koha_name(&rule.name).ok_or(RuleLeftover::UnknownKind)?;
    match checked_value(kind, &shape(rule), Some(&rule.value)) {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(RuleLeftover::Empty),
        Err(RuleValueError::OutOfScope(_)) => Err(RuleLeftover::OutOfScope),
        Err(RuleValueError::AmountOutOfRange) => Err(RuleLeftover::AmountOutOfRange),
        Err(_) => Err(RuleLeftover::BadValue),
    }
}

/// Reads `circulation_rules` into the plan, by `id`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables.get(&Table::Rules).map_or(&[][..], Vec::as_slice) {
        let id = number(raw(row, "id").as_deref().map(str::trim)).unwrap_or(0);
        let Some(name) = code(row, "rule_name").filter(|_| id > 0) else {
            plan.rules_left.push((id, RuleLeftover::Incomplete));
            continue;
        };
        let rule = KohaRule {
            id,
            branch: code(row, "branchcode"),
            category: code(row, "categorycode"),
            item_type: code(row, "itemtype"),
            name,
            value: raw(row, "rule_value").unwrap_or_default(),
        };
        match checked(&rule) {
            Ok(()) => plan.rules.push(rule),
            Err(why) => plan.rules_left.push((id, why)),
        }
    }
    plan.rules.sort_by_key(|rule| rule.id);
    plan.rules_left.sort();
    leave_fines_out(tables, plan);
    enrolment_fees(tables, plan);
    for (preference, kind) in GENERAL_RULES {
        let default = elzevir_data::koha_syspref(preference).map(|known| known.default);
        // At Koha's default the Elzevir answers the same without a rule.
        if let Some(value) =
            preference_value(tables, preference).filter(|value| default != Some(value.as_str()))
        {
            take_the_place_of(kind, &value, plan);
        }
    }
    recall_shelf_days(tables, plan);
}

/// The days a recalled book waits when no rule says so: `RecallsMaxPickUpDelay`, which is one
/// general rule here (koha-circulation.md, item 29). Without recalls nobody chose it.
///
/// Koha: `Koha::Recall::calc_expirationdate`.
fn recall_shelf_days(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let used = preference_value(tables, "UseRecalls").as_deref() == Some("1");
    if let Some(days) = preference_value(tables, "RecallsMaxPickUpDelay").filter(|_| used) {
        take_the_place_of(RuleKind::RecallShelfTime, &days, plan);
    }
}

/// The preferences Koha reads when no rule, or a blank one, answers, and the kind that
/// answers in their place (koha-cutover.md, item 7c).
///
/// Koha: `Koha::CirculationRules::get_effective_daysmode`, `Koha::Hold::set_waiting`,
/// `Koha::CirculationRules::get_effective_expire_reserves_charge`.
const GENERAL_RULES: [(&str, RuleKind); 3] = [
    ("useDaysMode", RuleKind::Daysmode),
    ("ReservesMaxPickUpDelay", RuleKind::HoldsPickupPeriod),
    (
        "ExpireReservesMaxPickUpDelayCharge",
        RuleKind::ExpireReservesCharge,
    ),
];

/// Takes the fine values out of the rules unless Koha charges them. The Elzevir has no
/// `finesMode`: a fine is charged when its rule has a value (account.md, section 5). The
/// suspension by days does not depend on it.
///
/// Koha: `C4::Circulation::_CalculateAndUpdateFine`, `misc/cronjobs/fines.pl`.
fn leave_fines_out(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    if preference_value(tables, "finesMode").as_deref() == Some("production") {
        return;
    }
    let charges = |rule: &KohaRule| {
        [RuleKind::Fine, RuleKind::RecallOverdueFine]
            .iter()
            .any(|kind| rule.name == kind.koha_name())
            && rule.value.chars().any(|digit| ('1'..='9').contains(&digit))
    };
    let (off, rules) = std::mem::take(&mut plan.rules)
        .into_iter()
        .partition(charges);
    plan.rules = rules;
    plan.fines_off = off;
}

/// Preserve the source in the report before a conversion could lose an oversized fee.
/// As with rejected rules, leave the raw value out of the report.
pub(super) fn fee_rule(plan: &mut KohaPlan, mut rule: KohaRule) -> Option<KohaRule> {
    if !rule_amount_fits(&rule.value) {
        rule.value.clear();
        plan.oversized_fees.push(rule);
        return None;
    }
    let fee = rule_money(&rule.value).filter(|fee| fee.0 > 0)?;
    rule.value = format!("{}.{:02}", fee.0 / 100, fee.0 % 100);
    Some(rule)
}

/// Reads the enrolment fee of each patron category as a rule of any branch and item type
/// (koha-cutover.md, item 7f). No fee and a fee of zero charge nothing, as in Koha.
///
/// Koha: `Koha::Patron::add_enrolment_fee_if_needed`
fn enrolment_fees(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables.get(&Table::Categories).into_iter().flatten() {
        let (Some(category), Some(value)) = (code(row, "categorycode"), text(row, "enrolmentfee"))
        else {
            continue;
        };
        let rule = KohaRule {
            id: 0,
            branch: None,
            category: Some(category),
            item_type: None,
            name: RuleKind::EnrolmentFee.koha_name().to_owned(),
            value,
        };
        if let Some(rule) = fee_rule(plan, rule) {
            plan.rules_of_categories.push(rule);
        }
    }
}

/// Writes the value of a preference as the rule for any branch, category and item type,
/// and in each blank rule, for which Koha reads the preference too. A rule with a value stays
/// as it is.
fn take_the_place_of(kind: RuleKind, value: &str, plan: &mut KohaPlan) {
    let general = KohaRule {
        id: 0,
        branch: None,
        category: None,
        item_type: None,
        name: kind.koha_name().to_owned(),
        value: value.to_owned(),
    };
    if let Err(reason) = checked(&general) {
        if reason == RuleLeftover::AmountOutOfRange {
            plan.oversized_fees.push(KohaRule {
                value: String::new(),
                ..general
            });
        }
        return;
    }
    let mut has_general = false;
    for rule in plan
        .rules
        .iter_mut()
        .filter(|rule| rule.name == general.name)
    {
        if rule.value.is_empty() {
            value.clone_into(&mut rule.value);
        }
        has_general |= rule.branch.is_none() && rule.category.is_none() && rule.item_type.is_none();
    }
    if !has_general {
        plan.rules_of_preferences.push(general);
    }
}

impl KohaPlan {
    /// The one write of the rules: a library has at most a few thousand.
    #[must_use]
    pub fn rules_batch(&self) -> KohaRulesBatch {
        KohaRulesBatch {
            rules: self
                .rules
                .iter()
                .chain(&self.rules_of_preferences)
                .chain(&self.rules_of_categories)
                .chain(&self.rules_of_item_types)
                .cloned()
                .collect(),
            transfer_limits: self.transfer_limits.clone(),
            branch_groups: self.branch_groups.clone(),
            desks: self.desks.clone(),
            pull_order: self.pull_order.clone(),
            loss_charges: self.loss_charges.clone(),
            desk_statuses: self.desk_statuses.clone(),
            statuses_without_holds: self.statuses_without_holds.clone(),
            statuses_read_here: self.statuses_read_here.clone(),
            overdue_rules: self.overdue_rules.clone(),
            notified_by_koha: self.read_on,
        }
    }

    /// The item types the rules name, for the switch to create the policies they need.
    #[must_use]
    pub fn rule_item_types(&self) -> std::collections::BTreeSet<String> {
        self.rules
            .iter()
            .chain(&self.rules_of_item_types)
            .filter_map(|rule| rule.item_type.clone())
            .chain(
                self.transfer_limits
                    .iter()
                    .map(|limit| limit.item_type.clone()),
            )
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The patrons' synthetic dump with Koha's rules table.
    fn plan_with_rules(rows: &str) -> KohaPlan {
        plan_with_preferences("('finesMode','production')", rows)
    }

    /// The same with these rows of `systempreferences`.
    fn plan_with_preferences(preferences: &str, rows: &str) -> KohaPlan {
        let dump = format!(
            "{}\nCREATE TABLE `systempreferences` (`variable` varchar(50) NOT NULL, `value` \
             mediumtext);\nINSERT INTO `systempreferences` VALUES {preferences};\n\
             CREATE TABLE `circulation_rules` (`id` int(11) NOT NULL, `branchcode` varchar(10), \
             `categorycode` varchar(10), `itemtype` varchar(10), `rule_name` varchar(32) NOT NULL, \
             `rule_value` varchar(32) NOT NULL);\nINSERT INTO `circulation_rules` VALUES {rows};\n",
            include_str!("../../tests/data/koha-patrons.sql")
        );
        let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
        super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 11, 27), &zone).unwrap()
    }

    #[test]
    fn legacy_text_survives_but_amounts_that_do_not_fit_stay_out() {
        let plan = plan_with_rules(
            "(1,NULL,NULL,NULL,'issuelength','two'),(2,NULL,NULL,NULL,'fine','92233720368547758.074'),\
             (3,NULL,NULL,NULL,'fine','92233720368547758.075'),\
             (4,NULL,NULL,NULL,'expire_reserves_charge','9223372036854775808')",
        );
        assert_eq!(plan.rules[0].value, "two");
        assert_eq!(plan.rules[1].value, "92233720368547758.074");
        assert_eq!(plan.rules.len(), 2);
        assert_eq!(
            plan.rules_left,
            [
                (3, RuleLeftover::AmountOutOfRange),
                (4, RuleLeftover::AmountOutOfRange)
            ]
        );
    }

    #[test]
    fn rules_come_as_koha_keeps_them_or_with_the_reason_they_do_not() {
        let plan = plan_with_rules(
            "(1,NULL,NULL,NULL,'issuelength','21'),(2,'CTR','ADU','LIV','issuelength','14'),\
             (3,'CTR',NULL,NULL,'fine',''),(4,NULL,NULL,NULL,'no_such_rule','1'),\
             (5,NULL,NULL,'LIV','max_holds','3'),(6,NULL,NULL,NULL,'fine','1,50'),\
             (7,NULL,NULL,NULL,'issuelength','123456789012345678901234567890123'),\
             (8,NULL,NULL,NULL,'',''),(9,'',NULL,NULL,'fine','0.25'),\
             (10,NULL,NULL,NULL,'hold_fulfillment_policy','')",
        );
        let ids: Vec<u64> = plan.rules.iter().map(|rule| rule.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 9]);
        let second = &plan.rules[1];
        assert_eq!(
            (
                second.branch.as_deref(),
                second.category.as_deref(),
                second.item_type.as_deref()
            ),
            (Some("CTR"), Some("ADU"), Some("LIV"))
        );
        // An empty `branchcode` is "any", and an empty value is kept where it may be blank.
        assert_eq!(plan.rules[3].branch, None);
        assert_eq!(plan.rules[2].value, "");
        assert_eq!(
            plan.rules_left,
            vec![
                (4, RuleLeftover::UnknownKind),
                (5, RuleLeftover::OutOfScope),
                (6, RuleLeftover::BadValue),
                (7, RuleLeftover::BadValue),
                (8, RuleLeftover::Incomplete),
                (10, RuleLeftover::Empty),
            ]
        );
        assert_eq!(
            plan.rule_item_types(),
            std::collections::BTreeSet::from(["LIV".to_owned()])
        );
    }

    fn values(rules: &[KohaRule]) -> Vec<(u64, &str)> {
        rules
            .iter()
            .map(|rule| (rule.id, rule.value.as_str()))
            .collect()
    }

    #[test]
    fn fine_values_come_only_when_koha_charges_them() {
        let rows = "(1,NULL,NULL,NULL,'fine','0.50'),(2,'CTR',NULL,NULL,'fine',''),\
                    (3,NULL,'ADU',NULL,'fine','0.00'),(4,NULL,NULL,NULL,'finedays','2'),\
                    (5,NULL,NULL,NULL,'chargeperiod','1')";
        // Koha's default is `off`, and `test` charges nothing either.
        for preferences in [
            "('LibraryName','Fictional')",
            "('finesMode','off')",
            "('finesMode','test')",
        ] {
            let plan = plan_with_preferences(preferences, rows);
            assert_eq!(values(&plan.fines_off), [(1, "0.50")], "{preferences}");
            assert_eq!(
                values(&plan.rules),
                [(2, ""), (3, "0.00"), (4, "2"), (5, "1")]
            );
        }
        let plan = plan_with_preferences("('finesMode','production')", rows);
        assert_eq!(plan.fines_off, []);
        assert_eq!(plan.rules.len(), 5);
    }

    #[test]
    fn a_preference_answers_where_no_rule_has_a_value() {
        let preferences = "('useDaysMode','Datedue'),('ReservesMaxPickUpDelay','3')";
        let rows = "(1,'CTR',NULL,NULL,'daysmode',''),(2,'NRT',NULL,NULL,'daysmode','Days'),\
                    (3,NULL,NULL,NULL,'holds_pickup_period','5')";
        let plan = plan_with_preferences(preferences, rows);
        // The blank rule of a branch reads the preference too; a value stays.
        assert_eq!(values(&plan.rules), [(1, "Datedue"), (2, "Days"), (3, "5")]);
        let made: Vec<_> = plan
            .rules_of_preferences
            .iter()
            .map(|rule| (rule.name.as_str(), rule.value.as_str(), rule.branch.clone()))
            .collect();
        assert_eq!(made, [("daysmode", "Datedue", None)]);
        assert_eq!(plan.rules_batch().rules.len(), 4);
        // At Koha's default the Elzevir answers the same without a rule.
        let plan = plan_with_preferences(
            "('useDaysMode','Calendar'),('ReservesMaxPickUpDelay','7')",
            "(1,'CTR',NULL,NULL,'daysmode','')",
        );
        assert_eq!(values(&plan.rules), [(1, "")]);
        assert_eq!(plan.rules_of_preferences, []);
    }

    /// Koha's answers on the oracle (`tools/koha-parity/rules_by_preference.pl`) are the
    /// ones of the rules the switch writes, resolved without the preference.
    #[test]
    fn the_rules_answer_as_koha_does_with_the_preference() {
        use elzevir_domain::checkout::loan_rule;
        use elzevir_domain::circulation_rules::{CirculationRule, effective_rule};
        use elzevir_domain::due_date::DaysMode;
        use elzevir_domain::hold::pickup_days;

        let recorded = include_str!("../../tests/data/koha-rules-by-preference-oracle.tsv");
        let mut cases = 0;
        for line in recorded.lines().filter(|line| !line.starts_with('#')) {
            let [preference, value, general, branch, answer] =
                line.split('\t').collect::<Vec<_>>()[..]
            else {
                panic!("{line}");
            };
            let name = match (preference, branch) {
                ("useDaysMode", _) => "daysmode",
                ("ReservesMaxPickUpDelay", _) => "holds_pickup_period",
                (_, "finedays 2") => "finedays",
                _ => "fine",
            };
            let rows: Vec<String> = [("NULL", general), ("'CTR'", branch)]
                .iter()
                .enumerate()
                .filter(|(_, (_, rule))| *rule != "-")
                .map(|(at, (scope, rule))| {
                    let rule = rule.trim_start_matches("finedays ").replace("blank", "");
                    format!("({},{scope},NULL,NULL,'{name}','{rule}')", at + 1)
                })
                .chain(["(9,NULL,NULL,NULL,'issuelength','7')".to_owned()])
                .collect();
            let plan =
                plan_with_preferences(&format!("('{preference}','{value}')"), &rows.join(","));
            let rules: Vec<CirculationRule> = plan
                .rules_batch()
                .rules
                .iter()
                .map(|rule| CirculationRule {
                    kind: RuleKind::from_koha_name(&rule.name).unwrap(),
                    scope: shape(rule),
                    value: rule.value.clone(),
                })
                .collect();
            let at = RuleScopeKey {
                branch: Some(BranchId(0)),
                ..RuleScopeKey::default()
            };
            match name {
                "daysmode" => assert_eq!(
                    loan_rule(&rules, &at, "Calendar").days_mode,
                    DaysMode::from_koha(answer),
                    "{line}"
                ),
                "holds_pickup_period" => {
                    assert_eq!(pickup_days(&rules, &at).to_string(), answer, "{line}");
                }
                // The suspension by days is the same in the three modes.
                "finedays" => assert_eq!(
                    effective_rule(&rules, RuleKind::Finedays, &at)
                        .unwrap()
                        .value,
                    "2",
                    "{line}"
                ),
                _ => assert_eq!(
                    effective_rule(&rules, RuleKind::Fine, &at).is_some(),
                    answer != "0.00",
                    "{line}"
                ),
            }
            cases += 1;
        }
        assert_eq!(cases, 36);
    }

    /// The fee of a category becomes the rule of that category, to the cent; none and zero
    /// become nothing.
    #[test]
    fn the_enrolment_fees_of_the_categories_become_rules() {
        let dump = include_str!("../../tests/data/koha-patrons.sql");
        let dump = dump
            .replace("NULL,0.000000,'A'", "NULL,12.340000,'A'")
            .replace("'2027-12-31',NULL,'C'", "'2027-12-31',0.000000,'C'");
        let plan = super::super::plan(
            dump.as_bytes(),
            jiff::civil::date(2026, 11, 27),
            &jiff::tz::TimeZone::UTC,
        )
        .unwrap();
        let fees: Vec<_> = plan
            .rules_of_categories
            .iter()
            .map(|rule| (rule.category.as_deref(), &*rule.name, &*rule.value))
            .collect();
        assert_eq!(fees, [(Some("ADU"), "enrolment_fee", "12.34")]);
        assert!(
            plan.rules_batch()
                .rules
                .contains(&plan.rules_of_categories[0])
        );
    }
}
