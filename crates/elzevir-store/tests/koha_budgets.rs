// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's budgets and funds written by the switch (docs/specs/acquisitions/budgets.md,
//! item 22), with fictional rows.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::budgets::{BudgetCommand, BudgetOutput, Budgets};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaPlan, plan};
use elzevir_app::koha_verify::{Table, TableCheck, Unexplained, budgets, funds};
use elzevir_app::patrons::PatronCommand;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::{FundAccess, Percent};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;
use jiff::tz::TimeZone;
use rusqlite::Connection;

const PATRONS: &str = include_str!("../../elzevir-app/tests/data/koha-patrons.sql");

/// Budget 1 with fund 10 at branch `CTR`, owned by staff `escola` (borrower 2) and used
/// by `escola` and the reader `ana` (borrower 1, no staff account); fund 11 under it at
/// branch `ZZZ`, which the library does not have, given more than its parent; budget 2
/// without funds and without a description.
const BUDGETS: &str = "
CREATE TABLE `aqbudgetperiods` (`budget_period_id` int, `budget_period_startdate` date,
  `budget_period_enddate` date, `budget_period_active` tinyint(1),
  `budget_period_description` longtext, `budget_period_total` decimal(28,6),
  `budget_period_locked` tinyint(1), `sort1_authcat` varchar(10), `sort2_authcat` varchar(10));
INSERT INTO `aqbudgetperiods` VALUES
  (1,'2027-01-01','2027-12-31',1,'Livros 2027',1000.000000,0,NULL,NULL),
  (2,'2026-01-01','2026-12-31',0,NULL,NULL,1,NULL,NULL);
CREATE TABLE `aqbudgets` (`budget_id` int, `budget_parent_id` int, `budget_code` varchar(30),
  `budget_name` varchar(80), `budget_branchcode` varchar(10), `budget_amount` decimal(28,6),
  `budget_encumb` decimal(28,6), `budget_expend` decimal(28,6), `budget_notes` longtext,
  `budget_period_id` int, `sort1_authcat` varchar(80), `sort2_authcat` varchar(80),
  `budget_owner_id` int, `budget_permission` int(1));
INSERT INTO `aqbudgets` VALUES
  (10,NULL,'LIV','Livros','CTR',300.123456,90.000000,250.000000,'Compras gerais',1,NULL,NULL,2,2),
  (11,10,'liv-inf','Infantis','ZZZ',400.000000,0.000000,0.000000,NULL,1,NULL,NULL,NULL,0);
CREATE TABLE `aqbudgetborrowers` (`budget_id` int, `borrowernumber` int);
INSERT INTO `aqbudgetborrowers` VALUES (10,2),(10,1);
";

fn the_plan() -> KohaPlan {
    plan(
        format!("{PATRONS}\n{BUDGETS}").as_bytes(),
        date(2026, 12, 7),
        &TimeZone::UTC,
    )
    .unwrap()
}

fn submit(store: &ElzevirStore, command: WriteCommand) -> WriteOutput {
    store.submit(command).unwrap().wait().unwrap()
}

/// A library with Koha's branches and, when `with_staff`, its staff accounts.
fn institution(plan: &KohaPlan, with_staff: bool) -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    for batch in plan.batches() {
        submit(
            &store,
            WriteCommand::Patrons(PatronCommand::MigrateKoha(Box::new(batch))),
        );
    }
    if with_staff {
        submit(
            &store,
            WriteCommand::Staff(StaffCommand::MigrateKoha(Box::new(
                plan.staff_accounts.clone(),
            ))),
        );
    }
    let db = Connection::open(path).unwrap();
    (dir, store, db)
}

/// Switches each budget of the plan: (id, again, funds, branches missing, staff missing).
fn switch(store: &ElzevirStore, plan: &KohaPlan) -> Vec<(BudgetId, bool, usize, usize, usize)> {
    let (batch, _) = plan.budgets_batch();
    batch
        .budgets
        .into_iter()
        .map(|budget| {
            match submit(
                store,
                WriteCommand::Budgets(BudgetCommand::MigrateKoha(Box::new(budget))),
            ) {
                WriteOutput::Budgets(BudgetOutput::Switched {
                    id,
                    again,
                    funds,
                    branches_missing,
                    staff_missing,
                }) => (id, again, funds, branches_missing, staff_missing),
                other => panic!("unexpected answer {other:?}"),
            }
        })
        .collect()
}

