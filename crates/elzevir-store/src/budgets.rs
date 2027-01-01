// SPDX-License-Identifier: GPL-3.0-or-later
//! Budgets and their funds on SQLite (docs/specs/acquisitions/budgets.md, items 8 to 15).
//!
//! The rules of one budget are checked by [`Budget::checked`]; the rules between rows
//! (the total covers the top funds, a budget with funds stays) are checked here, in the
//! command's transaction, so two staff members cannot both win.

use std::collections::BTreeMap;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::budgets::{
    BudgetChangeRefusal, BudgetCommand, BudgetCopy, BudgetLine, BudgetOutput, Budgets,
    BudgetsError, FundLine,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::StaffId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::{Budget, BudgetId, BudgetRefusal};
use elzevir_domain::acquisitions::fund::FundId;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::funds::{self, Editor};
use crate::next_id::next_id;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;
type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: impl Into<BudgetChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Budgets(refusal.into()))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Applies a budget or fund command.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &BudgetCommand) -> Applied {
    let connection = tx.connection();
    let output = match command {
        BudgetCommand::AddBudget(budget) => add_budget(connection, budget)?,
        BudgetCommand::EditBudget { id, budget, read } => {
            unchanged(connection, *id, read.as_ref())?;
            edit_budget(connection, *id, budget)?
        }
        BudgetCommand::DeleteBudget(id) => delete_budget(connection, *id)?,
        BudgetCommand::CopyBudget(copy) => {
            copied_before(tx, command.kind(), copy)?;
            copy_budget(connection, copy)?
        }
        BudgetCommand::MoveLines(change) => {
            crate::budget_line_move::move_lines(connection, change)?
        }
        BudgetCommand::AddFund {
            budget,
            draft,
            desk,
        } => {
            let editor = Editor::read(connection, tx.actor(), *desk)?;
            funds::add(connection, editor.as_ref(), *budget, draft)?
        }
        BudgetCommand::EditFund {
            id,
            draft,
            desk,
            read,
        } => {
            let editor = Editor::read(connection, tx.actor(), *desk)?;
            funds::unchanged(connection, *id, read.as_ref())?;
            funds::edit(connection, editor.as_ref(), *id, draft)?
        }
        BudgetCommand::DeleteFund { id, desk } => {
            let editor = Editor::read(connection, tx.actor(), *desk)?;
            funds::delete(connection, editor.as_ref(), *id)?
        }
        BudgetCommand::MigrateKoha(koha) => crate::koha_budgets::migrate(tx, koha)?,
    };
    Ok(WriteOutput::Budgets(output))
}

fn add_budget(connection: &Connection, budget: &Budget) -> Checked<BudgetOutput> {
    let budget = budget.clone().checked().map_err(refused)?;
    if let Some(same) = same_budget(connection, &budget)? {
        return Ok(BudgetOutput::BudgetSaved(same));
    }
    insert(connection, &budget).map(BudgetOutput::BudgetSaved)
}

/// The budget equal to `budget` in every field: the form sent twice, since two budgets of the
/// same name, days and total could not be told apart (item 29).
fn same_budget(connection: &Connection, budget: &Budget) -> Checked<Option<BudgetId>> {
    connection
        .query_row(
            "SELECT id FROM budgets
             WHERE description = ?1 AND first_day = ?2 AND last_day = ?3 AND total IS ?4
               AND active = ?5 AND locked = ?6 ORDER BY id LIMIT 1",
            params![
                budget.description,
                budget.first_day.to_string(),
                budget.last_day.to_string(),
                budget.total.map(Amount::millionths),
                budget.active,
                budget.locked,
            ],
            |row| row.get(0).map(BudgetId),
        )
        .optional()
        .map_err(storage)
}

