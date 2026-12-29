// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::notice::NoticeLevel::{First, Second, Third};

use super::*;

/// A fictional library with two branches, two categories that ask for overdue notices and
/// one that does not, and these rows of the two tables of overdue notices.
fn plan_with(rules: &str, methods: &str) -> KohaPlan {
    let dump = format!(
        "CREATE TABLE `borrowers` (`borrowernumber` int);\n\
         CREATE TABLE `branches` (`branchcode` varchar(10));\n\
         INSERT INTO `branches` VALUES ('CTR'),('NRT');\n\
         CREATE TABLE `categories` (`categorycode` varchar(10), `overduenoticerequired` int);\n\
         INSERT INTO `categories` VALUES ('ADU',1),('EST',1),('INS',0),('VIS',NULL);\n\
         CREATE TABLE `overduerules` (`overduerules_id` int, `branchcode` varchar(10), \
         `categorycode` varchar(10), `delay1` int, `letter1` varchar(20), `debarred1` int, \
         `delay2` int, `letter2` varchar(20), `debarred2` int, `delay3` int, \
         `letter3` varchar(20), `debarred3` int);\n\
         INSERT INTO `overduerules` VALUES {rules};\n\
         CREATE TABLE `overduerules_transport_types` (`id` int, `letternumber` int, \
         `message_transport_type` varchar(20), `overduerules_id` int);\n\
         INSERT INTO `overduerules_transport_types` VALUES {methods};\n"
    );
    let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
    super::super::plan(dump.as_bytes(), jiff::civil::date(2026, 12, 3), &zone).unwrap()
}

fn level(level: NoticeLevel, delay: u16, by: &str, restrict: bool) -> OverdueLevel {
    OverdueLevel {
        level,
        delay,
        transports: Transports {
            email: by.contains("email"),
            print: by.contains("print"),
        },
        restrict,
    }
}

fn rule(
    id: u64,
    branch: Option<&str>,
    category: &str,
    levels: Vec<OverdueLevel>,
) -> KohaOverdueRule {
    KohaOverdueRule {
        id,
        branch: branch.map(str::to_owned),
        category: category.to_owned(),
        levels,
    }
}

#[test]
fn a_row_comes_with_its_days_methods_and_restrictions() {
    let plan = plan_with(
        "(1,'','ADU',7,'ODUE',0,15,'ODUE2',0,30,'ODUE3',1),\
         (2,'CTR','ADU',3,'ODUE',0,NULL,NULL,0,20,'FINAL',1),\
         (3,'','EST',5,'ODUE',0,10,'',1,NULL,'ODUE3',0)",
        "(1,1,'email',1),(2,2,'email',1),(3,2,'print',1),(4,3,'print',1),(5,1,'sms',2),\
         (6,1,'email',3)",
    );
    assert_eq!(
        plan.overdue_rules,
        [
            rule(
                1,
                None,
                "ADU",
                vec![
                    level(First, 7, "email", false),
                    level(Second, 15, "email print", false),
                    level(Third, 30, "print", true),
                ]
            ),
            // The third level has no method of its own, so it takes the one of any branch.
            rule(
                2,
                Some("CTR"),
                "ADU",
                vec![level(First, 3, "", false), level(Third, 20, "print", true)]
            ),
            // A level without a letter does nothing in Koha, not even restrict.
            rule(3, None, "EST", vec![level(First, 5, "email", false)]),
        ]
    );
    assert_eq!(plan.overdue_read.left, []);
    assert_eq!(plan.overdue_read.by_phone, [(2, First)]);
    assert_eq!(
        plan.overdue_read.letters,
        BTreeSet::from([
            (First, "ODUE".to_owned()),
            (Second, "ODUE2".to_owned()),
            (Third, "FINAL".to_owned()),
            (Third, "ODUE3".to_owned()),
        ])
    );
    let batch = plan.rules_batch();
    assert_eq!(batch.overdue_rules, plan.overdue_rules);
    assert_eq!(batch.notified_by_koha, Some(jiff::civil::date(2026, 12, 3)));
}

#[test]
fn a_row_koha_sends_nothing_by_stays_with_the_reason() {
    let plan = plan_with(
        "(1,'','INS',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),\
         (2,'','VIS',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),\
         (3,'','ADU',NULL,NULL,0,7,'ODUE',0,NULL,NULL,0),\
         (4,'LUA','ADU',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),\
         (5,'','OLD',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),\
         (6,'','',7,'ODUE',1,NULL,NULL,0,NULL,NULL,0),\
         (7,'NRT','ADU',7,NULL,1,NULL,NULL,0,NULL,NULL,0),\
         (8,'NRT','EST',7,'ODUE',0,7,'ODUE2',0,NULL,NULL,0),\
         (9,'CTR','EST',0,'ODUE',0,NULL,NULL,0,NULL,NULL,0)",
        "(1,1,'email',1)",
    );
    assert_eq!(plan.overdue_rules, []);
    assert_eq!(
        plan.overdue_read.left,
        [
            (1, OverdueLeftover::CategoryWithoutNotices),
            (2, OverdueLeftover::CategoryWithoutNotices),
            (3, OverdueLeftover::NoFirstDelay),
            (4, OverdueLeftover::UnknownBranch),
            (5, OverdueLeftover::UnknownCategory),
            (6, OverdueLeftover::NoCategory),
            (7, OverdueLeftover::NoLevel),
            (8, OverdueLeftover::Days),
            (9, OverdueLeftover::Days),
        ]
    );
    // The day is Koha's all the same, for its other daily runs (koha-cutover.md, item 7h).
    assert_eq!(
        plan.rules_batch().notified_by_koha,
        Some(jiff::civil::date(2026, 12, 3))
    );
}

#[test]
fn a_branch_with_only_rows_that_stay_does_not_take_the_rules_of_any_branch() {
    let plan = plan_with(
        "(1,'','ADU',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),\
         (2,'CTR','INS',7,'ODUE',0,NULL,NULL,0,NULL,NULL,0),\
         (3,'NRT','EST',NULL,NULL,0,7,'ODUE',0,NULL,NULL,0)",
        "(1,1,'email',1)",
    );
    // `NRT` has no row Koha reads, so it uses the rules of any branch there too.
    assert_eq!(plan.overdue_read.silent, [2]);
    assert_eq!(
        plan.overdue_rules,
        [
            rule(1, None, "ADU", vec![level(First, 7, "email", false)]),
            rule(2, Some("CTR"), "INS", vec![level(First, 1, "", false)]),
        ]
    );
    assert_eq!(
        plan.overdue_read.left,
        [
            (2, OverdueLeftover::CategoryWithoutNotices),
            (3, OverdueLeftover::NoFirstDelay),
        ]
    );
}

#[test]
fn a_dump_without_the_tables_brings_no_rule() {
    let zone = jiff::tz::TimeZone::get("America/Sao_Paulo").unwrap();
    let plan = super::super::plan(
        &include_bytes!("../../../tests/data/koha-patrons.sql")[..],
        jiff::civil::date(2026, 12, 3),
        &zone,
    )
    .unwrap();
    assert_eq!(plan.overdue_rules, []);
    assert_eq!(plan.overdue_read, OverdueRulesRead::default());
}
