// SPDX-License-Identifier: GPL-3.0-or-later
//! Funds on SQLite (docs/specs/acquisitions/budgets.md, items 9 to 13).
//!
//! The rules of one fund and of the tree are pure, in
//! [`elzevir_domain::acquisitions::fund`]; this module reads the budget's funds in the
//! command's transaction, applies them, and checks who may edit (item 12).

use std::collections::BTreeSet;

use elzevir_app::budgets::{BudgetChangeRefusal, BudgetOutput, FundDraft, FundLine};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::{
    Fund, FundAccess, FundCode, FundGuard, FundId, FundNode, FundRefusal, FundTree, Percent,
    Spender, may_edit, may_use,
};
use elzevir_domain::catalog::BranchId;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::next_id::next_id;
use crate::{CommandFailed, StoreError};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: impl Into<BudgetChangeRefusal>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Budgets(refusal.into()))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Who sends a fund command: `None` for the command line and the switch, which are not
/// staff requests and may change any fund.
pub(crate) struct Editor {
    staff: StaffId,
    all_funds: bool,
    funds: bool,
    desk: Option<BranchId>,
}

impl Editor {
    /// The staff member `actor` at `desk`, with the fund permissions they hold now.
    pub(crate) fn read(
        connection: &Connection,
        actor: Option<i64>,
        desk: Option<BranchId>,
    ) -> Checked<Option<Self>> {
        let Some(actor) = actor else {
            return Ok(None);
        };
        let holds = |permission: &str| -> Checked<bool> {
            connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM staff_permissions
                                   WHERE staff_id = ?1 AND permission = ?2)",
                    params![actor, permission],
                    |row| row.get(0),
                )
                .map_err(storage)
        };
        Ok(Some(Self {
            staff: StaffId(actor),
            all_funds: holds("all_funds")?,
            funds: holds("funds")?,
            desk,
        }))
    }
}

/// What item 12 reads of a stored fund.
struct Stored {
    budget: BudgetId,
    access: FundAccess,
    owner: Option<StaffId>,
    users: Vec<StaffId>,
    branch: Option<BranchId>,
}

/// Refuses unless `editor` may edit the fund `stored` (item 12).
fn check_editor(editor: Option<&Editor>, stored: &Stored) -> Checked<()> {
    let Some(editor) = editor else {
        return Ok(());
    };
    let guard = FundGuard {
        access: stored.access,
        owner: stored.owner.as_ref(),
        users: &stored.users,
        branch: stored.branch,
    };
    let spender = Spender {
        id: &editor.staff,
        all_funds: editor.all_funds,
        edits_funds: editor.funds,
        desk: editor.desk,
    };
    if may_edit(&guard, &spender) {
        Ok(())
    } else {
        Err(refused(BudgetChangeRefusal::NotYours))
    }
}

/// Adds a fund to `budget`.
pub(crate) fn add(
    connection: &Connection,
    editor: Option<&Editor>,
    budget: BudgetId,
    draft: &FundDraft,
) -> Checked<BudgetOutput> {
    let fund = draft.fund.clone().checked().map_err(refused)?;
    let total = open_budget(connection, budget)?;
    let tree = tree(connection, budget)?;
    if let Some(parent) = fund.parent {
        tree.check_parent(None, parent).map_err(refused)?;
        check_editor(editor, &stored(connection, parent)?)?;
    }
    tree.check_amount(total, None, fund.parent, fund.allocated)
        .map_err(refused)?;
    check_names(connection, budget, None, &fund, draft)?;
    let id = insert(connection, budget, &fund, draft.owner, &draft.users)?;
    Ok(BudgetOutput::FundSaved(id))
}

