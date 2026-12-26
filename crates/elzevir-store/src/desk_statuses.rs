// SPDX-License-Identifier: GPL-3.0-or-later
//! The "not for loan" status an Item gets when it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2a).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::desk_statuses::{
    DeskMoment, DeskStatusChange, DeskStatusRule, StatusMove, checked, checked_fills,
    checked_read_here,
};
use elzevir_domain::catalog::{ItemId, PolicyId};
use elzevir_domain::desk_status::at_the_desk;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::course_rules::current_policy;
use crate::{CommandFailed, StoreError};

/// Every rule, by moment, policy and status; the check-in and the rules for all come first.
pub(crate) fn read(connection: &Connection) -> rusqlite::Result<Vec<DeskStatusRule>> {
    connection
        .prepare_cached(
            "SELECT at_check_in, policy_id, from_status, to_status FROM desk_status_rules
             ORDER BY at_check_in DESC, coalesce(policy_id, 0), from_status",
        )?
        .query_map([], |row| {
            Ok(DeskStatusRule {
                moment: if row.get(0)? {
                    DeskMoment::CheckIn
                } else {
                    DeskMoment::CheckOut
                },
                policy: row.get::<_, Option<i64>>(1)?.map(PolicyId),
                from: row.get(2)?,
                to: row.get(3)?,
            })
        })?
        .collect()
}

/// Changes the status of `item` as the rules say for `moment`, and says what it did.
pub(crate) fn pass(
    connection: &Connection,
    moment: DeskMoment,
    (item, today): (i64, Date),
) -> rusqlite::Result<Option<StatusMove>> {
    let rules = read(connection)?;
    if rules.is_empty() {
        return Ok(None);
    }
    let (own, current) = connection
        .prepare_cached("SELECT policy_id, not_for_loan FROM items WHERE id = ?1")?
        .query_row([item], |row| Ok((PolicyId(row.get(0)?), row.get(1)?)))?;
    let policy = current_policy(connection, ItemId(item), own, today)?;
    let moved = at_the_desk(&rules, moment, policy, current);
    if let Some(StatusMove { to: Some(to), .. }) = moved {
        connection
            .prepare_cached(
                "UPDATE items SET not_for_loan = ?2, row_version = row_version + 1 WHERE id = ?1",
            )?
            .execute([item, to])?;
    }
    Ok(moved)
}

/// Takes the rule for this status out.
fn remove(
    connection: &Connection,
    (moment, policy, from): (DeskMoment, Option<PolicyId>, i64),
) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM desk_status_rules
         WHERE at_check_in = ?1 AND policy_id IS ?2 AND from_status = ?3",
        params![
            moment == DeskMoment::CheckIn,
            policy.map(|policy| policy.0),
            from
        ],
    )?;
    Ok(())
}

/// Writes `rule` in the place of the one for the same status.
pub(crate) fn write(connection: &Connection, rule: &DeskStatusRule) -> rusqlite::Result<()> {
    remove(connection, (rule.moment, rule.policy, rule.from))?;
    connection.execute(
        "INSERT INTO desk_status_rules (at_check_in, policy_id, from_status, to_status)
         VALUES (?1, ?2, ?3, ?4)",
        params![
            rule.moment == DeskMoment::CheckIn,
            rule.policy.map(|policy| policy.0),
            rule.from,
            rule.to
        ],
    )?;
    Ok(())
}

/// The statuses below zero whose Items fill no hold, in order (holds.md, item 13).
pub(crate) fn without_holds(connection: &Connection) -> rusqlite::Result<Vec<i64>> {
    connection
        .prepare_cached("SELECT status FROM statuses_without_holds ORDER BY status")?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Says whether an Item with `status` fills holds.
pub(crate) fn write_fills(
    connection: &Connection,
    status: i64,
    fills: bool,
) -> rusqlite::Result<()> {
    let sql = if fills {
        "DELETE FROM statuses_without_holds WHERE status = ?1"
    } else {
        "INSERT OR IGNORE INTO statuses_without_holds (status) VALUES (?1)"
    };
    connection.execute(sql, [status])?;
    Ok(())
}

/// The statuses whose Items are read at the library, in order (search-and-record.md, item
/// 4a).
pub(crate) fn read_here(connection: &Connection) -> rusqlite::Result<Vec<i64>> {
    connection
        .prepare_cached("SELECT status FROM statuses_read_here ORDER BY status")?
        .query_map([], |row| row.get(0))?
        .collect()
}

/// Says whether an Item with `status` is read at the library.
pub(crate) fn write_read_here(
    connection: &Connection,
    status: i64,
    read_here: bool,
) -> rusqlite::Result<()> {
    let sql = if read_here {
        "INSERT OR IGNORE INTO statuses_read_here (status) VALUES (?1)"
    } else {
        "DELETE FROM statuses_read_here WHERE status = ?1"
    };
    connection.execute(sql, [status])?;
    Ok(())
}

/// Applies `circ.change_desk_status`.
pub(crate) fn change(
    connection: &Connection,
    change: &DeskStatusChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let refused = |refusal| CommandFailed::Rejected(WriteRefusal::Circulation(refusal));
    match change {
        DeskStatusChange::Set(rule) => {
            checked(rule).map_err(|refusal| refused(refusal.into()))?;
            let known: bool = connection
                .query_row(
                    "SELECT ?1 IS NULL
                         OR EXISTS (SELECT 1 FROM circulation_policies WHERE id = ?1)",
                    [rule.policy.map(|policy| policy.0)],
                    |row| row.get(0),
                )
                .map_err(StoreError::from)?;
            if !known {
                return Err(refused(CirculationRefusal::UnknownPolicy));
            }
            write(connection, rule).map_err(StoreError::from)?;
        }
        DeskStatusChange::Remove {
            moment,
            policy,
            from,
        } => remove(connection, (*moment, *policy, *from)).map_err(StoreError::from)?,
        DeskStatusChange::FillsHolds { status, fills } => {
            checked_fills(*status).map_err(|refusal| refused(refusal.into()))?;
            write_fills(connection, *status, *fills).map_err(StoreError::from)?;
        }
        DeskStatusChange::ReadHere { status, read_here } => {
            checked_read_here(*status).map_err(|refusal| refused(refusal.into()))?;
            write_read_here(connection, *status, *read_here).map_err(StoreError::from)?;
        }
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::DeskStatusChanged,
    ))
}
