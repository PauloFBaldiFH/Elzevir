// SPDX-License-Identifier: GPL-3.0-or-later
//! The register of desk exception reasons on SQLite (migration 225;
//! docs/specs/circulation/desk-exceptions.md, items 4 to 7).

use elzevir_app::desk_exceptions::{
    DeskException, ExceptionReason, ExceptionReasonChange, ExceptionReasonId,
    ExceptionReasonRefusal,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::StoreError;

/// Whether a reason the desk offers, other than `id`, has `name`, ignoring case.
fn taken(connection: &Connection, name: &str, id: Option<i64>) -> rusqlite::Result<bool> {
    connection
        .query_row(
            "SELECT 1 FROM desk_exception_reasons
              WHERE name = ?1 COLLATE NOCASE AND retired = 0 AND id IS NOT ?2",
            params![name, id],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
}

/// Applies a change to the register (items 4 and 5): `Ok(Err(_))` is a refusal.
pub(crate) fn change(
    connection: &Connection,
    change: &ExceptionReasonChange,
) -> Result<Result<(), ExceptionReasonRefusal>, StoreError> {
    let change = match change.clone().checked() {
        Ok(change) => change,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let changed = match &change {
        ExceptionReasonChange::Add { name } => {
            if taken(connection, name, None)? {
                return Ok(Err(ExceptionReasonRefusal::Taken));
            }
            connection.execute(
                "INSERT INTO desk_exception_reasons (name) VALUES (?1)",
                [name],
            )?
        }
        ExceptionReasonChange::Rename { id, name } => {
            if taken(connection, name, Some(id.0))? {
                return Ok(Err(ExceptionReasonRefusal::Taken));
            }
            connection.execute(
                "UPDATE desk_exception_reasons SET name = ?2 WHERE id = ?1 AND retired = 0",
                params![id.0, name],
            )?
        }
        ExceptionReasonChange::Retire { id, name } => connection.execute(
            "UPDATE desk_exception_reasons SET retired = 1
              WHERE id = ?1 AND name = ?2 AND retired = 0",
            params![id.0, name],
        )?,
    };
    Ok(if changed == 0 {
        Err(ExceptionReasonRefusal::Unknown)
    } else {
        Ok(())
    })
}

/// Whether the exception, if there is one, comes from an account that may open it: the one
/// that operates, or the one that authorized it on the spot (desk-exceptions.md, items 11
/// and 39). The permission of the second, and that it holds at `desk`, are read now,
/// whatever the page checked before; a hold belongs to no desk.
pub(crate) fn allowed(
    connection: &Connection,
    (actor, desk): (Option<i64>, Option<BranchId>),
    exception: Option<&DeskException>,
) -> Result<bool, StoreError> {
    let Some(authorizer) = exception.and_then(|exception| exception.authorized_by.as_ref()) else {
        return may_open(connection, actor);
    };
    let holds = matches!(
        crate::staff_profiles::standing(connection, authorizer.id.0)?,
        crate::staff_profiles::Standing::Active(granted)
            if granted.contains(&Permission::DeskException)
    );
    Ok(match desk {
        Some(desk) if holds => {
            crate::staff_profiles::read_reach(connection, authorizer.id.0)?.covers(desk)
        }
        _ => holds,
    })
}

/// Whether the account may open a desk exception (desk-exceptions.md, item 11). No account
/// is the code itself (tests, the command line), as for every command.
fn may_open(connection: &Connection, actor: Option<i64>) -> Result<bool, StoreError> {
    let Some(actor) = actor else {
        return Ok(true);
    };
    Ok(match crate::staff_profiles::standing(connection, actor)? {
        crate::staff_profiles::Standing::Active(granted) => {
            granted.contains(&Permission::DeskException)
        }
        _ => true,
    })
}

/// Every reason of the register, retired ones too, by name.
pub(crate) fn all(connection: &Connection) -> rusqlite::Result<Vec<ExceptionReason>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, name, retired FROM desk_exception_reasons
          ORDER BY name COLLATE NOCASE, id",
    )?;
    statement
        .query_map([], |row| {
            Ok(ExceptionReason {
                id: ExceptionReasonId(row.get(0)?),
                name: row.get(1)?,
                retired: row.get(2)?,
            })
        })?
        .collect()
}
