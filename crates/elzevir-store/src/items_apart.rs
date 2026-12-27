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
use elzevir_domain::hold::HoldsApart;
use elzevir_domain::policy::{CirculationPolicy, Resolved, Source};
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

/// The branches whose Items the sender of this command changes: those of [`kept_to`] and,
/// where branches are not kept apart, those of the groups that keep their Items to
/// themselves, when the account works at one of them (branch-groups.md, item 11c).
///
/// Koha: `Koha::Patron::can_edit_items_from`.
pub(crate) fn items_kept_to(tx: &WriteTx<'_>) -> Result<Reach, StoreError> {
    let connection = tx.connection();
    let Some(actor) = tx.actor() else {
        return Ok(Reach::Everywhere);
    };
    let reach = read_reach(connection, actor)?;
    let Reach::Only(own) = &reach else {
        return Ok(reach);
    };
    if kept_apart(connection)?.value {
        return Ok(reach);
    }
    let groups: Vec<_> = crate::branch_groups::changing_items(connection)?
        .into_iter()
        .filter(|group| group.iter().any(|branch| own.contains(branch)))
        .collect();
    Ok(if groups.is_empty() {
        Reach::Everywhere
    } else {
        reach.with_groups(groups.iter().map(Vec::as_slice))
    })
}

/// The same for the account `actor`, on a list.
pub(crate) fn kept_to_actor(connection: &Connection, actor: i64) -> Result<Reach, StoreError> {
    let reach = read_reach(connection, actor)?;
    if reach == Reach::Everywhere {
        return Ok(reach);
    }
    Ok(if kept_apart(connection)?.value {
        reach
    } else {
        Reach::Everywhere
    })
}

/// Whether the library keeps its branches apart (Koha: `IndependentBranches`).
pub(crate) fn kept_apart(connection: &Connection) -> rusqlite::Result<Resolved<bool>> {
    let row = crate::policy::staff_row(connection)?;
    Ok(StaffPolicy::resolve(&row).branches_kept_apart())
}

/// Where the choice comes from, when branches are kept apart from `actor`, which does not work
/// at every one.
pub(crate) fn limits(connection: &Connection, actor: i64) -> Result<Option<Source>, StoreError> {
    if read_reach(connection, actor)? == Reach::Everywhere {
        return Ok(None);
    }
    let apart = kept_apart(connection)?;
    Ok(apart.value.then_some(apart.source))
}

/// Which Items the holds of a patron may ask for, whoever asks; the pickup is any.
///
/// Koha: `C4::Reserves::CanItemBeReserved` (`IndependentBranches`,
/// `canreservefromotherbranches`), which a superlibrarian does not pass.
pub(crate) fn holds(
    connection: &Connection,
    policy: &CirculationPolicy,
) -> rusqlite::Result<HoldsApart> {
    let apart = !policy.hold_other_branches().value && kept_apart(connection)?.value;
    Ok(if apart {
        HoldsApart::AnyPickup
    } else {
        HoldsApart::No
    })
}

/// The same when the account `actor` places the hold of a patron of `branch`.
///
/// Koha: `Koha::Item::pickup_locations`, which a superlibrarian passes.
pub(crate) fn holds_by(
    connection: &Connection,
    apart: HoldsApart,
    (actor, branch): (i64, BranchId),
) -> Result<HoldsApart, StoreError> {
    if apart == HoldsApart::No {
        return Ok(apart);
    }
    Ok(match read_reach(connection, actor)? {
        Reach::Everywhere => apart,
        reach if reach.covers(branch) => HoldsApart::OwnPickup,
        Reach::Only(_) => HoldsApart::Nowhere,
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
            let reach = items_kept_to(tx)?;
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
            let reach = items_kept_to(tx)?;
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
            let reach = items_kept_to(tx)?;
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
