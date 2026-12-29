// SPDX-License-Identifier: GPL-3.0-or-later
//! Budgets through the writer (docs/specs/acquisitions/budgets.md, items 8, 10, 13 and
//! 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetOutput, Budgets, BudgetsError,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{Budget, BudgetId, BudgetRefusal};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::date;

fn open(dir: &tempfile::TempDir) -> (ElzevirStore, StaffId) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let created = store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "compras".to_owned(),
            password_hash: String::new(),
            permissions: BTreeSet::from([Permission::StaffInterface, Permission::Budgets]),
        }))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::StaffCreated(staff) = created else {
        panic!("expected an account, got {created:?}")
    };
    (store, staff)
}

fn money(units: i64) -> Amount {
    Amount::from_millionths(units * 1_000_000).unwrap()
}

fn budget(description: &str, year: i16, total: Option<i64>) -> Budget {
    Budget {
        description: description.to_owned(),
        first_day: date(year, 1, 1),
        last_day: date(year, 12, 31),
        total: total.map(money),
        active: true,
        locked: false,
    }
}

fn refusal(result: Result<BudgetOutput, BudgetsError>) -> BudgetChangeRefusal {
    match result {
        Err(BudgetsError::Refused(refusal)) => refusal,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn add(store: &ElzevirStore, staff: StaffId, budget: Budget) -> BudgetId {
    match store.change_budgets(staff, BudgetCommand::AddBudget(budget)) {
        Ok(BudgetOutput::BudgetSaved(id)) => id,
        other => panic!("expected a saved budget, got {other:?}"),
    }
}

/// Gives `budget` a top fund of `units`, as the fund commands of 11.3b1b2 will.
fn give_fund(dir: &tempfile::TempDir, budget: BudgetId, code: &str, units: i64) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO funds (budget_id, code, code_key, name, allocated, access)
             VALUES (?1, ?2, lower(?2), ?2, ?3, 'anyone')",
            rusqlite::params![budget.0, code, units * 1_000_000],
        )
        .unwrap();
}

#[test]
fn budgets_are_listed_active_and_latest_first() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let old = add(&store, staff, budget(" Livros 2026 ", 2026, Some(500)));
    let new = add(&store, staff, budget("Livros 2027", 2027, None));
    let mut closed = budget("Livros 2025", 2025, Some(0));
    closed.active = false;
    let closed = add(&store, staff, closed);
    give_fund(&dir, old, "LIV", 100);
    let listed = store.budgets().unwrap();
    let ids: Vec<BudgetId> = listed.iter().map(|line| line.id).collect();
    assert_eq!(ids, [new, old, closed]);
    assert_eq!(listed[1].budget.description, "Livros 2026");
    assert_eq!(listed[1].budget.total, Some(money(500)));
    assert_eq!((listed[1].funds, listed[0].funds), (1, 0));
    // A total of zero is no total.
    assert_eq!(listed[2].budget.total, None);
}

#[test]
fn a_budget_is_checked_and_its_total_covers_its_top_funds() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    assert_eq!(
        refusal(store.change_budgets(staff, BudgetCommand::AddBudget(budget(" ", 2027, None)))),
        BudgetChangeRefusal::Budget(BudgetRefusal::DescriptionLength { length: 0 })
    );
    let id = add(&store, staff, budget("2027", 2027, Some(1_000)));
    give_fund(&dir, id, "LIV", 300);
    give_fund(&dir, id, "REV", 300);
    let edit = |total| BudgetCommand::EditBudget {
        id,
        budget: budget("2027", 2027, total),
        read: None,
    };
    assert_eq!(
        refusal(store.change_budgets(staff, edit(Some(599)))),
        BudgetChangeRefusal::Budget(BudgetRefusal::BelowFunds { given: money(600) })
    );
    assert_eq!(
        store.change_budgets(staff, edit(Some(600))),
        Ok(BudgetOutput::BudgetSaved(id))
    );
    assert_eq!(
        store.change_budgets(staff, edit(None)),
        Ok(BudgetOutput::BudgetSaved(id))
    );
    let mut locked = budget("2027 (fechado)", 2027, None);
    locked.locked = true;
    locked.active = false;
    store
        .change_budgets(
            staff,
            BudgetCommand::EditBudget {
                id,
                budget: locked,
                read: None,
            },
        )
        .unwrap();
    let line = &store.budgets().unwrap()[0];
    assert_eq!(
        (
            line.budget.description.as_str(),
            line.budget.locked,
            line.budget.active
        ),
        ("2027 (fechado)", true, false)
    );
    let unknown = BudgetCommand::EditBudget {
        id: BudgetId(99),
        budget: budget("2027", 2027, None),
        read: None,
    };
    assert_eq!(
        refusal(store.change_budgets(staff, unknown)),
        BudgetChangeRefusal::UnknownBudget(BudgetId(99))
    );
}

#[test]
fn a_budget_with_funds_cannot_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let kept = add(&store, staff, budget("2027", 2027, None));
    let empty = add(&store, staff, budget("2028", 2028, None));
    give_fund(&dir, kept, "LIV", 10);
    assert_eq!(
        refusal(store.change_budgets(staff, BudgetCommand::DeleteBudget(kept))),
        BudgetChangeRefusal::Budget(BudgetRefusal::HasFunds)
    );
    assert_eq!(
        store.change_budgets(staff, BudgetCommand::DeleteBudget(empty)),
        Ok(BudgetOutput::BudgetDeleted(empty))
    );
    assert_eq!(
        refusal(store.change_budgets(staff, BudgetCommand::DeleteBudget(empty))),
        BudgetChangeRefusal::UnknownBudget(empty)
    );
    assert_eq!(store.budgets().unwrap().len(), 1);
}

#[test]
fn the_audit_log_names_the_change() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let id = add(&store, staff, budget("2027", 2027, None));
    store
        .change_budgets(staff, BudgetCommand::DeleteBudget(id))
        .unwrap();
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut statement = connection
        .prepare("SELECT kind FROM audit_log WHERE kind LIKE 'acquisitions.%' ORDER BY seq")
        .unwrap();
    let kinds: Vec<String> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        kinds,
        ["acquisitions.add_budget", "acquisitions.delete_budget"]
    );
}

/// A double click on "Save" of a new budget (budgets.md, item 29; audit of rules, ACQ-6).
#[test]
fn a_new_budget_sent_twice_is_one_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (store, staff) = open(&dir);
    let first = add(&store, staff, budget("Livros 2027", 2027, Some(500)));
    let again = add(&store, staff, budget(" Livros 2027 ", 2027, Some(500)));
    assert_eq!(again, first);
    let other = add(&store, staff, budget("Livros 2027", 2027, Some(600)));
    assert_ne!(other, first);
    assert_eq!(store.budgets().unwrap().len(), 2);
}
