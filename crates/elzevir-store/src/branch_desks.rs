// SPDX-License-Identifier: GPL-3.0-or-later
//! The desks inside a branch, and the one where a hold waits
//! (docs/specs/circulation/branch-desks.md).

use elzevir_app::branch_desks::{
    BranchDesk, BranchDeskChange, BranchDeskChanged, BranchDeskId, BranchDeskRefusal, checked_name,
};
use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::HoldId;
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::{CommandFailed, StoreError};

/// Where the hold `h` is picked up, whose branch is `b`: the branch and, once the Item waits
/// at a desk, its name after it (item 14).
///
/// Koha: `waiting_holds.inc`, `holds-table.inc`.
pub(crate) const PICKUP: &str = "b.name || coalesce(', ' ||
    (SELECT k.name FROM branch_desks k WHERE k.id = h.branch_desk_id), '')";

/// Adds the desk of a waiting hold (migration 493), when it is not there yet.
pub(crate) fn add_column(connection: &Connection) -> rusqlite::Result<()> {
    let there = connection
        .prepare("SELECT 1 FROM pragma_table_info('holds') WHERE name = 'branch_desk_id'")?
        .exists([])?;
    if there {
        return Ok(());
    }
    connection.execute_batch("ALTER TABLE holds ADD COLUMN branch_desk_id INTEGER;")
}

/// Every desk, by the name of its branch and then its own.
pub(crate) fn all(connection: &Connection) -> rusqlite::Result<Vec<BranchDesk>> {
    connection
        .prepare_cached(
            "SELECT k.id, k.branch_id, k.name,
                    (SELECT count(*) FROM holds h WHERE h.branch_desk_id = k.id)
             FROM branch_desks k JOIN branches b ON b.id = k.branch_id
             ORDER BY b.name COLLATE NAMES, b.id, k.name COLLATE NAMES, k.id",
        )?
        .query_map([], |row| {
            Ok(BranchDesk {
                id: BranchDeskId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                name: row.get(2)?,
                waiting: row.get::<_, i64>(3)?.unsigned_abs(),
            })
        })?
        .collect()
}

/// Writes at which desk the hold waits: `desk` when it is one of `branch`, and none otherwise
/// (items 9 and 10).
///
/// Koha: `Koha::Hold::set_waiting`.
pub(crate) fn wait_at(
    connection: &Connection,
    HoldId(hold): HoldId,
    desk: Option<BranchDeskId>,
    BranchId(branch): BranchId,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE holds SET branch_desk_id =
             (SELECT id FROM branch_desks WHERE id = ?2 AND branch_id = ?3)
         WHERE id = ?1",
        params![hold, desk.map(|desk| desk.0), branch],
    )?;
    Ok(())
}

/// The desk where the hold waits, for the one that takes its place (item 12).
pub(crate) fn of_hold(
    connection: &Connection,
    HoldId(hold): HoldId,
) -> rusqlite::Result<Option<BranchDeskId>> {
    connection
        .query_row(
            "SELECT branch_desk_id FROM holds WHERE id = ?1",
            [hold],
            |row| row.get::<_, Option<i64>>(0),
        )
        .optional()
        .map(|desk| desk.flatten().map(BranchDeskId))
}

/// The branch and the name of a desk.
fn find(
    connection: &Connection,
    desk: BranchDeskId,
) -> rusqlite::Result<Option<(BranchId, String)>> {
    connection
        .query_row(
            "SELECT branch_id, name FROM branch_desks WHERE id = ?1",
            [desk.0],
            |row| Ok((BranchId(row.get(0)?), row.get(1)?)),
        )
        .optional()
}