/// Writes `fund` into `budget` with its owner and users, as given: the callers check
/// the rules first, or copy a fund that kept them (item 24).
pub(crate) fn insert(
    connection: &Connection,
    budget: BudgetId,
    fund: &Fund,
    owner: Option<StaffId>,
    users: &BTreeSet<StaffId>,
) -> Checked<FundId> {
    connection
        .execute(
            concat!(
                "INSERT INTO funds (id, budget_id, parent_id, code, code_key, name, branch_id,
                 allocated, warn_percent, warn_amount, notes, owner_id, access)
             VALUES (",
                next_id!(funds),
                ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
            ),
            params![
                budget.0,
                fund.parent.map(|parent| parent.0),
                fund.code.as_str(),
                fund.code.key(),
                fund.name,
                fund.branch.map(|branch| branch.0),
                fund.allocated.millionths(),
                fund.warn_percent.map(Percent::hundredths),
                fund.warn_amount.map(Amount::millionths),
                fund.notes,
                owner.map(|owner| owner.0),
                fund.access.as_str(),
            ],
        )
        .map_err(storage)?;
    let id = FundId(connection.last_insert_rowid());
    set_users(connection, id, users)?;
    Ok(id)
}

/// Saves the fund `id`, moving it when its parent changes.
pub(crate) fn edit(
    connection: &Connection,
    editor: Option<&Editor>,
    id: FundId,
    draft: &FundDraft,
) -> Checked<BudgetOutput> {
    let fund = draft.fund.clone().checked().map_err(refused)?;
    let before = stored(connection, id)?;
    let total = open_budget(connection, before.budget)?;
    check_editor(editor, &before)?;
    let tree = tree(connection, before.budget)?;
    if let Some(parent) = fund.parent {
        tree.check_parent(Some(id), parent).map_err(refused)?;
        check_editor(editor, &stored(connection, parent)?)?;
    }
    tree.check_amount(total, Some(id), fund.parent, fund.allocated)
        .map_err(refused)?;
    check_names(connection, before.budget, Some(id), &fund, draft)?;
    connection
        .execute(
            "UPDATE funds SET parent_id = ?2, code = ?3, code_key = ?4, name = ?5, branch_id = ?6,
                 allocated = ?7, warn_percent = ?8, warn_amount = ?9, notes = ?10, owner_id = ?11,
                 access = ?12
             WHERE id = ?1",
            params![
                id.0,
                fund.parent.map(|parent| parent.0),
                fund.code.as_str(),
                fund.code.key(),
                fund.name,
                fund.branch.map(|branch| branch.0),
                fund.allocated.millionths(),
                fund.warn_percent.map(Percent::hundredths),
                fund.warn_amount.map(Amount::millionths),
                fund.notes,
                draft.owner.map(|owner| owner.0),
                fund.access.as_str(),
            ],
        )
        .map_err(storage)?;
    set_users(connection, id, &draft.users)?;
    Ok(BudgetOutput::FundSaved(id))
}

/// Deletes the fund `id` when no fund hangs under it (item 13).
pub(crate) fn delete(
    connection: &Connection,
    editor: Option<&Editor>,
    id: FundId,
) -> Checked<BudgetOutput> {
    let before = stored(connection, id)?;
    open_budget(connection, before.budget)?;
    check_editor(editor, &before)?;
    if tree(connection, before.budget)?.has_children(id) {
        return Err(refused(FundRefusal::HasChildren));
    }
    let lines = crate::order_lines::lines_of_fund(connection, id).map_err(storage)?;
    if lines > 0 {
        return Err(refused(BudgetChangeRefusal::FundHasLines { lines }));
    }
    let invoices = crate::invoices::count_for_fund(connection, id).map_err(storage)?;
    if invoices > 0 {
        return Err(refused(BudgetChangeRefusal::FundHasInvoices { invoices }));
    }
    connection
        .execute("DELETE FROM funds WHERE id = ?1", [id.0])
        .map_err(storage)?;
    Ok(BudgetOutput::FundDeleted(id))
}

