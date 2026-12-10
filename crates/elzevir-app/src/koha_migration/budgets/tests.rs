// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's budgets and funds read from a dump (budgets.md, item 22), with fictional
//! budgets, funds and staff.

use jiff::civil::date;
use jiff::tz::TimeZone;

use super::*;
use crate::koha_migration::plan;

const DUMP: &str = "
CREATE TABLE `borrowers` (`borrowernumber` int, `cardnumber` varchar(32), `surname` text,
  `branchcode` varchar(10), `categorycode` varchar(10), `flags` int, `userid` varchar(75));
INSERT INTO `borrowers` VALUES (7,'X1','Fictícia','CTR','ADU',1,'compras'),
  (8,'X2','Leitora','CTR','ADU',NULL,'leitora');
CREATE TABLE `aqbudgetperiods` (`budget_period_id` int, `budget_period_startdate` date,
  `budget_period_enddate` date, `budget_period_active` tinyint(1),
  `budget_period_description` longtext, `budget_period_total` decimal(28,6),
  `budget_period_locked` tinyint(1), `sort1_authcat` varchar(10), `sort2_authcat` varchar(10));
INSERT INTO `aqbudgetperiods` VALUES
  (1,'2027-01-01','2027-12-31',1,'Livros 2027',1000.000000,0,'A',NULL),
  (2,'2026-01-01','2026-12-31',0,NULL,NULL,1,NULL,NULL),
  (3,'2027-12-31','2027-01-01',0,'Ao contrário',NULL,0,NULL,NULL),
  (4,'0000-00-00','2027-12-31',0,'Sem início',NULL,0,NULL,NULL),
  (5,'2028-01-01','2028-12-31',0,'Total negativo',-5.000000,0,NULL,NULL);
CREATE TABLE `aqbudgets` (`budget_id` int, `budget_parent_id` int, `budget_code` varchar(30),
  `budget_name` varchar(80), `budget_branchcode` varchar(10), `budget_amount` decimal(28,6),
  `budget_encumb` decimal(28,6), `budget_expend` decimal(28,6), `budget_notes` longtext,
  `timestamp` timestamp, `budget_period_id` int, `sort1_authcat` varchar(80),
  `sort2_authcat` varchar(80), `budget_owner_id` int, `budget_permission` int(1));
