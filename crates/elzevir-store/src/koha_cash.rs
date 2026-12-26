// SPDX-License-Identifier: GPL-3.0-or-later
//! `koha.bring_cash`: a cash register of Koha with its cash-ups, and the session of each
//! account line (docs/specs/circulation/cash-register.md, item 44).

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::koha_migration::{KohaCashMigrated, KohaCashPlace, KohaCashRegister, KohaCashUp};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::places::{Coded, by_code};
use crate::{CommandFailed, StoreError, WriteTx};

/// Adds what is not here yet, so that a second run adds nothing.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    register: &KohaCashRegister,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    Ok(WriteOutput::KohaCashBrought(bring(
        tx.connection(),
        register,
    )?))
}

fn bring(
    connection: &Connection,
    register: &KohaCashRegister,
) -> Result<KohaCashMigrated, StoreError> {
    let mut done = KohaCashMigrated::default();
    let Some(branch) = by_code(connection, Coded::Branch, &register.branch)? else {
        done.registers_left = 1;
        return Ok(done);
    };
    let id = if let Some(id) = named(connection, branch, &register.details.name)? {
        id
    } else {
        // A branch has one default at most.
        connection.execute(
            "INSERT INTO cash_registers (branch_id, name, description, float, is_default,
                                         is_archived)
             VALUES (?1, ?2, ?3, ?4,
                     ?5 AND NOT EXISTS (SELECT 1 FROM cash_registers
                                        WHERE branch_id = ?1 AND is_default = 1), ?6)",
            params![
                branch,
                register.details.name,
                register.details.description,
                register.details.float.0,
                register.is_default,
                register.archived
            ],
        )?;
        done.registers = 1;
        connection.last_insert_rowid()
    };
    for cash_up in &register.cash_ups {
        done.cash_ups += close(connection, id, cash_up)?;
    }
    if let Some(since) = &register.open_since {
        // One counted here since the first run is not opened again.
        done.opened = connection.execute(
            "INSERT INTO cash_sessions (register_id, float, opened_at)
             SELECT ?1, ?2, ?3
             WHERE NOT EXISTS (SELECT 1 FROM cash_sessions s WHERE s.register_id = ?1
                               AND (s.state = 'open' OR s.opened_at = ?3)
                               AND (s.state <> 'closed' OR EXISTS
                                    (SELECT 1 FROM cash_counts c WHERE c.session_id = s.id)))",
            params![id, register.details.float.0, since],
        )?;
    }
    Ok(done)
}

fn named(connection: &Connection, branch: i64, name: &str) -> rusqlite::Result<Option<i64>> {
    connection
        .prepare_cached("SELECT id FROM cash_registers WHERE branch_id = ?1 AND name = ?2")?
        .query_row(params![branch, name], |row| row.get(0))
        .optional()
}

/// A cash-up as a closed session without a count.
fn close(connection: &Connection, register: i64, cash_up: &KohaCashUp) -> rusqlite::Result<usize> {
    connection.execute_cached(
        "INSERT INTO cash_sessions (register_id, state, float, opened_at, expected, closed_by,
                                    closed_at)
         SELECT ?1, 'closed', 0, ?2, ?3,
                (SELECT id FROM staff_accounts WHERE login = ?4), ?5
         WHERE NOT EXISTS (SELECT 1 FROM cash_sessions
                           WHERE register_id = ?1 AND closed_at = ?5)",
        params![
            register,
            cash_up.opened_at,
            cash_up.amount.0,
            cash_up.closed_by,
            cash_up.closed_at
        ],
    )
}

/// Gives `line` its session, when the register came.
pub(crate) fn keep(
    connection: &Connection,
    line: i64,
    place: &KohaCashPlace,
) -> Result<(), StoreError> {
    let Some(branch) = by_code(connection, Coded::Branch, &place.branch)? else {
        return Ok(());
    };
    connection.execute_cached(
        "INSERT INTO cash_session_lines (line_id, session_id, in_drawer)
         SELECT ?1, s.id, ?5
         FROM cash_registers r JOIN cash_sessions s ON s.register_id = r.id
         WHERE r.branch_id = ?2 AND r.name = ?3
           AND CASE WHEN ?4 IS NULL THEN s.state = 'open' ELSE s.closed_at = ?4 END",
        params![
            line,
            branch,
            place.register,
            place.closed_at,
            place.in_drawer
        ],
    )?;
    Ok(())
}