/// The total of `budget`, refusing an unknown or locked budget (item 8).
fn open_budget(connection: &Connection, budget: BudgetId) -> Checked<Option<Amount>> {
    let found: Option<(Option<i64>, bool)> = connection
        .query_row(
            "SELECT total, locked FROM budgets WHERE id = ?1",
            [budget.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let (total, locked) =
        found.ok_or_else(|| refused(BudgetChangeRefusal::UnknownBudget(budget)))?;
    if locked {
        return Err(refused(BudgetChangeRefusal::Locked));
    }
    total
        .map(Amount::from_millionths)
        .transpose()
        .map_err(|error| storage(conversion(0, &error)))
}

/// The code is free in the budget, and the branch and staff named exist.
fn check_names(
    connection: &Connection,
    budget: BudgetId,
    except: Option<FundId>,
    fund: &Fund,
    draft: &FundDraft,
) -> Checked<()> {
    let taken: bool = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM funds
                           WHERE budget_id = ?1 AND code_key = ?2 AND id IS NOT ?3)",
            params![budget.0, fund.code.key(), except.map(|id| id.0)],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if taken {
        return Err(refused(BudgetChangeRefusal::CodeTaken(fund.code.clone())));
    }
    let exists = |sql: &str, id: i64| -> Checked<bool> {
        connection
            .query_row(sql, [id], |row| row.get(0))
            .map_err(storage)
    };
    if let Some(branch) = fund.branch
        && !exists(
            "SELECT EXISTS(SELECT 1 FROM branches WHERE id = ?1)",
            branch.0,
        )?
    {
        return Err(refused(BudgetChangeRefusal::UnknownBranch(branch)));
    }
    for staff in draft.owner.iter().chain(&draft.users) {
        if !exists(
            "SELECT EXISTS(SELECT 1 FROM staff_accounts WHERE id = ?1)",
            staff.0,
        )? {
            return Err(refused(BudgetChangeRefusal::UnknownStaff(*staff)));
        }
    }
    Ok(())
}

fn set_users(connection: &Connection, fund: FundId, users: &BTreeSet<StaffId>) -> Checked<()> {
    connection
        .execute("DELETE FROM fund_users WHERE fund_id = ?1", [fund.0])
        .map_err(storage)?;
    for user in users {
        connection
            .execute(
                "INSERT INTO fund_users (fund_id, staff_id) VALUES (?1, ?2)",
                [fund.0, user.0],
            )
            .map_err(storage)?;
    }
    Ok(())
}

fn tree(connection: &Connection, budget: BudgetId) -> Checked<FundTree> {
    let mut statement = connection
        .prepare("SELECT id, parent_id, allocated FROM funds WHERE budget_id = ?1")
        .map_err(storage)?;
    statement
        .query_map([budget.0], |row| {
            let allocated: i64 = row.get(2)?;
            Ok(FundNode {
                id: FundId(row.get(0)?),
                parent: row.get::<_, Option<i64>>(1)?.map(FundId),
                allocated: Amount::from_millionths(allocated)
                    .map_err(|error| conversion(2, &error))?,
            })
        })
        .map_err(storage)?
        .collect::<Result<_, _>>()
        .map_err(storage)
}

fn stored(connection: &Connection, id: FundId) -> Checked<Stored> {
    let found = connection
        .query_row(
            "SELECT budget_id, access, owner_id, branch_id FROM funds WHERE id = ?1",
            [id.0],
            |row| {
                let access: String = row.get(1)?;
                Ok(Stored {
                    budget: BudgetId(row.get(0)?),
                    access: FundAccess::from_name(&access).ok_or_else(|| conversion(1, &access))?,
                    owner: row.get::<_, Option<i64>>(2)?.map(StaffId),
                    users: Vec::new(),
                    branch: row.get::<_, Option<i64>>(3)?.map(BranchId),
                })
            },
        )
        .optional()
        .map_err(storage)?;
    let mut stored = found.ok_or_else(|| refused(BudgetChangeRefusal::UnknownFund(id)))?;
    stored.users = users_of(connection, id).map_err(storage)?;
    Ok(stored)
}

/// Refuses an edit of fund `id` when it is not as `read` any more (budgets.md, item 28).
pub(crate) fn unchanged(
    connection: &Connection,
    id: FundId,
    read: Option<&ReadMark>,
) -> Checked<()> {
    let Some(read) = read else {
        return Ok(());
    };
    let budget = stored(connection, id)?.budget;
    let funds = read_funds(connection, budget).map_err(storage)?;
    match funds.iter().find(|line| line.id == id) {
        Some(line) if ReadMark::of(&line.draft) != *read => {
            Err(refused(BudgetChangeRefusal::Stale))
        }
        _ => Ok(()),
    }
}

/// Whether the staff member `actor` may name the fund `id` on a purchase suggestion:
/// they hold an acquisitions permission (`budgets`, `funds` or `all_funds`) and may use
/// the fund, without a desk (budgets.md, items 12 and 21); `None` when no fund has `id`.
///
/// Koha: `C4::Budgets::CanUserUseBudget`, which offers no fund to staff without an
/// acquisitions permission.
pub(crate) fn may_name(
    connection: &Connection,
    id: FundId,
    actor: StaffId,
) -> Result<Option<bool>, rusqlite::Error> {
    may_use_with(
        connection,
        id,
        actor,
        &[Permission::AllFunds, Permission::Funds, Permission::Budgets],
    )
}

/// Whether the staff member `actor` may order from the fund `id`: they hold an
/// acquisitions permission, ordering ones included, and may use the fund, without a desk
/// (orders.md, item 11); `None` when no fund has `id`.
///
/// Koha: `C4::Budgets::CanUserUseBudget`, which any acquisitions permission passes to the
/// fund's own rule.
pub(crate) fn may_order_from(
    connection: &Connection,
    id: FundId,
    actor: StaffId,
) -> Result<Option<bool>, rusqlite::Error> {
    may_use_with(
        connection,
        id,
        actor,
        &[
            Permission::AllFunds,
            Permission::Funds,
            Permission::Budgets,
            Permission::Orders,
            Permission::AllOrders,
        ],
    )
}

/// Whether the staff member `actor` may receive copies into the fund `id`: they hold an
/// acquisitions permission, `receive` included, and may use the fund, without a desk
/// (receiving.md, item 14); `None` when no fund has `id`.
///
/// Koha: `acqui/orderreceive.pl` offers the funds `CanUserUseBudget` passes.
pub(crate) fn may_receive_into(
    connection: &Connection,
    id: FundId,
    actor: StaffId,
) -> Result<Option<bool>, rusqlite::Error> {
    may_use_with(
        connection,
        id,
        actor,
        &[
            Permission::AllFunds,
            Permission::Funds,
            Permission::Budgets,
            Permission::Orders,
            Permission::AllOrders,
            Permission::ReceiveOrders,
        ],
    )
}

/// Whether the staff member `actor` may charge an invoice's shipping cost or adjustment to
/// the fund `id`: they hold an acquisitions permission, invoice ones and `receive`
/// included, and may use the fund, without a desk (receiving.md, items 1 and 19); `None`
/// when no fund has `id`.
///
/// Koha: `acqui/invoice.pl` and `parcels.pl` (with `order_receive`) offer the funds
/// `CanUserUseBudget` passes.
pub(crate) fn may_charge_invoice(
    connection: &Connection,
    id: FundId,
    actor: StaffId,
) -> Result<Option<bool>, rusqlite::Error> {
    may_use_with(
        connection,
        id,
        actor,
        &[
            Permission::AllFunds,
            Permission::Funds,
            Permission::Budgets,
            Permission::Orders,
            Permission::AllOrders,
            Permission::Invoices,
            Permission::ReceiveOrders,
        ],
    )
}

/// Whether `actor`, holding one of `gate`, may use the fund `id`; `None` when no fund has
/// `id`.
fn may_use_with(
    connection: &Connection,
    id: FundId,
    actor: StaffId,
    gate: &[Permission],
) -> Result<Option<bool>, rusqlite::Error> {
    let found = connection
        .query_row(
            "SELECT access, owner_id, branch_id FROM funds WHERE id = ?1",
            [id.0],
            |row| {
                let access: String = row.get(0)?;
                Ok((
                    FundAccess::from_name(&access).ok_or_else(|| conversion(0, &access))?,
                    row.get::<_, Option<i64>>(1)?.map(StaffId),
                    row.get::<_, Option<i64>>(2)?.map(BranchId),
                ))
            },
        )
        .optional()?;
    let Some((access, owner, branch)) = found else {
        return Ok(None);
    };
    let held = |permission: &str| -> Result<bool, rusqlite::Error> {
        connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM staff_permissions WHERE staff_id = ?1 AND permission = ?2)",
            params![actor.0, permission],
            |row| row.get(0),
        )
    };
    let all_funds = held(Permission::AllFunds.as_str())?;
    let edits_funds = held(Permission::Funds.as_str())?;
    let mut gated = false;
    for permission in gate {
        gated = gated || held(permission.as_str())?;
    }
    if !gated {
        return Ok(Some(false));
    }
    let users = users_of(connection, id)?;
    let guard = FundGuard {
        access,
        owner: owner.as_ref(),
        users: &users,
        branch,
    };
    let spender = Spender {
        id: &actor,
        all_funds,
        edits_funds,
        desk: None,
    };
    Ok(Some(may_use(&guard, &spender)))
}