fn one(db: &Connection, sql: &str) -> i64 {
    db.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn koha_budgets_come_with_their_fund_tree_and_staff() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan, true);
    let outcomes = switch(&store, &plan);
    let [(first, false, 2, 1, 0), (second, false, 0, 0, 0)] = outcomes.as_slice() else {
        panic!("both budgets come, got {outcomes:?}");
    };
    let budgets = store.budgets().unwrap();
    let books = budgets.iter().find(|line| line.id == *first).unwrap();
    assert_eq!(books.budget.description, "Livros 2027");
    assert_eq!(books.budget.total.unwrap().millionths(), 1_000_000_000);
    assert!(books.budget.active && !books.budget.locked);
    let old = budgets.iter().find(|line| line.id == *second).unwrap();
    assert_eq!(old.budget.description, "2026-01-01 – 2026-12-31");
    assert!(old.budget.locked);

    let funds = store.funds(*first).unwrap();
    let [top, under] = funds.as_slice() else {
        panic!("two funds, got {funds:?}");
    };
    assert_eq!(top.draft.fund.code.as_str(), "LIV");
    assert_eq!(top.draft.fund.allocated.millionths(), 300_123_456);
    assert_eq!(
        top.draft.fund.warn_percent,
        Percent::from_hundredths(9_000).ok()
    );
    assert_eq!(top.draft.fund.access, FundAccess::OwnerUsersBranch);
    let branch = one(
        &db,
        "SELECT local_id FROM koha_codes WHERE kind = 1 AND code = 'CTR'",
    );
    assert_eq!(top.draft.fund.branch.map(|branch| branch.0), Some(branch));
    let escola = one(&db, "SELECT id FROM staff_accounts WHERE login = 'escola'");
    assert_eq!(top.draft.owner.map(|owner| owner.0), Some(escola));
    let users: BTreeSet<i64> = top.draft.users.iter().map(|user| user.0).collect();
    assert_eq!(users, BTreeSet::from([escola]));
    // Given more than its parent, as Koha had it, and without the branch that did not come.
    assert_eq!(under.draft.fund.parent, Some(top.id));
    assert_eq!(under.draft.fund.allocated.millionths(), 400_000_000);
    assert_eq!(under.draft.fund.branch, None);

    for (kind, koha, local) in [
        (13, "1", first.0),
        (13, "2", second.0),
        (14, "10", top.id.0),
        (14, "11", under.id.0),
    ] {
        assert_eq!(
            one(
                &db,
                &format!(
                    "SELECT local_id FROM koha_keys WHERE kind = {kind} AND koha_key = '{koha}'"
                )
            ),
            local
        );
    }
}

#[test]
fn switching_again_leaves_the_budgets_it_brought() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan, true);
    let first = switch(&store, &plan);
    let again = switch(&store, &plan);
    assert_eq!(
        again,
        first
            .iter()
            .map(|(id, _, _, _, _)| (*id, true, 0, 0, 0))
            .collect::<Vec<_>>()
    );
    assert_eq!(one(&db, "SELECT count(*) FROM budgets"), 2);
    assert_eq!(one(&db, "SELECT count(*) FROM funds"), 2);
}

#[test]
fn staff_not_here_are_left_off_their_fund() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan, false);
    let outcomes = switch(&store, &plan);
    // The owner and one user, `escola`, whose account did not come this time.
    assert_eq!(outcomes[0].4, 2);
    assert_eq!(
        one(&db, "SELECT count(*) FROM funds WHERE owner_id IS NOT NULL"),
        0
    );
    assert_eq!(one(&db, "SELECT count(*) FROM fund_users"), 0);
}

/// The unexplained differences of a check, by Koha number.
fn differences(check: &TableCheck) -> Vec<(String, Unexplained)> {
    check.unexplained.clone()
}

#[test]
fn verify_koha_finds_the_budgets_and_funds_as_koha_had_them() {
    let plan = the_plan();
    let (_dir, store, db) = institution(&plan, true);
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    let budgets_check = budgets(&plan, &found);
    assert_eq!(budgets_check.table, Table::Budgets);
    assert_eq!((budgets_check.in_dump, budgets_check.arrived), (2, 2));
    assert_eq!(differences(&budgets_check), []);
    let funds_check = funds(&plan, &found);
    assert_eq!((funds_check.in_dump, funds_check.arrived), (2, 2));
    // The reader `ana` is no staff account and the branch `ZZZ` did not come: both are
    // expected to be missing.
    assert_eq!(differences(&funds_check), []);

    db.execute_batch(
        "UPDATE funds SET name = 'Outro nome' WHERE code = 'LIV';
         UPDATE budgets SET locked = 1 WHERE description = 'Livros 2027';",
    )
    .unwrap();
    let found = store.koha_footprint().unwrap();
    assert_eq!(
        differences(&funds(&plan, &found)),
        [("10".to_owned(), Unexplained::Field("budget_name"))]
    );
    assert_eq!(
        differences(&budgets(&plan, &found)),
        [("1".to_owned(), Unexplained::Field("budget_period_locked"))]
    );
}

#[test]
fn verify_koha_expects_staff_that_did_not_come_to_be_missing() {
    let plan = the_plan();
    let (_dir, store, _db) = institution(&plan, false);
    switch(&store, &plan);
    let found = store.koha_footprint().unwrap();
    assert_eq!(differences(&funds(&plan, &found)), []);
}
