// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a library keeps to who works at their home branch
//! (docs/specs/operations/staff-profiles.md, item 42e).

use elzevir_app::catalog::{CatalogCommand, CatalogRefusal, RecordItems};
use elzevir_app::circulation_rules::CirculationCommand;
use elzevir_app::commands::WriteCommand;
use elzevir_app::item_status::ItemStatusRefusal;
use elzevir_app::items::{ItemColumn, ItemFields, RowProblem, RowRefusal};
use elzevir_app::staff_profiles::Reach;
use elzevir_domain::catalog::{BranchId, ItemId};
use elzevir_domain::staff_policy::StaffPolicy;
use rusqlite::{Connection, OptionalExtension, params};

use crate::staff_profiles::{Failed, read_reach};
use crate::{StoreError, WriteTx};

/// The branches whose Items the sender of this command changes: every one, unless the
/// library chose to keep the Items of each branch apart and the account works at some
/// branches only.
///
/// Koha: `IndependentBranches`, which a superlibrarian passes.
pub(crate) fn kept_to(tx: &WriteTx<'_>) -> Result<Reach, StoreError> {
    match tx.actor() {
        Some(actor) => kept_to_actor(tx.connection(), actor),
        None => Ok(Reach::Everywhere),
    }
}

/// The same for the account `actor`, on a list.
pub(crate) fn kept_to_actor(connection: &Connection, actor: i64) -> Result<Reach, StoreError> {
    let reach = read_reach(connection, actor)?;
    if reach == Reach::Everywhere {
        return Ok(reach);
    }
    let row = crate::policy::staff_row(connection)?;
    Ok(if StaffPolicy::resolve(&row).branches_kept_apart().value {
        reach
    } else {
        Reach::Everywhere
    })
}

/// Whether `item` is of a branch out of `reach`. An Item that is not there is of none.
pub(crate) fn outside(
    connection: &Connection,
    reach: &Reach,
    item: ItemId,
) -> rusqlite::Result<bool> {
    if *reach == Reach::Everywhere {
        return Ok(false);
    }
    let home = connection
        .prepare_cached("SELECT home_branch FROM items WHERE id = ?1")?
        .query_row(params![item.0], |row| row.get(0).map(BranchId))
        .optional()?;
    Ok(home.is_some_and(|home| !reach.covers(home)))
}

/// Why a grid's row is refused, if it is: it changes an Item of another branch, or leaves
/// one there. The grid sends every row, so one of another branch that says what the Item
/// already has is no change.
///
/// Koha: `cataloguing/additem.pl`, whose table does not open an Item of another library
/// (`can_be_edited`) and whose form offers only the library of the session.
pub(crate) fn row_problem(
    connection: &Connection,
    reach: &Reach,
    item: Option<ItemId>,
    fields: &ItemFields,
) -> rusqlite::Result<Option<(ItemColumn, RowProblem)>> {
    if *reach == Reach::Everywhere {
        return Ok(None);
    }
    if let Some(item) = item
        && outside(connection, reach, item)?
    {
        let same: bool = connection
            .prepare_cached(
                "SELECT barcode IS ?2 AND inventory_number IS ?3 AND home_branch = ?4
                        AND holding_branch = ?5 AND policy_id = ?6 AND call_number IS ?7
                        AND sublocation_id IS ?8 AND collection_id IS ?9
                        AND copy_number IS ?10 AND price_cents IS ?11
                 FROM items WHERE id = ?1",
            )?
            .query_row(
                params![
                    item.0,
                    fields.barcode,
                    fields.inventory_number,
                    fields.home_branch.0,
                    fields.holding_branch.0,
                    fields.policy.0,
                    fields.call_number,
                    fields.location.map(|id| id.0),
                    fields.collection.map(|id| id.0),
                    fields.copy_number,
                    fields.price.map(|money| money.0),
                ],
                |row| row.get(0),
            )?;
        return Ok((!same).then_some((ItemColumn::Row, RowProblem::OtherBranch)));
    }
    Ok((!reach.covers(fields.home_branch))
        .then_some((ItemColumn::HomeBranch, RowProblem::OtherBranch)))
}

/// Refuses a command over one Item of another branch, and a new record with Items there.
/// The grid, the lists and the deletions say it Item by Item, where they check each one.
pub(crate) fn check(tx: &WriteTx<'_>, command: &WriteCommand) -> Result<(), Failed> {
    let connection = tx.connection();
    match command {
        WriteCommand::Catalog(CatalogCommand::MoveItem(change)) => {
            let reach = kept_to(tx)?;
            if outside(connection, &reach, change.item).map_err(StoreError::from)? {
                return Err(rows(vec![RowRefusal {
                    row: 0,
                    column: ItemColumn::Row,
                    problem: RowProblem::OtherBranch,
                }]));
            }
        }
        WriteCommand::Catalog(CatalogCommand::AddRecord(record)) => {
            let RecordItems::Native { native } = &record.items else {
                return Ok(());
            };
            let reach = kept_to(tx)?;
            let refused: Vec<_> = native
                .iter()
                .enumerate()
                .filter(|(_, item)| !reach.covers(item.fields.home_branch))
                .map(|(row, _)| RowRefusal {
                    row,
                    column: ItemColumn::HomeBranch,
                    problem: RowProblem::OtherBranch,
                })
                .collect();
            if !refused.is_empty() {
                return Err(rows(refused));
            }
        }
        WriteCommand::Circulation(CirculationCommand::SetItemStatus(change)) => {
            let reach = kept_to(tx)?;
            if outside(connection, &reach, change.item).map_err(StoreError::from)? {
                return Err(crate::item_status::refused(ItemStatusRefusal::OtherBranch));
            }
        }
        _ => {}
    }
    Ok(())
}

fn rows(refusals: Vec<RowRefusal>) -> Failed {
    crate::catalog::refused(CatalogRefusal::ItemRows(refusals))
}
