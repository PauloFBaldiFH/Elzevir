// SPDX-License-Identifier: GPL-3.0-or-later
//! The budgets and funds, by Koha number (docs/specs/acquisitions/budgets.md, item 22).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::fund::Fund;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, extras, sorted};
use crate::koha_migration::{KohaFund, KohaPlan};

/// A fund as the Elzevir holds it, with its budget, parent and branch as Koha's numbers
/// and code and its staff as logins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFund {
    /// The Koha number of its budget.
    pub budget: Option<String>,
    /// The Koha number of its parent.
    pub parent: Option<String>,
    /// The Koha code of its branch.
    pub branch: Option<String>,
    /// Its fields, without parent and branch.
    pub fund: Fund,
    /// The login of its owner.
    pub owner: Option<String>,
    /// The logins of its users.
    pub users: BTreeSet<String>,
}

/// Compares each budget the dump brings with the one the switch wrote under its Koha
/// number: description, days, total and flags.
#[must_use]
pub fn budgets(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Budgets);
    let (batch, read) = plan.budgets_batch();
    let left: BTreeMap<u64, _> = read.budgets_left.iter().copied().collect();
    let mut seen = BTreeSet::new();
    for row in &plan.budgets {
        check.in_dump += 1;
        let number = row.id.to_string();
        if let Some(why) = left.get(&row.id) {
            check.explain(Cause::Budget(*why), &number);
            continue;
        }
        seen.insert(number.clone());
        let Some(stored) = found.budgets.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        let Some(expected) = batch.budgets.iter().find(|budget| budget.koha_id == row.id) else {
            // A Koha number repeated in the dump: the plan kept one row of it.
            check.differ(&number, Unexplained::Repeated);
            continue;
        };
        check.arrived += 1;
        let expected = &expected.budget;
        let columns = [
            (
                "budget_period_description",
                stored.description == expected.description,
            ),
            (
                "budget_period_startdate",
                stored.first_day == expected.first_day,
            ),
            (
                "budget_period_enddate",
                stored.last_day == expected.last_day,
            ),
            ("budget_period_total", stored.total == expected.total),
            ("budget_period_active", stored.active == expected.active),
            ("budget_period_locked", stored.locked == expected.locked),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.budgets.iter(), &seen);
    sorted(check)
}

/// Compares each fund the dump brings with the one the switch wrote under its Koha
/// number: its place in the tree, fields, branch and staff. A branch or staff account
/// the Elzevir does not have is expected to be missing, as the switch counts it.
#[must_use]
pub fn funds(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Funds);
    let (batch, read) = plan.budgets_batch();
    let left: BTreeMap<u64, _> = read.funds_left.iter().copied().collect();
    let expected: BTreeMap<u64, (u64, &KohaFund)> = batch
        .budgets
        .iter()
        .flat_map(|budget| {
            budget
                .funds
                .iter()
                .map(|fund| (fund.koha_id, (budget.koha_id, fund)))
        })
        .collect();
    let mut seen = BTreeSet::new();
    for row in &plan.funds {
        check.in_dump += 1;
        let number = row.id.to_string();
        if let Some(why) = left.get(&row.id) {
            check.explain(Cause::Fund(*why), &number);
            continue;
        }
        seen.insert(number.clone());
        let Some(stored) = found.funds.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        let Some((budget, koha)) = expected.get(&row.id) else {
            check.differ(&number, Unexplained::Repeated);
            continue;
        };
        check.arrived += 1;
        for column in differing(stored, *budget, koha, found) {
            check.differ(&number, Unexplained::Field(column));
        }
    }
    let seen: BTreeSet<&str> = seen.iter().map(String::as_str).collect();
    extras(&mut check, found.funds.iter(), &seen);
    sorted(check)
}

/// The Koha columns whose value the stored fund does not hold.
fn differing(
    stored: &FoundFund,
    budget: u64,
    koha: &KohaFund,
    footprint: &Footprint,
) -> Vec<&'static str> {
    let here = |login: &String| footprint.staff.contains(login);
    let branch = koha
        .branch
        .clone()
        .filter(|code| footprint.branches.contains_key(code));
    let owner = koha.owner.clone().filter(here);
    let users: BTreeSet<String> = koha
        .users
        .iter()
        .filter(|login| here(login))
        .cloned()
        .collect();
    let (wanted, fund) = (&koha.fund, &stored.fund);
    [
        (
            "budget_period_id",
            stored.budget == Some(budget.to_string()),
        ),
        (
            "budget_parent_id",
            stored.parent == koha.parent.map(|parent| parent.to_string()),
        ),
        ("budget_code", fund.code == wanted.code),
        ("budget_name", fund.name == wanted.name),
        ("budget_branchcode", stored.branch == branch),
        ("budget_amount", fund.allocated == wanted.allocated),
        ("budget_encumb", fund.warn_percent == wanted.warn_percent),
        ("budget_expend", fund.warn_amount == wanted.warn_amount),
        ("budget_notes", fund.notes == wanted.notes),
        ("budget_permission", fund.access == wanted.access),
        ("budget_owner_id", stored.owner == owner),
        ("aqbudgetborrowers", stored.users == users),
    ]
    .into_iter()
    .filter(|(_, same)| !same)
    .map(|(column, _)| column)
    .collect()
}
