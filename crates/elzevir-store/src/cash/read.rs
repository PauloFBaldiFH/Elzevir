// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading the cash registers and their sessions.

use elzevir_app::cash::{
    ByAt, CashCount, CashMovement, CashRegister, CashRegisterId, CashSession, CashSessionId,
    CashUse, CashUses, EndedUse, KindTakings, MethodTakings, RegisterDetails, SessionState,
    USES_PAGE_SIZE,
};
use elzevir_app::reports::Period;
use elzevir_domain::account::DebitType;
use elzevir_domain::cash::{CashEntry, expected as should_have};
use elzevir_domain::catalog::{BranchId, Money};
use std::collections::BTreeMap;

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
             WHERE ?1 IS NULL OR r.branch_id = ?1 ORDER BY b.name COLLATE NAMES, b.id, r.name COLLATE NAMES, r.id"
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
             ORDER BY in_drawer DESC, method IS NULL, method COLLATE NAMES, method",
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

/// What the money was for (item 40). A payment is divided as it was when it was received: a
/// credit left over and spent another day changes no session. A void takes back that same
/// division, and a payout is of the charge that was refunded.
///
/// Koha: `Koha::Cash::Register::Cashup::summary`
fn kinds(connection: &Connection, session: CashSessionId) -> rusqlite::Result<Vec<KindTakings>> {
    let pieces: Vec<(i64, i64, Option<String>, i64)> = connection
        .prepare_cached(
            "WITH lines AS MATERIALIZED (
                 SELECT l.id, l.amount, l.debit_type FROM cash_session_lines c
                 JOIN account_lines l ON l.id = c.line_id WHERE c.session_id = ?1),
             credits AS MATERIALIZED (
                 SELECT l.id, l.amount, l.debit_type, coalesce(o.credit_id, l.id) AS credit
                 FROM lines l LEFT JOIN account_offsets o
                     ON l.debit_type IS NOT NULL AND o.debit_id = l.id AND o.kind = 'APPLY')
             SELECT c.id, c.amount, p.debit_type,
                    CASE c.debit_type WHEN 'PAYOUT' THEN c.amount ELSE -p.amount END
             FROM credits c JOIN account_lines made ON made.id = c.credit
             LEFT JOIN (SELECT o.credit_id, o.amount, o.created_at, d.debit_type
                        FROM account_offsets o JOIN account_lines d ON d.id = o.debit_id
                        WHERE o.kind = 'APPLY' AND d.debit_type NOT IN ('VOID', 'PAYOUT')
                          AND o.credit_id IN (SELECT credit FROM credits)) p
                 ON p.credit_id = c.credit AND p.created_at = made.created_at",
        )?
        .query_map([session.0], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get::<_, Option<i64>>(3)?.unwrap_or(0),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    // By the code of the charge; the empty one, which no charge has, is money for none.
    let mut kinds: BTreeMap<String, KindTakings> = BTreeMap::new();
    let mut add = |code: Option<String>, amount: i64, cents: i64| {
        if cents == 0 {
            return;
        }
        let kind = code.as_deref().and_then(DebitType::from_code);
        let of = kinds
            .entry(kind.map_or("", DebitType::code).to_owned())
            .or_insert(KindTakings {
                kind,
                received: Money(0),
                given_back: Money(0),
            });
        let side = if amount < 0 {
            &mut of.received
        } else {
            &mut of.given_back
        };
        side.0 += cents;
    };
    let mut left: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    for (line, amount, code, cents) in pieces {
        left.entry(line).or_insert((amount, amount.abs())).1 -= cents;
        add(code, amount, cents);
    }
    for (amount, cents) in left.into_values() {
        add(None, amount, cents);
    }
    let without = kinds.remove("");
    Ok(kinds.into_values().chain(without).collect())
}

