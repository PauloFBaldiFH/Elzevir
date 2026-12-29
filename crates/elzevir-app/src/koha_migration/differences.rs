// SPDX-License-Identifier: GPL-3.0-or-later
//! Where the dump says something the Elzevir has no place for yet, and how many it reaches,
//! so that the report of the switch says it in plain words
//! (docs/specs/migration/koha-cutover.md, item 11c).

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;

use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};

/// An item type that others are under, whose limit of loans counted them all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummedType {
    /// `description` of the type.
    pub name: String,
    /// The `description` of each type under it.
    pub under: Vec<String>,
}

/// What the Elzevir does not do as Koha did, with how many.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Differences {
    /// The names of the restriction types Koha lifts when the patron pays
    /// (`restriction_types.lift_after_payment`).
    pub lifted_by_payment: Vec<String>,
    /// The patrons with a restriction of those types still holding.
    pub patrons_lifted_by_payment: usize,
    /// The types whose limit of loans counted the types under them (`parent_type`).
    pub summed_types: Vec<SummedType>,
    /// The `id` of the rules that only said that limit: no Item has the type itself.
    pub summed_rules: BTreeSet<u64>,
    /// Holds for one item type that came for the only Item of that type.
    pub holds_of_type_to_item: usize,
    /// Holds for one item type that take any Item here.
    pub holds_of_type: usize,
    /// Holds Koha always keeps last (`lowestPriority`).
    pub holds_always_last: usize,
    /// The names of the kinds of debt that do not count to the limit
    /// (`account_debit_types.restricts_checkouts`).
    pub debts_not_counted: Vec<String>,
    /// The patrons who owe something of those kinds.
    pub patrons_debts_not_counted: usize,
    /// The names of the branches where no hold is picked up (`pickup_location`).
    pub branches_without_pickup: Vec<String>,
}

/// The rules that count loans (`C4::Circulation::TooMany`).
const LOAN_LIMITS: [&str; 2] = ["maxissueqty", "maxonsiteissueqty"];

fn is_on(row: &Row, column: &str) -> bool {
    text(row, column).is_some_and(|value| value != "0")
}

fn named(row: &Row, name: &str, code: &str) -> Option<String> {
    text(row, name).or_else(|| text(row, code))
}

/// Reads the differences, after the rules and the holds.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, today: Date, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    plan.count_marks();
    let mut found = std::mem::take(&mut plan.differences);
    lifted_by_payment(
        (rows(Table::RestrictionTypes), rows(Table::Debarments)),
        today,
        &mut found,
    );
    summed_types(
        (rows(Table::ItemTypes), rows(Table::Items)),
        plan,
        &mut found,
    );
    debts_not_counted(
        (rows(Table::DebitTypes), rows(Table::AccountLines)),
        &mut found,
    );
    found.holds_always_last = rows(Table::Reserves)
        .iter()
        .filter(|row| is_on(row, "lowestpriority"))
        .count();
    found.branches_without_pickup = rows(Table::Branches)
        .iter()
        .filter(|row| text(row, "pickup_location").as_deref() == Some("0"))
        .filter_map(|row| named(row, "branchname", "branchcode"))
        .collect();
    plan.differences = found;
}

/// Koha: `Koha::Patron::Debarments::del_restrictions_after_payment`
fn lifted_by_payment((types, placed): (&[Row], &[Row]), today: Date, found: &mut Differences) {
    let lifted: BTreeMap<String, String> = types
        .iter()
        .filter(|row| is_on(row, "lift_after_payment"))
        .filter_map(|row| Some((text(row, "code")?, named(row, "display_text", "code")?)))
        .collect();
    if lifted.is_empty() {
        return;
    }
    let mut used = BTreeSet::new();
    let mut patrons = BTreeSet::new();
    for row in placed {
        let ended = date(text(row, "expiration").as_deref()).is_some_and(|expires| expires < today);
        if let Some(name) = text(row, "type").and_then(|code| lifted.get(&code))
            && !ended
        {
            used.insert(name.clone());
            patrons.extend(number(text(row, "borrowernumber").as_deref()));
        }
    }
    found.lifted_by_payment = used.into_iter().collect();
    found.patrons_lifted_by_payment = patrons.len();
}