fn insert(connection: &Connection, budget: &Budget) -> Checked<BudgetId> {
    connection
        .execute(
            concat!(
                "INSERT INTO budgets (id, description, first_day, last_day, total, active, locked)
             VALUES (",
                next_id!(budgets),
                ", ?1, ?2, ?3, ?4, ?5, ?6)"
            ),
            params![
                budget.description,
                budget.first_day.to_string(),
                budget.last_day.to_string(),
                budget.total.map(Amount::millionths),
                budget.active,
                budget.locked,
            ],
        )
        .map_err(storage)?;
    Ok(BudgetId(connection.last_insert_rowid()))
}

/// Copies a budget with its funds, their owners and users, in the command's one
/// transaction (items 24 and 26). The copy's tree is the original's: a fund is written
/// after its parent, under the parent's copy.
///
/// Koha: `C4::Budgets::CloneBudgetPeriod`, `C4::Budgets::CloneBudgetHierarchy`.
fn copy_budget(connection: &Connection, copy: &BudgetCopy) -> Checked<BudgetOutput> {
    let original = connection
        .query_row(
            "SELECT id, description, first_day, last_day, total, active, locked
             FROM budgets WHERE id = ?1",
            [copy.from.0],
            budget_row,
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(BudgetChangeRefusal::UnknownBudget(copy.from)))?;
    let options = copy.options;
    let budget = options
        .budget(
            &original,
            copy.description.clone(),
            copy.first_day,
            copy.last_day,
        )
        .map_err(refused)?;
    let id = insert(connection, &budget)?;
    let mut waiting = funds::read_funds(connection, copy.from).map_err(storage)?;
    waiting.sort_by_key(|line| line.id);
    let mut copied: BTreeMap<FundId, FundId> = BTreeMap::new();
    while !waiting.is_empty() {
        let (mut ready, rest): (Vec<FundLine>, Vec<FundLine>) =
            waiting.into_iter().partition(|line| {
                line.draft
                    .fund
                    .parent
                    .is_none_or(|parent| copied.contains_key(&parent))
            });
        // The writer keeps every parent in its fund's budget and never under its own
        // child, so some fund is always ready; were none, the rest would come at the top
        // rather than be lost.
        let orphans = ready.is_empty();
        if orphans {
            ready = rest;
            waiting = Vec::new();
        } else {
            waiting = rest;
        }
        for line in ready {
            let mut fund = line.draft.fund;
            fund.parent = fund
                .parent
                .and_then(|parent| copied.get(&parent).copied())
                .filter(|_| !orphans);
            fund.allocated = options.fund_amount(fund.allocated).map_err(refused)?;
            let new = funds::insert(connection, id, &fund, line.draft.owner, &line.draft.users)?;
            copied.insert(line.id, new);
        }
    }
    if options.retire_original {
        connection
            .execute("UPDATE budgets SET active = 0 WHERE id = ?1", [copy.from.0])
            .map_err(storage)?;
    }
    Ok(BudgetOutput::Copied {
        id,
        funds: copied.len(),
    })
}

/// Refuses a copy already sent, naming the budget it made, while that one is there (item 29).
fn copied_before(tx: &WriteTx<'_>, kind: &str, copy: &BudgetCopy) -> Checked<()> {
    let at = (kind, "$.Budgets.CopyBudget.send");
    let Some(entry) = crate::sent_once::earlier(tx, at, copy.send.as_ref()).map_err(storage)?
    else {
        return Ok(());
    };
    let made = crate::sent_once::newest_touched(tx, entry, AuditEntity::Budget).map_err(storage)?;
    let budgets = read_budgets(tx.connection()).map_err(storage)?;
    match budgets.iter().find(|line| Some(line.id.0) == made) {
        Some(line) if line.id != copy.from => {
            Err(refused(BudgetChangeRefusal::AlreadySent(line.id)))
        }
        _ => Ok(()),
    }
}

/// Refuses an edit of budget `id` when it is not as `read` any more (item 28).
fn unchanged(connection: &Connection, id: BudgetId, read: Option<&ReadMark>) -> Checked<()> {
    let Some(read) = read else {
        return Ok(());
    };
    let budgets = read_budgets(connection).map_err(storage)?;
    match budgets.iter().find(|line| line.id == id) {
        Some(line) if ReadMark::of(&line.budget) != *read => {
            Err(refused(BudgetChangeRefusal::Stale))
        }
        _ => Ok(()),
    }
}

fn edit_budget(connection: &Connection, id: BudgetId, budget: &Budget) -> Checked<BudgetOutput> {
    let budget = budget.clone().checked().map_err(refused)?;
    known(connection, id)?;
    // Item 10: the total still covers what the top funds were given.
    let top: Vec<i64> = column(
        connection,
        "SELECT allocated FROM funds WHERE budget_id = ?1 AND parent_id IS NULL",
        id,
    )?;
    let given = top.into_iter().map(i128::from).sum();
    Budget::check_total(budget.total, given).map_err(refused)?;
    connection
        .execute(
            "UPDATE budgets SET description = ?2, first_day = ?3, last_day = ?4, total = ?5,
                 active = ?6, locked = ?7
             WHERE id = ?1",
            params![
                id.0,
                budget.description,
                budget.first_day.to_string(),
                budget.last_day.to_string(),
                budget.total.map(Amount::millionths),
                budget.active,
                budget.locked,
            ],
        )
        .map_err(storage)?;
    Ok(BudgetOutput::BudgetSaved(id))
}

fn delete_budget(connection: &Connection, id: BudgetId) -> Checked<BudgetOutput> {
    known(connection, id)?;
    // Item 13; Koha: `aqbudgetperiods.pl`, `failed_delete_funds_exist`.
    let funds: Vec<i64> = column(connection, "SELECT id FROM funds WHERE budget_id = ?1", id)?;
    if !funds.is_empty() {
        return Err(refused(BudgetRefusal::HasFunds));
    }
    connection
        .execute("DELETE FROM budgets WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(BudgetOutput::BudgetDeleted(id))
}

fn known(connection: &Connection, id: BudgetId) -> Checked<()> {
    connection
        .query_row("SELECT 1 FROM budgets WHERE id = ?1", [id.0], |_| Ok(()))
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(BudgetChangeRefusal::UnknownBudget(id)))
}

fn column(connection: &Connection, sql: &str, id: BudgetId) -> Checked<Vec<i64>> {
    let mut statement = connection.prepare(sql).map_err(storage)?;
    statement
        .query_map([id.0], |row| row.get(0))
        .map_err(storage)?
        .collect::<Result<_, _>>()
        .map_err(storage)
}

/// Every budget with its number of funds: active ones first, then the latest first day
/// first.
pub(crate) fn read_budgets(connection: &Connection) -> Result<Vec<BudgetLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT b.id, b.description, b.first_day, b.last_day, b.total, b.active, b.locked,
                (SELECT count(*) FROM funds f WHERE f.budget_id = b.id)
         FROM budgets b
         ORDER BY b.active DESC, b.first_day DESC, b.id DESC",
    )?;
    statement
        .query_map([], |row| {
            let funds: i64 = row.get(7)?;
            Ok(BudgetLine {
                id: BudgetId(row.get(0)?),
                budget: budget_row(row)?,
                // A count is never negative.
                funds: usize::try_from(funds).unwrap_or_default(),
            })
        })?
        .collect()
}