/// The name to write for a desk of `branch`, no other desk's there.
fn settle(
    connection: &Connection,
    (name, branch): (&str, BranchId),
    own: Option<BranchDeskId>,
) -> rusqlite::Result<Result<String, BranchDeskRefusal>> {
    let name = match checked_name(name) {
        Ok(name) => name,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let taken = crate::names::taken(
        connection,
        "SELECT id, name FROM branch_desks WHERE branch_id = ?1",
        [branch.0],
        name,
        own.map(|own| own.0),
    )?;
    Ok(if taken {
        Err(BranchDeskRefusal::NameTaken(name.to_owned()))
    } else {
        Ok(name.to_owned())
    })
}

fn create(
    connection: &Connection,
    (name, branch): (&str, BranchId),
) -> rusqlite::Result<Result<BranchDeskChanged, BranchDeskRefusal>> {
    let known = connection
        .prepare_cached("SELECT 1 FROM branches WHERE id = ?1")?
        .exists([branch.0])?;
    if !known {
        return Ok(Err(BranchDeskRefusal::UnknownBranch));
    }
    let name = match settle(connection, (name, branch), None)? {
        Ok(name) => name,
        Err(refusal) => return Ok(Err(refusal)),
    };
    connection.execute(
        "INSERT INTO branch_desks (branch_id, name) VALUES (?1, ?2)",
        params![branch.0, name],
    )?;
    Ok(Ok(BranchDeskChanged {
        desk: BranchDeskId(connection.last_insert_rowid()),
        branch,
        left_without: 0,
    }))
}

/// Makes a desk of Koha's, unless the branch has one with its name; says whether it did
/// (item 16).
pub(crate) fn create_new(
    connection: &Connection,
    desk: (&str, BranchId),
) -> rusqlite::Result<bool> {
    create(connection, desk).map(|made| made.is_ok())
}

/// Says that a hold of Koha's waits at the desk of `branch` with this name (item 17).
pub(crate) fn wait_at_named(
    connection: &Connection,
    hold: i64,
    (name, branch): (&str, BranchId),
) -> rusqlite::Result<()> {
    let desk = all(connection)?
        .into_iter()
        .find(|desk| desk.branch == branch && elzevir_domain::names::same(&desk.name, name));
    connection
        .prepare_cached("UPDATE holds SET branch_desk_id = ?2 WHERE id = ?1")?
        .execute(params![hold, desk.map(|desk| desk.id.0)])
        .map(drop)
}

fn change(
    connection: &Connection,
    asked: &BranchDeskChange,
) -> rusqlite::Result<Result<BranchDeskChanged, BranchDeskRefusal>> {
    let (desk, name) = match asked {
        BranchDeskChange::Create { branch, name } => return create(connection, (name, *branch)),
        BranchDeskChange::Rename { desk, name } => (*desk, Some(name)),
        BranchDeskChange::Delete(desk) => (*desk, None),
    };
    let Some((branch, _)) = find(connection, desk)? else {
        return Ok(Err(BranchDeskRefusal::UnknownDesk));
    };
    let mut left_without = 0;
    if let Some(name) = name {
        let name = match settle(connection, (name, branch), Some(desk))? {
            Ok(name) => name,
            Err(refusal) => return Ok(Err(refusal)),
        };
        connection.execute(
            "UPDATE branch_desks SET name = ?2 WHERE id = ?1",
            params![desk.0, name],
        )?;
    } else {
        left_without = connection.execute(
            "UPDATE holds SET branch_desk_id = NULL WHERE branch_desk_id = ?1",
            [desk.0],
        )?;
        connection.execute("DELETE FROM branch_desks WHERE id = ?1", [desk.0])?;
    }
    Ok(Ok(BranchDeskChanged {
        desk,
        branch,
        left_without: u64::try_from(left_without).unwrap_or(u64::MAX),
    }))
}

/// Applies `circ.change_branch_desk`.
///
/// Koha: `admin/desks.pl`.
pub(crate) fn apply(
    connection: &Connection,
    asked: &BranchDeskChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    match change(connection, asked).map_err(StoreError::from)? {
        Ok(changed) => Ok(WriteOutput::Circulation(
            CirculationOutput::BranchDeskChanged(changed),
        )),
        Err(refusal) => Err(CommandFailed::Rejected(WriteRefusal::Circulation(
            CirculationRefusal::BranchDesk(refusal),
        ))),
    }
}
