// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's budgets and funds written by the switch (docs/specs/acquisitions/budgets.md,
//! item 22). Koha's `budget_period_id` stays in `koha_keys`, kind 13, and `budget_id`,
//! kind 14, never in the rows.
//!
//! The funds come as Koha had them: amounts given beyond what the parent or the budget
//! has free, which Koha only warns about, are not refused here (item 10 holds for the
//! changes staff make afterward). The plan already left out what breaks the tree.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::budgets::BudgetOutput;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::koha_migration::{KohaBudget, KohaFund};
use elzevir_app::koha_verify::{FoundBudgetCosts, FoundFund};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{Budget, BudgetId};
use elzevir_domain::acquisitions::fund::{FundId, FundNode, Percent};
use rusqlite::{Connection, OptionalExtension, params};

use crate::next_id::next_id;
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError, WriteTx};

/// `koha_keys.kind` of a budget.
const BUDGET_KEY: i64 = 13;
/// `koha_keys.kind` of a fund.
pub(crate) const FUND_KEY: i64 = 14;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The budget an earlier switch brought, if it is still there.
fn earlier(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT b.id FROM koha_keys k JOIN budgets b ON b.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![BUDGET_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

fn remember(connection: &Connection, kind: i64, koha_id: u64, local_id: i64) -> Written<()> {
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![kind, koha_id.to_string(), local_id],
        )
        .map(drop)
        .map_err(storage)
}

/// The staff account of a login, if it is here.
fn staff(connection: &Connection, login: &str) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT id FROM staff_accounts WHERE login = ?1",
            [login],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// What writing the funds of one budget found missing.
#[derive(Default)]
struct Missing {
    branches: usize,
    staff: usize,
}

/// Writes one Koha budget and its funds, parents first.
pub(crate) fn migrate(tx: &WriteTx<'_>, koha: &KohaBudget) -> Written<BudgetOutput> {
    let connection = tx.connection();
    if let Some(id) = earlier(connection, koha.koha_id)? {
        return Ok(BudgetOutput::Switched {
            id: BudgetId(id),
            again: true,
            funds: 0,
            branches_missing: 0,
            staff_missing: 0,
        });
    }
    let budget = &koha.budget;
    let id: i64 = connection
        .query_row(
            concat!(
                "INSERT INTO budgets (id, description, first_day, last_day, total, active, locked)
             VALUES (",
                next_id!(budgets),
                ", ?1, ?2, ?3, ?4, ?5, ?6) RETURNING id"
            ),
            params![
                budget.description,
                budget.first_day.to_string(),
                budget.last_day.to_string(),
                budget.total.map(Amount::millionths),
                budget.active,
                budget.locked,
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    remember(connection, BUDGET_KEY, koha.koha_id, id)?;
    let mut written: BTreeMap<u64, i64> = BTreeMap::new();
    let mut missing = Missing::default();
    for fund in &koha.funds {
        let local = write_fund(connection, id, fund, &written, &mut missing)?;
        written.insert(fund.koha_id, local);
    }
    Ok(BudgetOutput::Switched {
        id: BudgetId(id),
        again: false,
        funds: written.len(),
        branches_missing: missing.branches,
        staff_missing: missing.staff,
    })
}

/// Writes one fund under the parent written before it.
fn write_fund(
    connection: &Connection,
    budget: i64,
    koha: &KohaFund,
    written: &BTreeMap<u64, i64>,
    missing: &mut Missing,
) -> Written<i64> {
    // The plan lists each parent before its children, in the same budget.
    let parent = koha.parent.and_then(|parent| written.get(&parent).copied());
    let branch = match &koha.branch {
        Some(code) => {
            let branch = by_code(connection, Coded::Branch, code)?;
            missing.branches += usize::from(branch.is_none());
            branch
        }
        None => None,
    };
    let owner = match &koha.owner {
        Some(login) => {
            let owner = staff(connection, login)?;
            missing.staff += usize::from(owner.is_none());
            owner
        }
        None => None,
    };
    let fund = &koha.fund;
    let id: i64 = connection
        .query_row(
            concat!(
                "INSERT INTO funds (id, budget_id, parent_id, code, code_key, name, branch_id,
                 allocated, warn_percent, warn_amount, notes, owner_id, access)
             VALUES (",
                next_id!(funds),
                ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12) RETURNING id"
            ),
            params![
                budget,
                parent,
                fund.code.as_str(),
                fund.code.key(),
                fund.name,
                branch,
                fund.allocated.millionths(),
                fund.warn_percent.map(Percent::hundredths),
                fund.warn_amount.map(Amount::millionths),
                fund.notes,
                owner,
                fund.access.as_str(),
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    for login in &koha.users {
        match staff(connection, login)? {
            Some(user) => {
                connection
                    .execute(
                        "INSERT OR IGNORE INTO fund_users (fund_id, staff_id) VALUES (?1, ?2)",
                        [id, user],
                    )
                    .map_err(storage)?;
            }
            None => missing.staff += 1,
        }
    }
    remember(connection, FUND_KEY, koha.koha_id, id)?;
    Ok(id)
}

/// The budgets the switch brought, by Koha number, for `verify-koha`.
pub(crate) fn koha_budgets(
    connection: &Connection,
) -> Result<BTreeMap<String, Budget>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, b.description, b.first_day, b.last_day, b.total, b.active, b.locked
         FROM koha_keys k JOIN budgets b ON b.id = k.local_id WHERE k.kind = ?1",
    )?;
    statement
        .query_map([BUDGET_KEY], |row| {
            Ok((row.get(0)?, crate::budgets::budget_row(row)?))
        })?
        .collect()
}

/// The funds the switch brought, by Koha number, with their budget, parent and branch as
/// Koha's numbers and code and their staff as logins, for `verify-koha`.
pub(crate) fn koha_funds(
    connection: &Connection,
) -> Result<BTreeMap<String, FoundFund>, rusqlite::Error> {
    // The columns 1 to 10 are those `fund_row` reads; 9 is the owner's login here.
    let mut statement = connection.prepare(
        "SELECT k.koha_key, f.parent_id, f.code, f.name, f.branch_id, f.allocated,
                f.warn_percent, f.warn_amount, f.notes, s.login, f.access,
                kb.koha_key, kp.koha_key, kc.code, f.id
         FROM koha_keys k
         JOIN funds f ON f.id = k.local_id
         LEFT JOIN staff_accounts s ON s.id = f.owner_id
         LEFT JOIN koha_keys kb ON kb.kind = ?2 AND kb.local_id = f.budget_id
         LEFT JOIN koha_keys kp ON kp.kind = ?1 AND kp.local_id = f.parent_id
         LEFT JOIN koha_codes kc ON kc.kind = ?3 AND kc.local_id = f.branch_id
         WHERE k.kind = ?1",
    )?;
    let rows: Vec<(String, i64, FoundFund)> = statement
        .query_map(params![FUND_KEY, BUDGET_KEY, Coded::Branch as i64], |row| {
            let mut fund = crate::funds::fund_row(row)?;
            fund.parent = None;
            fund.branch = None;
            Ok((
                row.get(0)?,
                row.get(14)?,
                FoundFund {
                    budget: row.get(11)?,
                    parent: row.get(12)?,
                    branch: row.get(13)?,
                    fund,
                    owner: row.get(9)?,
                    users: BTreeSet::new(),
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut users = connection.prepare(
        "SELECT s.login FROM fund_users u JOIN staff_accounts s ON s.id = u.staff_id
         WHERE u.fund_id = ?1",
    )?;
    rows.into_iter()
        .map(|(number, id, mut found)| {
            found.users = users
                .query_map([id], |row| row.get(0))?
                .collect::<Result<_, _>>()?;
            Ok((number, found))
        })
        .collect()
}

/// The logins of every staff account, for the owners and users `verify-koha` expects.
pub(crate) fn staff_logins(connection: &Connection) -> Result<BTreeSet<String>, rusqlite::Error> {
    let mut statement = connection.prepare("SELECT login FROM staff_accounts")?;
    statement.query_map([], |row| row.get(0))?.collect()
}

/// What each budget charges its funds, with the Koha number of each fund the switch
/// brought (koha-verification.md, item 30).
pub(crate) fn koha_fund_costs(
    connection: &Connection,
) -> Result<Vec<FoundBudgetCosts>, rusqlite::Error> {
    let mut budgets = connection.prepare("SELECT id FROM budgets ORDER BY id")?;
    let budgets: Vec<i64> = budgets
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut funds = connection.prepare(
        "SELECT k.koha_key, f.id, f.parent_id, f.allocated
         FROM funds f
         LEFT JOIN koha_keys k ON k.kind = ?2 AND k.local_id = f.id
         WHERE f.budget_id = ?1
         ORDER BY f.id",
    )?;
    budgets
        .into_iter()
        .map(|budget| {
            let funds = funds
                .query_map(params![budget, FUND_KEY], |row| {
                    let allocated = row
                        .get::<_, Option<i64>>(3)?
                        .map(Amount::from_millionths)
                        .transpose()
                        .map_err(|error| {
                            rusqlite::Error::FromSqlConversionFailure(
                                3,
                                rusqlite::types::Type::Integer,
                                error.to_string().into(),
                            )
                        })?
                        .unwrap_or_default();
                    Ok((
                        row.get(0)?,
                        FundNode {
                            id: FundId(row.get(1)?),
                            parent: row.get::<_, Option<i64>>(2)?.map(FundId),
                            allocated,
                        },
                    ))
                })?
                .collect::<Result<_, _>>()?;
            let lines = crate::order_lines::read_budget_lines(connection, BudgetId(budget))?
                .into_iter()
                .map(|line| line.cost)
                .collect();
            let invoices = crate::invoice_costs::budget_invoices(connection, BudgetId(budget))?
                .into_iter()
                .map(|invoice| invoice.cost)
                .collect();
            Ok(FoundBudgetCosts {
                funds,
                lines,
                invoices,
            })
        })
        .collect()
}