/// The uses of a register, the latest first (item 41).
pub(super) fn uses(
    connection: &Connection,
    register: CashRegisterId,
    offset: usize,
) -> rusqlite::Result<CashUses> {
    let total: i64 = connection
        .prepare_cached("SELECT count(*) FROM cash_sessions WHERE register_id = ?1")?
        .query_row([register.0], |row| row.get(0))?;
    // An offset past what the database counts is past every use.
    let offset = i64::try_from(offset).unwrap_or(i64::MAX);
    let limit = i64::try_from(USES_PAGE_SIZE).unwrap_or(i64::MAX);
    let uses = connection
        .prepare_cached(
            "SELECT s.id, s.state, o.login, s.opened_at, c.login, s.closed_at, s.expected,
                    (SELECT n.counted FROM cash_counts n WHERE n.session_id = s.id
                     ORDER BY n.number DESC LIMIT 1)
             FROM cash_sessions s
             LEFT JOIN staff_accounts o ON o.id = s.opened_by
             LEFT JOIN staff_accounts c ON c.id = s.closed_by
             WHERE s.register_id = ?1 ORDER BY s.id DESC LIMIT ?2 OFFSET ?3",
        )?
        .query_map(params![register.0, limit, offset], |row| {
            let closed: Option<String> = row.get(5)?;
            Ok(CashUse {
                id: CashSessionId(row.get(0)?),
                state: state(&row.get::<_, String>(1)?),
                opened: by_at(row, 2)?,
                closed: closed.map(|_| by_at(row, 4)).transpose()?,
                expected: row.get::<_, Option<i64>>(6)?.map(Money),
                counted: row.get::<_, Option<i64>>(7)?.map(Money),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(CashUses {
        uses,
        total: usize::try_from(total).unwrap_or(0),
    })
}

/// The uses that ended in `period` (item 43). The day is that of the first count, so that a
/// reason given the next morning moves no money to another day.
pub(super) fn ended(connection: &Connection, period: Period) -> rusqlite::Result<Vec<EndedUse>> {
    connection
        .prepare_cached(
            "WITH ended AS MATERIALIZED (
                 SELECT s.id, s.register_id, s.expected,
                        coalesce((SELECT n.counted_at FROM cash_counts n
                                  WHERE n.session_id = s.id AND n.number = 1), s.closed_at) AS at,
                        (SELECT n.counted FROM cash_counts n WHERE n.session_id = s.id
                         ORDER BY n.number DESC LIMIT 1) AS counted
                 FROM cash_sessions s WHERE s.state <> 'open')
             SELECT e.id, r.branch_id, r.name, e.at,
                    coalesce(sum(CASE WHEN c.in_drawer = 1 THEN -min(l.amount, 0) END), 0),
                    coalesce(sum(CASE WHEN c.in_drawer = 0 THEN -min(l.amount, 0) END), 0),
                    coalesce(sum(max(l.amount, 0)), 0), e.expected, e.counted
             FROM ended e JOIN cash_registers r ON r.id = e.register_id
             JOIN branches b ON b.id = r.branch_id
             LEFT JOIN cash_session_lines c ON c.session_id = e.id
             LEFT JOIN account_lines l ON l.id = c.line_id
             WHERE substr(e.at, 1, 10) BETWEEN ?1 AND ?2
             GROUP BY e.id ORDER BY b.name COLLATE NAMES, b.id, r.name COLLATE NAMES, r.id, e.id",
        )?
        .query_map([period.from.to_string(), period.to.to_string()], |row| {
            let expected: Option<i64> = row.get(7)?;
            let counted: Option<i64> = row.get(8)?;
            Ok(EndedUse {
                id: CashSessionId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                register: row.get(2)?,
                ended_at: row.get(3)?,
                in_drawer: Money(row.get(4)?),
                other: Money(row.get(5)?),
                given_back: Money(row.get(6)?),
                counted: expected.map(Money).zip(counted.map(Money)),
            })
        })?
        .collect()
}

/// The state stored; the table's own check allows no other name.
fn state(stored: &str) -> SessionState {
    SessionState::parse(stored).unwrap_or(SessionState::Closed)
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
            let closed: Option<String> = row.get(7)?;
            Ok(CashSession {
                id,
                register: CashRegisterId(row.get(0)?),
                branch: BranchId(row.get(1)?),
                state: state(&row.get::<_, String>(2)?),
                float: Money(row.get(3)?),
                opened: by_at(row, 4)?,
                takings: Vec::new(),
                kinds: Vec::new(),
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
    if found.state != SessionState::Open {
        found.kinds = kinds(connection, id)?;
    }
    found.movements = movements(connection, id)?;
    found.counts = counts(connection, id)?;
    Ok(Some(found))
}