INSERT INTO `aqbudgets` VALUES
  (10,NULL,'LIV','Livros','CTR',600.000000,90.125000,550.000000,'Compras gerais',
   '2027-01-02 10:00:00',1,NULL,NULL,7,2),
  (11,10,'liv-inf','Infantis',NULL,700.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,8,3),
  (12,10,'LIV-INF','Repetido',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (13,12,'SOB','Sob o repetido',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (14,99,'ORF','Sem pai',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (15,20,'FORA','Pai em outro',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (16,NULL,NULL,NULL,NULL,50.000000,0.000000,-3.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (17,NULL,'NEG','Negativo',NULL,-1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (18,19,'LA','Laço A',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (19,18,'LB','Laço B',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0),
  (20,NULL,'REV','Revistas',NULL,10.123456,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',2,'B',NULL,NULL,1),
  (21,NULL,'X','Orçamento ao contrário',NULL,1.000000,0.000000,0.000000,NULL,
   '2027-01-02 10:00:00',3,NULL,NULL,NULL,0),
  (22,NULL,'PER','Periódicos',NULL,500.000000,2000.000000,0.000000,NULL,
   '2027-01-02 10:00:00',1,NULL,NULL,NULL,0);
CREATE TABLE `aqbudgetborrowers` (`budget_id` int, `borrowernumber` int);
INSERT INTO `aqbudgetborrowers` VALUES (11,7),(11,8),(10,7);
CREATE TABLE `aqbudgets_planning` (`plan_id` int, `budget_id` int, `estimated_amount` decimal(28,6));
INSERT INTO `aqbudgets_planning` VALUES (1,10,5.000000),(2,10,6.000000);
";

fn read(dump: &str) -> (KohaBudgetsBatch, BudgetsRead) {
    plan(
        dump.as_bytes(),
        date(2026, 12, 7),
        &TimeZone::get("America/Sao_Paulo").unwrap(),
    )
    .unwrap()
    .budgets_batch()
}

fn units(units: i64) -> Amount {
    Amount::from_millionths(units * 1_000_000).unwrap()
}

#[test]
fn budgets_come_with_their_days_total_and_flags() {
    let (batch, read) = read(DUMP);
    let ids: Vec<u64> = batch.budgets.iter().map(|budget| budget.koha_id).collect();
    assert_eq!(ids, [1, 2, 5]);
    let first = &batch.budgets[0].budget;
    assert_eq!(first.description, "Livros 2027");
    assert_eq!(first.total, Some(units(1_000)));
    assert!(first.active && !first.locked);
    let second = &batch.budgets[1].budget;
    assert_eq!(second.description, "2026-01-01 – 2026-12-31");
    assert_eq!(
        (second.total, second.active, second.locked),
        (None, false, true)
    );
    assert_eq!(batch.budgets[2].budget.total, None);
    assert_eq!(
        read.budgets_left,
        [
            (3, BudgetLeftOut::LastBeforeFirst),
            (4, BudgetLeftOut::NoDays)
        ]
    );
    assert_eq!((read.described_by_days, read.totals_dropped), (1, 1));
    assert_eq!((read.sorted, read.planning), (2, 2));
}

#[test]
fn funds_come_parents_first_with_their_staff() {
    let (batch, read) = read(DUMP);
    let funds = &batch.budgets[0].funds;
    let ids: Vec<u64> = funds.iter().map(|fund| fund.koha_id).collect();
    assert_eq!(ids, [10, 11, 16, 22]);
    let books = &funds[0];
    assert_eq!(books.fund.code.as_str(), "LIV");
    assert_eq!(books.branch.as_deref(), Some("CTR"));
    assert_eq!(books.fund.access, FundAccess::OwnerUsersBranch);
    assert_eq!(
        books.fund.warn_percent,
        Percent::from_hundredths(9_013).ok()
    );
    assert_eq!(books.fund.warn_amount, Some(units(550)));
    assert_eq!(books.fund.notes, "Compras gerais");
    assert_eq!(books.owner.as_deref(), Some("compras"));
    let children = &funds[1];
    assert_eq!(children.parent, Some(10));
    assert_eq!(children.owner, None);
    assert_eq!(children.users, BTreeSet::from(["compras".to_owned()]));
    assert_eq!(children.fund.access, FundAccess::OwnerUsers);
    assert_eq!(read.staff_missing, 2);
    let unnamed = &funds[2].fund;
    assert_eq!((unnamed.code.as_str(), unnamed.name.as_str()), ("16", "16"));
    assert_eq!(unnamed.warn_amount, None);
    assert_eq!((read.coded_by_number, read.named_by_code), (1, 1));
    assert_eq!(funds[3].fund.warn_percent, None);
    assert_eq!((read.thresholds_dropped, read.percents_rounded), (2, 1));
    let magazines = &batch.budgets[1].funds[0].fund;
    assert_eq!(magazines.allocated.millionths(), 10_123_456);
    assert_eq!(magazines.access, FundAccess::Owner);
}

#[test]
fn funds_that_break_the_tree_are_left_out_with_those_under_them() {
    let (_, read) = read(DUMP);
    assert_eq!(
        read.funds_left,
        [
            (12, FundLeftOut::CodeTwice),
            (13, FundLeftOut::UnderLeftOut(12)),
            (14, FundLeftOut::NoParent),
            (15, FundLeftOut::ParentElsewhere),
            (17, FundLeftOut::BadAmount),
            (18, FundLeftOut::Loop),
            (19, FundLeftOut::Loop),
            (21, FundLeftOut::NoBudget),
        ]
    );
}

#[test]
fn amounts_given_beyond_the_rule_come_as_koha_had_them() {
    let (batch, read) = read(DUMP);
    assert_eq!(batch.budgets[0].funds[1].fund.allocated, units(700));
    assert_eq!(read.over_given_funds, [10]);
    assert_eq!(read.over_given_budgets, [1]);
}

#[test]
fn long_texts_are_cut_and_counted() {
    let row = KohaBudgetRow {
        id: 1,
        first_day: Some(date(2027, 1, 1)),
        last_day: Some(date(2027, 12, 31)),
        description: Some("d".repeat(MAX_DESCRIPTION + 1)),
        ..KohaBudgetRow::default()
    };
    let fund = KohaFundRow {
        id: 2,
        budget: Some(1),
        code: Some("C".to_owned()),
        name: Some("Fundo".to_owned()),
        notes: Some("n".repeat(MAX_NOTES + 1)),
        ..KohaFundRow::default()
    };
    let plan = KohaPlan {
        budgets: vec![row],
        funds: vec![fund],
        ..KohaPlan::default()
    };
    let (batch, read) = plan.budgets_batch();
    assert_eq!(
        batch.budgets[0].budget.description.chars().count(),
        MAX_DESCRIPTION
    );
    assert_eq!(
        batch.budgets[0].funds[0].fund.notes.chars().count(),
        MAX_NOTES
    );
    assert_eq!((read.descriptions_cut, read.notes_cut), (1, 1));
}

#[test]
fn percentages_round_to_the_hundredth() {
    let mut read = BudgetsRead::default();
    assert_eq!(
        percent("12.345000", &mut read),
        Percent::from_hundredths(1_235).ok()
    );
    assert_eq!(
        percent("12.344999", &mut read),
        Percent::from_hundredths(1_234).ok()
    );
    assert_eq!(percent("0.000000", &mut read), None);
    assert_eq!(percent("0.004000", &mut read), None);
    assert_eq!(percent("abc", &mut read), None);
    assert_eq!(
        percent("1000.000000", &mut read),
        Percent::from_hundredths(100_000).ok()
    );
    assert_eq!((read.percents_rounded, read.thresholds_dropped), (3, 1));
}