/// Koha: `C4::Circulation::TooMany`, with the rule of the parent type
fn summed_types((types, items): (&[Row], &[Row]), plan: &KohaPlan, found: &mut Differences) {
    let mut under: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in types {
        if let (Some(parent), Some(name)) = (
            text(row, "parent_type"),
            named(row, "description", "itemtype"),
        ) {
            under.entry(parent).or_default().push(name);
        }
    }
    let limits = || {
        plan.rules
            .iter()
            .filter(|rule| LOAN_LIMITS.contains(&rule.name.as_str()))
    };
    under.retain(|parent, _| limits().any(|rule| rule.item_type.as_ref() == Some(parent)));
    if under.is_empty() {
        return;
    }
    let with_items: BTreeSet<String> = items.iter().filter_map(|row| text(row, "itype")).collect();
    found.summed_rules = limits()
        .filter(|rule| {
            rule.item_type
                .as_ref()
                .is_some_and(|kind| under.contains_key(kind) && !with_items.contains(kind))
        })
        .map(|rule| rule.id)
        .collect();
    found.summed_types = types
        .iter()
        .filter_map(|row| {
            let under = under.remove(&text(row, "itemtype")?)?;
            Some(SummedType {
                name: named(row, "description", "itemtype")?,
                under,
            })
        })
        .collect();
}

/// Koha: `Koha::Account::non_issues_charges`
fn debts_not_counted((types, lines): (&[Row], &[Row]), found: &mut Differences) {
    let spared: BTreeMap<String, String> = types
        .iter()
        .filter(|row| text(row, "restricts_checkouts").as_deref() == Some("0"))
        .filter_map(|row| Some((text(row, "code")?, named(row, "description", "code")?)))
        .collect();
    let mut used = BTreeSet::new();
    let mut patrons = BTreeSet::new();
    for row in lines {
        let owed = super::accounts::cents(text(row, "amountoutstanding").as_deref())
            .is_some_and(|(amount, _)| amount.0 > 0);
        if let Some(name) = text(row, "debit_type_code").and_then(|code| spared.get(&code))
            && owed
        {
            used.insert(name.clone());
            patrons.extend(number(text(row, "borrowernumber").as_deref()));
        }
    }
    found.debts_not_counted = used.into_iter().collect();
    found.patrons_debts_not_counted = patrons.len();
}

/// The only Item of each type each record has: the one a hold for that type can take.
pub(super) struct OnlyItems(BTreeMap<(u64, String), Option<u64>>);