fn users_of(connection: &Connection, fund: FundId) -> Result<Vec<StaffId>, rusqlite::Error> {
    let mut statement = connection
        .prepare_cached("SELECT staff_id FROM fund_users WHERE fund_id = ?1 ORDER BY staff_id")?;
    statement
        .query_map([fund.0], |row| Ok(StaffId(row.get(0)?)))?
        .collect()
}

fn conversion(column: usize, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Text, error.to_string().into())
}

/// The funds of `budget`, by code without case.
pub(crate) fn read_funds(
    connection: &Connection,
    budget: BudgetId,
) -> Result<Vec<FundLine>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT id, parent_id, code, name, branch_id, allocated, warn_percent, warn_amount,
                notes, owner_id, access
         FROM funds WHERE budget_id = ?1 ORDER BY code_key, id",
    )?;
    let lines: Vec<(FundId, Fund, Option<StaffId>)> = statement
        .query_map([budget.0], |row| {
            Ok((
                FundId(row.get(0)?),
                fund_row(row)?,
                row.get::<_, Option<i64>>(9)?.map(StaffId),
            ))
        })?
        .collect::<Result<_, _>>()?;
    lines
        .into_iter()
        .map(|(id, fund, owner)| {
            Ok(FundLine {
                id,
                draft: FundDraft {
                    fund,
                    owner,
                    users: users_of(connection, id)?.into_iter().collect(),
                },
            })
        })
        .collect()
}

pub(crate) fn fund_row(row: &Row<'_>) -> Result<Fund, rusqlite::Error> {
    let code: String = row.get(2)?;
    let access: String = row.get(10)?;
    let amount = |column: usize| -> Result<Option<Amount>, rusqlite::Error> {
        row.get::<_, Option<i64>>(column)?
            .map(Amount::from_millionths)
            .transpose()
            .map_err(|error| conversion(column, &error))
    };
    Ok(Fund {
        code: FundCode::parse(&code).map_err(|error| conversion(2, &error))?,
        name: row.get(3)?,
        parent: row.get::<_, Option<i64>>(1)?.map(FundId),
        branch: row.get::<_, Option<i64>>(4)?.map(BranchId),
        allocated: amount(5)?.unwrap_or_default(),
        warn_percent: row
            .get::<_, Option<i64>>(6)?
            .map(Percent::from_hundredths)
            .transpose()
            .map_err(|error| conversion(6, &error))?,
        warn_amount: amount(7)?,
        notes: row.get(8)?,
        access: FundAccess::from_name(&access).ok_or_else(|| conversion(10, &access))?,
    })
}
