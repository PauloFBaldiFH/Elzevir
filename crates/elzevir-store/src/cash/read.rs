// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the cash registers and their sessions.

use elzevir_app::cash::{
    ByAt, CashCount, CashMovement, CashRegister, CashRegisterId, CashSession, CashSessionId,
    MethodTakings, RegisterDetails, SessionState,
};
use elzevir_domain::cash::{CashEntry, expected as should_have};
use elzevir_domain::catalog::{BranchId, Money};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

const REGISTERS: &str = "SELECT r.id, r.branch_id, r.name, r.description, r.float, r.is_default,
        r.is_archived, r.row_version,
        (SELECT s.id FROM cash_sessions s WHERE s.register_id = r.id AND s.state = 'open')
     FROM cash_registers r";

fn register_of(row: &Row<'_>) -> rusqlite::Result<CashRegister> {
    Ok(CashRegister {
        id: CashRegisterId(row.get(0)?),
        branch: BranchId(row.get(1)?),
        details: RegisterDetails {
            name: row.get(2)?,
            description: row.get(3)?,
            float: Money(row.get(4)?),
        },
        is_default: row.get(5)?,
        archived: row.get(6)?,
        row_version: row.get(7)?,
        open: row.get::<_, Option<i64>>(8)?.map(CashSessionId),
        waiting: Vec::new(),
    })
}

/// `register` with its sessions that wait for the reason of a difference.
fn with_waiting(
    connection: &Connection,
    mut register: CashRegister,
) -> rusqlite::Result<CashRegister> {
    register.waiting = connection
        .prepare_cached(
            "SELECT id FROM cash_sessions WHERE register_id = ?1 AND state = 'counted' ORDER BY id",
        )?
        .query_map([register.id.0], |row| row.get(0).map(CashSessionId))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(register)
}

pub(super) fn register(
    connection: &Connection,
    register: CashRegisterId,
) -> rusqlite::Result<Option<CashRegister>> {
    connection
        .prepare_cached(&format!("{REGISTERS} WHERE r.id = ?1"))?
        .query_row([register.0], register_of)
        .optional()?
        .map(|found| with_waiting(connection, found))
        .transpose()
}