pub(crate) fn budget_row(row: &Row<'_>) -> Result<Budget, rusqlite::Error> {
    let bad = |column: usize, error: String| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.into())
    };
    let day = |column: usize| -> Result<Date, rusqlite::Error> {
        let text: String = row.get(column)?;
        text.parse::<Date>()
            .map_err(|error| bad(column, error.to_string()))
    };
    let total: Option<i64> = row.get(4)?;
    Ok(Budget {
        description: row.get(1)?,
        first_day: day(2)?,
        last_day: day(3)?,
        total: total
            .map(Amount::from_millionths)
            .transpose()
            .map_err(|error| bad(4, error.to_string()))?,
        active: row.get(5)?,
        locked: row.get(6)?,
    })
}

fn unavailable(error: &impl std::fmt::Display) -> BudgetsError {
    BudgetsError::Unavailable(error.to_string())
}

impl Budgets for ElzevirStore {
    fn budgets(&self) -> Result<Vec<BudgetLine>, BudgetsError> {
        self.readers()
            .read(read_budgets)
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn funds(&self, budget: BudgetId) -> Result<Vec<FundLine>, BudgetsError> {
        self.readers()
            .read(|connection| funds::read_funds(connection, budget))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change_budgets(
        &self,
        actor: StaffId,
        command: BudgetCommand,
    ) -> Result<BudgetOutput, BudgetsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Budgets(command))
            .map_err(|error| match error {
                SubmitError::Busy => BudgetsError::Busy,
                SubmitError::Closed => unavailable(&error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Budgets(output)) => Ok(output),
            Ok(_) => Err(BudgetsError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
            Err(CommandFailed::Rejected(WriteRefusal::Budgets(refusal))) => {
                Err(BudgetsError::Refused(refusal))
            }
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
