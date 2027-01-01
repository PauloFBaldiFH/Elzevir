// SPDX-License-Identifier: GPL-3.0-or-later
//! The date of the computer in doubt, on SQLite (docs/specs/operations/clock.md). It has no
//! table of its own: the audit log says when the date was held and when it was let go.

use elzevir_app::clock_hold::{
    CLOCK_CAME_RIGHT, CLOCK_CONFIRMED, CLOCK_HELD, ClockHold, LOANS_SHOWN, LoanInDoubt,
    LoansInDoubt, StoredClock,
};
use elzevir_app::commands::WriteCommand;
use elzevir_app::system_health::HealthUnread;
use elzevir_app::tasks::TaskCommand;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::clock::doubt;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::pending::civil;
use crate::{ElzevirStore, WriteTx};

/// The line of the audit log that holds the date, with the hold; `None` when none does.
fn held(connection: &Connection) -> rusqlite::Result<Option<(i64, ClockHold)>> {
    held_until(connection, i64::MAX)
}

/// As [`held`], by the lines before `end`.
fn held_until(connection: &Connection, end: i64) -> rusqlite::Result<Option<(i64, ClockHold)>> {
    let latest = connection
        .prepare_cached(
            "SELECT seq, kind, command FROM audit_log WHERE kind IN (?1, ?2, ?3) AND seq < ?4
             ORDER BY seq DESC LIMIT 1",
        )?
        .query_row(
            params![CLOCK_HELD, CLOCK_CAME_RIGHT, CLOCK_CONFIRMED, end],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((seq, _, command)) = latest.filter(|(_, kind, _)| kind == CLOCK_HELD) else {
        return Ok(None);
    };
    match serde_json::from_str(&command) {
        Ok(WriteCommand::Tasks(TaskCommand::HoldForClock(hold))) => Ok(Some((seq, hold))),
        _ => Err(rusqlite::Error::InvalidColumnType(
            2,
            "command".to_owned(),
            rusqlite::types::Type::Text,
        )),
    }
}

/// Whether what depends on the date waits (item 5): asked before a fine at the desk.
pub(crate) fn is_held(connection: &Connection) -> rusqlite::Result<bool> {
    Ok(held(connection)?.is_some())
}

/// Whether the date was held when the command of `tx` came: its own line is already there.
pub(crate) fn was_held(tx: &WriteTx<'_>) -> rusqlite::Result<bool> {
    Ok(held_until(tx.connection(), tx.audit_seq())?.is_some())
}

/// The last moment a server that trusted its clock was seen working: a task began, or the date
/// was settled. A library whose server has run no task yet answers by its last change.
///
/// The audit log is read backwards, since the tasks leave a line every hour.
fn last_seen(connection: &Connection) -> rusqlite::Result<Option<Timestamp>> {
    let mut statement = connection.prepare_cached(
        "SELECT at FROM audit_log WHERE +kind IN ('tasks.begin', ?1, ?2) AND at IS NOT NULL
         ORDER BY seq DESC LIMIT 1",
    )?;
    let seen: Option<String> = statement
        .query_row([CLOCK_CAME_RIGHT, CLOCK_CONFIRMED], |row| row.get(0))
        .optional()?;
    let seen = match seen {
        Some(seen) => Some(seen),
        None => connection
            .prepare_cached(
                "SELECT at FROM audit_log WHERE at IS NOT NULL ORDER BY seq DESC LIMIT 1",
            )?
            .query_row([], |row| row.get(0))
            .optional()?,
    };
    Ok(seen.and_then(|at| at.parse().ok()))
}

fn doubted(connection: &Connection, now: Timestamp) -> rusqlite::Result<Option<ClockHold>> {
    let Some(last) = last_seen(connection)?.filter(|last| doubt(*last, now).is_some()) else {
        return Ok(None);
    };
    let (loan, renewal) = connection.query_row(
        "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'loans'), 0),
                coalesce((SELECT max(id) FROM loan_renewals), 0)",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(Some(ClockHold {
        last,
        found: now,
        loan,
        renewal,
    }))
}

/// Whether a person, at the desk, at a terminal or on the OPAC, changed anything after the
/// date was held. The accounts' own lines do not count: signing in dates nothing.
fn worked(connection: &Connection) -> rusqlite::Result<bool> {
    let Some((seq, _)) = held(connection)? else {
        return Ok(false);
    };
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM audit_log
                         WHERE seq > ?1 AND (actor IS NOT NULL OR kind LIKE 'circ.%')
                           AND kind NOT LIKE 'staff.%')",
        [seq],
        |row| row.get(0),
    )
}

/// The open loans made or renewed after the hold.
const IN_DOUBT: &str = "loans l WHERE l.id > ?1
     OR l.id IN (SELECT loan_id FROM loan_renewals WHERE id > ?2)";

fn in_doubt(connection: &Connection, hold: &ClockHold) -> rusqlite::Result<LoansInDoubt> {
    let since = params![hold.loan, hold.renewal];
    let total: i64 =
        connection.query_row(&format!("SELECT count(*) FROM {IN_DOUBT}"), since, |row| {
            row.get(0)
        })?;
    let first = connection
        .prepare_cached(&format!(
            "SELECT i.id, i.barcode, n.title, l.due
             FROM (SELECT * FROM {IN_DOUBT}) l JOIN items i ON i.id = l.item_id
                  JOIN instances n ON n.id = i.instance_id
             ORDER BY l.due, l.id LIMIT ?3"
        ))?
        .query_map(
            params![
                hold.loan,
                hold.renewal,
                i64::try_from(LOANS_SHOWN).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(LoanInDoubt {
                    item: ItemId(row.get(0)?),
                    barcode: row
                        .get::<_, Option<String>>(1)?
                        .filter(|barcode| !barcode.is_empty()),
                    title: row.get(2)?,
                    due: civil(&row.get::<_, String>(3)?, 3)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(LoansInDoubt {
        total: u64::try_from(total).unwrap_or(0),
        first,
    })
}

impl StoredClock for ElzevirStore {
    fn clock_hold(&self) -> Result<Option<ClockHold>, HealthUnread> {
        self.readers()
            .read(|c| held(c).map(|held| held.map(|(_, hold)| hold)))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn clock_doubt(&self, now: Timestamp) -> Result<Option<ClockHold>, HealthUnread> {
        self.readers()
            .read(|c| doubted(c, now))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn worked_while_held(&self) -> Result<bool, HealthUnread> {
        self.readers()
            .read(worked)
            .map_err(|_: rusqlite::Error| HealthUnread)
    }

    fn loans_in_doubt(&self, hold: &ClockHold) -> Result<LoansInDoubt, HealthUnread> {
        self.readers()
            .read(|c| in_doubt(c, hold))
            .map_err(|_: rusqlite::Error| HealthUnread)
    }
}