pub(super) fn registers(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<Vec<CashRegister>> {
    let read = connection
        .prepare_cached(&format!(
            "{REGISTERS} JOIN branches b ON b.id = r.branch_id
             WHERE ?1 IS NULL OR r.branch_id = ?1 ORDER BY b.name, b.id, r.name, r.id"
        ))?
        .query_map([branch.map(|branch| branch.0)], register_of)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    read.into_iter()
        .map(|register| with_waiting(connection, register))
        .collect()
}

/// Who and when, from the two columns starting at `from`.
fn by_at(row: &Row<'_>, from: usize) -> rusqlite::Result<ByAt> {
    Ok(ByAt {
        by: row.get(from)?,
        at: row.get(from + 1)?,
    })
}

pub(super) fn opened(connection: &Connection, session: CashSessionId) -> rusqlite::Result<ByAt> {
    connection
        .prepare_cached(
            "SELECT a.login, s.opened_at FROM cash_sessions s
             LEFT JOIN staff_accounts a ON a.id = s.opened_by WHERE s.id = ?1",
        )?
        .query_row([session.0], |row| by_at(row, 0))
}

/// What should be in the drawer now (item 28).
pub(super) fn expected(connection: &Connection, session: CashSessionId) -> rusqlite::Result<Money> {
    let float = connection
        .prepare_cached("SELECT float FROM cash_sessions WHERE id = ?1")?
        .query_row([session.0], |row| row.get(0).map(Money))?;
    let mut entries: Vec<CashEntry> = connection
        .prepare_cached(
            "SELECT l.amount, c.in_drawer FROM cash_session_lines c
             JOIN account_lines l ON l.id = c.line_id WHERE c.session_id = ?1",
        )?
        .query_map([session.0], |row| {
            Ok(CashEntry::Line {
                amount: Money(row.get(0)?),
                in_drawer: row.get(1)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut movements =
        connection.prepare_cached("SELECT amount FROM cash_movements WHERE session_id = ?1")?;
    for amount in movements.query_map([session.0], |row| row.get(0).map(Money))? {
        entries.push(CashEntry::Movement(amount?));
    }
    Ok(should_have(float, entries))
}

/// A void has the method of the payment it takes back.
fn takings(
    connection: &Connection,
    session: CashSessionId,
) -> rusqlite::Result<Vec<MethodTakings>> {
    connection
        .prepare_cached(
            "WITH lines AS (
                 SELECT c.in_drawer, l.amount,
                        CASE l.debit_type WHEN 'VOID' THEN
                            (SELECT p.payment_method FROM account_offsets o
                             JOIN account_lines p ON p.id = o.credit_id
                             WHERE o.debit_id = l.id AND o.kind = 'APPLY')
                        ELSE l.payment_method END AS method
                 FROM cash_session_lines c JOIN account_lines l ON l.id = c.line_id
                 WHERE c.session_id = ?1)
             SELECT method, in_drawer, -sum(min(amount, 0)), sum(max(amount, 0))
             FROM lines GROUP BY method, in_drawer
             ORDER BY in_drawer DESC, method IS NULL, method COLLATE NOCASE, method",
        )?
        .query_map([session.0], |row| {
            Ok(MethodTakings {
                method: row.get(0)?,
                in_drawer: row.get(1)?,
                received: Money(row.get(2)?),
                given_back: Money(row.get(3)?),
            })
        })?
        .collect()
}

fn movements(
    connection: &Connection,
    session: CashSessionId,
) -> rusqlite::Result<Vec<CashMovement>> {
    connection
        .prepare_cached(
            "SELECT m.amount, m.reason, a.login, m.moved_at FROM cash_movements m
             LEFT JOIN staff_accounts a ON a.id = m.moved_by
             WHERE m.session_id = ?1 ORDER BY m.id",
        )?
        .query_map([session.0], |row| {
            Ok(CashMovement {
                amount: Money(row.get(0)?),
                reason: row.get(1)?,
                done: by_at(row, 2)?,
            })
        })?
        .collect()
}

fn counts(connection: &Connection, session: CashSessionId) -> rusqlite::Result<Vec<CashCount>> {
    connection
        .prepare_cached(
            "SELECT c.counted, a.login, c.counted_at FROM cash_counts c
             LEFT JOIN staff_accounts a ON a.id = c.counted_by
             WHERE c.session_id = ?1 ORDER BY c.number",
        )?
        .query_map([session.0], |row| {
            Ok(CashCount {
                counted: Money(row.get(0)?),
                done: by_at(row, 1)?,
            })
        })?
        .collect()
}

pub(super) fn session(
    connection: &Connection,
    id: CashSessionId,
) -> rusqlite::Result<Option<CashSession>> {
    let found = connection
        .prepare_cached(
            "SELECT s.register_id, r.branch_id, s.state, s.float, o.login, s.opened_at,
                    s.expected, s.closed_at, c.login, s.closed_at, s.reason
             FROM cash_sessions s JOIN cash_registers r ON r.id = s.register_id
             LEFT JOIN staff_accounts o ON o.id = s.opened_by
             LEFT JOIN staff_accounts c ON c.id = s.closed_by
             WHERE s.id = ?1",
        )?
        .query_row(params![id.0], |row| {
            let state: String = row.get(2)?;
            let closed: Option<String> = row.get(7)?;
            Ok(CashSession {
                id,
                register: CashRegisterId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                // The table's own check allows no other name.
                state: SessionState::parse(&state).unwrap_or(SessionState::Closed),
                float: Money(row.get(3)?),
                opened: by_at(row, 4)?,
                takings: Vec::new(),
                movements: Vec::new(),
                counts: Vec::new(),
                expected: row.get::<_, Option<i64>>(6)?.map(Money),
                closed: closed.map(|_| by_at(row, 8)).transpose()?,
                reason: row.get(10)?,
            })
        })
        .optional()?;
    let Some(mut found) = found else {
        return Ok(None);
    };
    found.takings = takings(connection, id)?;
    found.movements = movements(connection, id)?;
    found.counts = counts(connection, id)?;
    Ok(Some(found))
}
