// SPDX-License-Identifier: GPL-3.0-or-later
//! What a purchase has to spend and what waits in purchasing, on SQLite
//! (docs/specs/acquisitions/fund-in-view.md).
//!
//! A fund's sums are those of the order lines' warnings and of the budget's page
//! ([`order_line_funds::own_totals`]), never computed here again.

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_lines::{LineId, LinesError};
use elzevir_app::purchase_overview::{
    BasketLeftOpen, FundInView, FundNearLimit, FundQuestion, PENDINGS_PER_PAGE, PendingPage,
    PurchaseOverview, UncertainPrice,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::totals::{Balance, FundValues, warnings};
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::baskets::day;
use crate::order_line_funds::{own_totals, thresholds};
use crate::{CommandFailed, ElzevirStore};

/// The first entry of page `page`, and how many a page has, as SQLite counts them.
fn span(page: usize) -> (i64, i64) {
    let size = i64::try_from(PENDINGS_PER_PAGE).unwrap_or(i64::MAX);
    let first = i64::try_from(page).unwrap_or(i64::MAX).saturating_mul(size);
    (first, size)
}

fn near_limit(
    connection: &Connection,
    values: FundValues,
) -> Result<Vec<FundNearLimit>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT f.id, f.code, f.name, b.id, b.description
         FROM funds f JOIN budgets b ON b.id = f.budget_id
         WHERE b.active = 1 ORDER BY b.description COLLATE NAMES, b.id, f.code_key",
    )?;
    let funds = statement.query_map([], |row| {
        Ok((
            FundId(row.get(0)?),
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            BudgetId(row.get(3)?),
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut near = Vec::new();
    for found in funds {
        let (fund, code, name, budget, budget_name) = found?;
        let Some(limits) = thresholds(connection, fund)? else {
            continue;
        };
        let own = own_totals(connection, fund, values, None)?;
        let passed = warnings(limits.or_usual(), own, Balance::ZERO);
        if !passed.is_empty() {
            near.push(FundNearLimit {
                fund,
                code,
                name,
                budget,
                budget_name,
                allocated: limits.allocated,
                own,
                warnings: passed,
            });
        }
    }
    Ok(near)
}

fn left_open(
    connection: &Connection,
    before: Date,
    page: usize,
) -> Result<PendingPage<BasketLeftOpen>, rusqlite::Error> {
    let before = before.to_string();
    let total = connection.query_row(
        "SELECT count(*) FROM baskets
         WHERE closed_on IS NULL AND standing = 0 AND created_on < ?1",
        [&before],
        |row| row.get(0),
    )?;
    let (first, size) = span(page);
    let mut statement = connection.prepare(
        "SELECT b.id, b.name, v.name, b.created_on,
             (SELECT count(*) FROM order_lines l
              WHERE l.basket_id = b.id AND l.status <> 'cancelled')
         FROM baskets b JOIN vendors v ON v.id = b.vendor_id
         WHERE b.closed_on IS NULL AND b.standing = 0 AND b.created_on < ?1
         ORDER BY b.created_on, b.id LIMIT ?3 OFFSET ?2",
    )?;
    let entries = statement
        .query_map(params![before, first, size], |row| {
            Ok(BasketLeftOpen {
                basket: BasketId(row.get(0)?),
                name: row.get(1)?,
                vendor: row.get(2)?,
                created_on: day(row, 3)?,
                lines: row.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(PendingPage { entries, total })
}

fn uncertain(
    connection: &Connection,
    page: usize,
) -> Result<PendingPage<UncertainPrice>, rusqlite::Error> {
    let total = connection.query_row(
        "SELECT count(*) FROM order_lines WHERE uncertain = 1 AND status NOT IN ('cancelled', 'complete')",
        [],
        |row| row.get(0),
    )?;
    let (first, size) = span(page);
    let mut statement = connection.prepare(
        "SELECT l.id, i.title, b.id, b.name, v.name, f.code, l.quantity, l.estimated
         FROM order_lines l JOIN baskets b ON b.id = l.basket_id
             JOIN vendors v ON v.id = b.vendor_id JOIN funds f ON f.id = l.fund_id
             LEFT JOIN instances i ON i.id = l.instance_id
         WHERE l.uncertain = 1 AND l.status NOT IN ('cancelled', 'complete')
         ORDER BY l.id LIMIT ?2 OFFSET ?1",
    )?;
    let entries = statement
        .query_map([first, size], |row| {
            Ok(UncertainPrice {
                line: LineId(row.get(0)?),
                title: row.get(1)?,
                basket: BasketId(row.get(2)?),
                basket_name: row.get(3)?,
                vendor: row.get(4)?,
                fund: row.get(5)?,
                quantity: row.get(6)?,
                estimated: crate::order_lines::amount(row, 7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(PendingPage { entries, total })
}

fn unavailable(error: &impl std::fmt::Display) -> LinesError {
    LinesError::Unavailable(error.to_string())
}

impl PurchaseOverview for ElzevirStore {
    fn fund_in_view(
        &self,
        staff: StaffId,
        question: &FundQuestion,
    ) -> Result<FundInView, LinesError> {
        self.readers()
            .read(|connection| crate::order_lines::fund_in_view(connection, staff, question))
            .map_err(|error| match error {
                CommandFailed::Rejected(WriteRefusal::OrderLines(refusal)) => {
                    LinesError::Refused(refusal)
                }
                other => unavailable(&other),
            })
    }

    fn funds_near_limit(&self, values: FundValues) -> Result<Vec<FundNearLimit>, LinesError> {
        self.readers()
            .read(|connection| near_limit(connection, values))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn baskets_left_open(
        &self,
        day: Date,
        page: usize,
    ) -> Result<PendingPage<BasketLeftOpen>, LinesError> {
        self.readers()
            .read(|connection| left_open(connection, day, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn uncertain_prices(&self, page: usize) -> Result<PendingPage<UncertainPrice>, LinesError> {
        self.readers()
            .read(|connection| uncertain(connection, page))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }
}