impl OnlyItems {
    /// Reads the Items of the records that have a hold for one type. An Item without a type
    /// of its own has its record's, which is not here: it leaves the record out.
    pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>) -> Self {
        let rows = |table| tables.get(&table).into_iter().flatten();
        let asked: BTreeSet<u64> = rows(Table::Reserves)
            .filter(|row| text(row, "itemtype").is_some())
            .filter_map(|row| number(text(row, "biblionumber").as_deref()))
            .collect();
        let mut only = BTreeMap::new();
        if asked.is_empty() {
            return Self(only);
        }
        let mut unknown = BTreeSet::new();
        for row in rows(Table::Items) {
            let Some(record) = number(text(row, "biblionumber").as_deref())
                .filter(|record| asked.contains(record))
            else {
                continue;
            };
            let Some(kind) = text(row, "itype") else {
                unknown.insert(record);
                continue;
            };
            let item = number(text(row, "itemnumber").as_deref());
            only.entry((record, kind))
                .and_modify(|found| *found = None)
                .or_insert(item);
        }
        only.retain(|(record, _), _| !unknown.contains(record));
        Self(only)
    }

    /// The `itemnumber` of the only Item of `kind` in `record`.
    pub(super) fn of(&self, record: u64, kind: &str) -> Option<u64> {
        *self.0.get(&(record, kind.to_owned()))?
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;
    use crate::koha_migration::plan;

    /// A fictional Koha with each case.
    fn read(sql: &str) -> KohaPlan {
        let dump = format!(
            "CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), \
             `surname` text, `branchcode` varchar(10), `categorycode` varchar(10));\n\
             INSERT INTO `borrowers` VALUES (1,'A1','Um','CTR','ADU'),(2,'A2','Dois','CTR','ADU');\n\
             CREATE TABLE `categories` (`categorycode` varchar(10), `description` text);\n\
             INSERT INTO `categories` VALUES ('ADU','Adulto');\n{sql}"
        );
        plan(
            dump.as_bytes(),
            jiff::civil::date(2026, 12, 28),
            &TimeZone::UTC,
        )
        .unwrap()
    }

    const BRANCHES: &str = "CREATE TABLE `branches` (`branchcode` varchar(10), `branchname` text, \
        `pickup_location` tinyint);\n\
        INSERT INTO `branches` VALUES ('CTR','Central',1),('DEP','Depósito',0);\n";

    #[test]
    fn a_restriction_koha_lifts_on_payment_is_counted_while_it_holds() {
        let plan = read(&format!(
            "{BRANCHES}CREATE TABLE `restriction_types` (`code` varchar(50), `display_text` text, \
             `is_system` tinyint, `lift_after_payment` tinyint, `fee_limit` decimal(28,6));\n\
             INSERT INTO `restriction_types` VALUES ('MANUAL','Manual',0,0,NULL),\
             ('DIV','Dívida',0,1,5.000000),('OUT','Outra',0,1,NULL);\n\
             CREATE TABLE `borrower_debarments` (`borrowernumber` int, `type` varchar(50), \
             `expiration` date, `created` timestamp, `comment` text);\n\
             INSERT INTO `borrower_debarments` VALUES (1,'DIV',NULL,NULL,'a'),(1,'DIV',NULL,NULL,'b'),\
             (2,'DIV','2026-12-01',NULL,NULL),(2,'MANUAL',NULL,NULL,NULL);\n"
        ));
        assert_eq!(plan.differences.lifted_by_payment, ["Dívida"]);
        assert_eq!(plan.differences.patrons_lifted_by_payment, 1);
        assert_eq!(plan.differences.branches_without_pickup, ["Depósito"]);
    }

    #[test]
    fn a_limit_that_counted_the_types_under_it_is_told() {
        let rules = |items: &str| {
            read(&format!(
                "{BRANCHES}CREATE TABLE `itemtypes` (`itemtype` varchar(10), \
                 `parent_type` varchar(10), `description` text);\n\
                 INSERT INTO `itemtypes` VALUES ('MID',NULL,'Mídia'),('DVD','MID','DVD'),\
                 ('CD','MID','CD'),('LIV',NULL,'Livros'),('ROM','LIV','Romance');\n\
                 CREATE TABLE `items` (`itemnumber` int, `itype` varchar(10));\n\
                 INSERT INTO `items` VALUES {items};\n\
                 CREATE TABLE `circulation_rules` (`id` int, `branchcode` varchar(10), \
                 `categorycode` varchar(10), `itemtype` varchar(10), `rule_name` varchar(32), \
                 `rule_value` varchar(32));\n\
                 INSERT INTO `circulation_rules` VALUES (16,NULL,'ADU','MID','maxissueqty','1'),\
                 (17,NULL,NULL,'DVD','maxissueqty','3'),(18,NULL,NULL,'MID','issuelength','7'),\
                 (19,NULL,NULL,'LIV','issuelength','14');\n"
            ))
            .differences
        };
        let none_of_its_own = rules("(1,'DVD'),(2,'LIV')");
        assert_eq!(
            none_of_its_own.summed_types,
            [SummedType {
                name: "Mídia".to_owned(),
                under: vec!["DVD".to_owned(), "CD".to_owned()],
            }]
        );
        assert_eq!(none_of_its_own.summed_rules, BTreeSet::from([16]));
        // With Items of the type itself, the rule still limits those.
        let some = rules("(1,'DVD'),(2,'MID')");
        assert_eq!(some.summed_types.len(), 1);
        assert!(some.summed_rules.is_empty());
    }

    #[test]
    fn a_debt_that_does_not_count_to_the_limit_is_told_only_when_owed() {
        let plan = read(&format!(
            "{BRANCHES}CREATE TABLE `account_debit_types` (`code` varchar(80), `description` text, \
             `restricts_checkouts` tinyint);\n\
             INSERT INTO `account_debit_types` VALUES ('COP','Cópias',0),('OVERDUE','Multa',1),\
             ('BRI','Brinde',0);\n\
             CREATE TABLE `accountlines` (`accountlines_id` int, `borrowernumber` int, \
             `date` timestamp, `amount` decimal(28,6), `debit_type_code` varchar(80), \
             `amountoutstanding` decimal(28,6), `timestamp` timestamp);\n\
             INSERT INTO `accountlines` VALUES \
             (1,1,'2026-12-01 10:00:00',12.000000,'COP',12.000000,'2026-12-01 10:00:00'),\
             (2,2,'2026-12-01 10:00:00',5.000000,'BRI',0.000000,'2026-12-01 10:00:00'),\
             (3,2,'2026-12-01 10:00:00',5.000000,'OVERDUE',5.000000,'2026-12-01 10:00:00');\n"
        ));
        assert_eq!(plan.differences.debts_not_counted, ["Cópias"]);
        assert_eq!(plan.differences.patrons_debts_not_counted, 1);
    }

    #[test]
    fn a_hold_for_one_type_goes_to_its_only_item() {
        let plan = read(&format!(
            "{BRANCHES}CREATE TABLE `items` (`itemnumber` int, `biblionumber` int, \
             `barcode` varchar(20), `itype` varchar(10));\n\
             INSERT INTO `items` VALUES (10,1,'B10','LIV'),(11,1,'B11','DVD'),\
             (20,2,'B20','DVD'),(21,2,'B21','DVD'),(30,3,'B30','DVD'),(31,3,'B31',NULL);\n\
             CREATE TABLE `reserves` (`reserve_id` int, `borrowernumber` int, `reservedate` date, \
             `biblionumber` int, `branchcode` varchar(10), `priority` smallint, `found` varchar(1), \
             `itemnumber` int, `lowestPriority` tinyint, `itemtype` varchar(10));\n\
             INSERT INTO `reserves` VALUES \
             (1,1,'2026-12-01',1,'CTR',1,NULL,NULL,0,'DVD'),\
             (2,1,'2026-12-01',2,'CTR',1,NULL,NULL,1,'DVD'),\
             (3,2,'2026-12-01',3,'CTR',1,NULL,NULL,0,'DVD'),\
             (4,2,'2026-12-01',1,'CTR',2,NULL,NULL,0,NULL),\
             (5,2,'2026-12-01',2,'CTR',2,NULL,20,0,'DVD');\n"
        ));
        let asked: Vec<_> = plan
            .holds
            .iter()
            .map(|hold| {
                (
                    hold.reserve_id,
                    hold.item.as_ref().map(|item| item.itemnumber),
                    hold.item_level,
                )
            })
            .collect();
        assert_eq!(
            asked,
            [
                (1, Some(11), true),
                (4, None, false),
                (2, None, false),
                (5, Some(20), false),
                (3, None, false),
            ]
        );
        assert_eq!(plan.differences.holds_of_type_to_item, 1);
        assert_eq!(plan.differences.holds_of_type, 2);
        assert_eq!(plan.differences.holds_always_last, 1);
    }
}
