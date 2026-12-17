// SPDX-License-Identifier: GPL-3.0-or-later
//! Budget-scoped fund comparison. Read costs only after checking the fund in the same snapshot.

use elzevir_app::reports::catalog::{FundOrder, FundOrders};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::totals::FundValues;
use rusqlite::{Connection, Result, params};
use std::time::{Duration, Instant};

use super::studio::ROW_LIMIT;
use crate::{funds, order_line_funds};

#[derive(PartialEq, Eq)]
struct VisibleFund {
    id: FundId,
    code: String,
    name: String,
    allocated: Amount,
}

pub(super) fn allowed(db: &Connection, operator: StaffId) -> Result<bool> {
    db.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM disabled_staff WHERE staff_id=?1)
         AND (SELECT count(*) FROM staff_permissions WHERE staff_id=?1
            AND permission IN ('staff_interface','report_studio'))=2
         AND EXISTS (SELECT 1 FROM staff_permissions WHERE staff_id=?1
            AND permission IN ('budgets','funds','all_funds'))",
        [operator.0],
        |r| r.get(0),
    )
}

fn visible(
    db: &Connection,
    operator: StaffId,
    budget: BudgetId,
    prefix: &str,
) -> Result<Option<Vec<VisibleFund>>> {
    if !allowed(db, operator)?
        || !db.query_row(
            "SELECT EXISTS (SELECT 1 FROM budgets WHERE id=?1)",
            [budget.0],
            |r| r.get::<_, bool>(0),
        )?
    {
        return Ok(None);
    }
    let mut query = db.prepare(
        "SELECT id,code,name,allocated FROM funds WHERE budget_id=?1
         AND substr(code_key,1,length(?2))=?2 ORDER BY code_key,id",
    )?;
    let mut rows = query.query(params![budget.0, prefix])?;
    let mut visible = Vec::new();
    while let Some(row) = rows.next()? {
        let id = FundId(row.get(0)?);
        // As for purchase suggestions, a client-supplied desk cannot confer access.
        if funds::may_name(db, id, operator)? == Some(true) {
            visible.push(VisibleFund {
                id,
                code: row.get(1)?,
                name: row.get(2)?,
                allocated: Amount::from_millionths(row.get(3)?).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Integer,
                        Box::new(error),
                    )
                })?,
            });
            if visible.len() > ROW_LIMIT {
                break;
            }
        }
    }
    Ok(Some(visible))
}

pub(super) fn read<T>(
    db: &mut Connection,
    operator: StaffId,
    budget: BudgetId,
    prefix: &str,
    values: FundValues,
    project: impl FnOnce(Vec<FundOrder>) -> Result<T>,
) -> Result<Option<FundOrders<T>>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    db.progress_handler(4096, Some(move || Instant::now() >= deadline))?;
    let prefix = prefix.trim().to_lowercase();
    let tx = db.transaction()?;
    let Some(funds) = visible(&tx, operator, budget, &prefix)? else {
        return Ok(None);
    };
    let report = if funds.len() > ROW_LIMIT {
        FundOrders::TooMany
    } else {
        let mut rows = Vec::with_capacity(funds.len());
        for fund in &funds {
            let totals = order_line_funds::own_totals(&tx, fund.id, values, None)?;
            rows.push(FundOrder {
                code: fund.code.clone(),
                name: fund.name.clone(),
                allocated: fund.allocated,
                totals,
            });
        }
        FundOrders::Complete(project(rows)?)
    };
    drop(tx);
    // Recheck the whole selection, including codes and names, on a fresh snapshot.
    let current = db.transaction()?;
    if visible(&current, operator, budget, &prefix)?.as_ref() != Some(&funds) {
        return Ok(None);
    }
    Ok(Some(report))
}
