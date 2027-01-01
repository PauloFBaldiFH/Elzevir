// SPDX-License-Identifier: GPL-3.0-or-later
//! The self-check terminals, on SQLite (docs/specs/circulation/sip2.md, items 35 to 39).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::sip_terminals::{
    Encoding, FileEntered, FiledTerminal, LeftOut, MAX_TERMINALS, SipTerminal, SipTerminals,
    TerminalCommand, TerminalEntry, TerminalError, TerminalId, TerminalOutput, TerminalRefusal,
    TerminalWays, Terminator,
};
use elzevir_app::sort_bins::KeptSortRule;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BranchId, ItemId};
use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

/// What [`terminal`] reads.
const SELECT: &str = "SELECT t.id, t.row_version, t.name, t.staff_id, t.branch_id, t.terminator,
        t.encoding, t.keeps_excess, t.writeoff_type, t.active, a.login, b.name
     FROM sip_terminals t JOIN staff_accounts a ON a.id = t.staff_id
     JOIN branches b ON b.id = t.branch_id";

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

const fn refused(refusal: TerminalRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::SipTerminals(refusal))
}

/// Applies a change of the terminals. Only the server brings those of the file, and only a
/// staff account does the rest.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &TerminalCommand) -> Result<WriteOutput, Failed> {
    let db = tx.connection();
    if matches!(command, TerminalCommand::EnterFromFile(_)) == tx.actor().is_some() {
        return Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(
            Permission::SelfCheckTerminals,
        )));
    }
    let output = match command {
        TerminalCommand::Add(entry) => TerminalOutput::Saved {
            id: add(db, entry)?,
            row_version: 1,
        },
        TerminalCommand::Change {
            id,
            row_version,
            entry,
        } => {
            at_version(db, *id, *row_version)?;
            change(db, *id, entry)?
        }
        TerminalCommand::Remove {
            id, row_version, ..
        } => {
            at_version(db, *id, *row_version)?;
            db.execute("DELETE FROM sip_terminals WHERE id = ?1", [id.0])
                .map_err(storage)?;
            TerminalOutput::Removed
        }
        TerminalCommand::SortRule(command) => crate::sort_bins::apply(db, command)?,
        TerminalCommand::EnterFromFile(terminals) => TerminalOutput::Entered(enter(db, terminals)?),
    };
    Ok(WriteOutput::SipTerminals(output))
}

fn at_version(db: &Connection, id: TerminalId, expected: i64) -> Result<(), Failed> {
    let current: Option<i64> = db
        .query_row(
            "SELECT row_version FROM sip_terminals WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    match current {
        None => Err(refused(TerminalRefusal::Gone)),
        Some(current) if current != expected => Err(refused(TerminalRefusal::Stale)),
        Some(_) => Ok(()),
    }
}

/// `entry` as it is kept, when its account, its branch and its name may be of `id`, or of a
/// new terminal.
fn checked(
    db: &Connection,
    entry: &TerminalEntry,
    id: Option<TerminalId>,
) -> Result<TerminalEntry, Failed> {
    let entry = entry.checked().map_err(refused)?;
    let id = id.map(|id| id.0);
    let exists = |sql: &str, key: i64| {
        db.query_row(sql, [key], |_| Ok(()))
            .optional()
            .map_err(storage)
    };
    exists(
        "SELECT 1 FROM staff_accounts
         WHERE id = ?1 AND id NOT IN (SELECT staff_id FROM system_accounts)",
        entry.staff.0,
    )?
    .ok_or_else(|| refused(TerminalRefusal::UnknownAccount))?;
    exists("SELECT 1 FROM branches WHERE id = ?1", entry.branch.0)?
        .ok_or_else(|| refused(TerminalRefusal::UnknownBranch))?;
    let other = db
        .query_row(
            "SELECT name FROM sip_terminals WHERE staff_id = ?1 AND id IS NOT ?2",
            params![entry.staff.0, id],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    if let Some(other) = other {
        return Err(refused(TerminalRefusal::AccountTaken(other)));
    }
    let named: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sip_terminals WHERE name = ?1 AND id IS NOT ?2)",
            params![entry.name, id],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if named {
        return Err(refused(TerminalRefusal::NameTaken(entry.name)));
    }
    Ok(entry)
}

fn add(db: &Connection, entry: &TerminalEntry) -> Result<TerminalId, Failed> {
    let entry = checked(db, entry, None)?;
    let kept: i64 = db
        .query_row("SELECT count(*) FROM sip_terminals", [], |row| row.get(0))
        .map_err(storage)?;
    if usize::try_from(kept).is_ok_and(|kept| kept >= MAX_TERMINALS) {
        return Err(refused(TerminalRefusal::TooMany));
    }
    db.query_row(
        "INSERT INTO sip_terminals (name, staff_id, branch_id, terminator, encoding,
             keeps_excess, writeoff_type, active)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING id",
        params![
            entry.name,
            entry.staff.0,
            entry.branch.0,
            entry.ways.terminator.as_str(),
            entry.ways.encoding.as_str(),
            entry.ways.keeps_excess,
            entry.ways.writeoff_type,
            entry.active
        ],
        |row| row.get(0).map(TerminalId),
    )
    .map_err(storage)
}

fn change(
    db: &Connection,
    id: TerminalId,
    entry: &TerminalEntry,
) -> Result<TerminalOutput, Failed> {
    let entry = checked(db, entry, Some(id))?;
    let row_version = db
        .query_row(
            "UPDATE sip_terminals SET row_version = row_version + 1, name = ?2, staff_id = ?3,
                 branch_id = ?4, terminator = ?5, encoding = ?6, keeps_excess = ?7,
                 writeoff_type = ?8, active = ?9
             WHERE id = ?1 RETURNING row_version",
            params![
                id.0,
                entry.name,
                entry.staff.0,
                entry.branch.0,
                entry.ways.terminator.as_str(),
                entry.ways.encoding.as_str(),
                entry.ways.keeps_excess,
                entry.ways.writeoff_type,
                entry.active
            ],
            |row| row.get(0),
        )
        .map_err(storage)?;
    Ok(TerminalOutput::Saved { id, row_version })
}

/// The terminals of the file enter once (item 36). One that cannot be kept is left out and
/// told, so a line of the file that nobody uses never keeps the server from starting.
fn enter(db: &Connection, terminals: &[FiledTerminal]) -> Result<Option<FileEntered>, Failed> {
    let entered: bool = db
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sip_terminal_entry)",
            [],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if entered || terminals.is_empty() {
        return Ok(None);
    }
    let mut done = FileEntered::default();
    for filed in terminals {
        match enter_one(db, filed) {
            Ok(id) => done.entered.push(id),
            Err(CommandFailed::Rejected(WriteRefusal::SipTerminals(refusal))) => {
                let why = match refusal {
                    TerminalRefusal::UnknownAccount => LeftOut::UnknownAccount,
                    TerminalRefusal::UnknownBranch => LeftOut::UnknownBranch,
                    TerminalRefusal::AccountTaken(_) => LeftOut::AccountTaken,
                    _ => LeftOut::Refused,
                };
                done.left_out.push((filed.login.clone(), why));
            }
            Err(failed) => return Err(failed),
        }
    }
    db.execute("INSERT INTO sip_terminal_entry (id) VALUES (1)", [])
        .map_err(storage)?;
    Ok(Some(done))
}

fn enter_one(db: &Connection, filed: &FiledTerminal) -> Result<TerminalId, Failed> {
    let find = |sql: &str, name: &str| -> Result<Option<i64>, Failed> {
        db.query_row(sql, [name], |row| row.get(0))
            .optional()
            .map_err(storage)
    };
    let staff = find(
        "SELECT id FROM staff_accounts WHERE login = ?1",
        &filed.login,
    )?
    .ok_or_else(|| refused(TerminalRefusal::UnknownAccount))?;
    let branch = find("SELECT id FROM branches WHERE name = ?1", &filed.branch)?
        .ok_or_else(|| refused(TerminalRefusal::UnknownBranch))?;
    add(
        db,
        &TerminalEntry {
            name: filed.login.clone(),
            staff: StaffId(staff),
            branch: BranchId(branch),
            ways: filed.ways.clone(),
            active: true,
        },
    )
}

fn terminal(row: &Row<'_>) -> rusqlite::Result<SipTerminal> {
    let unknown = |column: usize, name: String| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, name.into())
    };
    let terminator: String = row.get(5)?;
    let encoding: String = row.get(6)?;
    Ok(SipTerminal {
        id: TerminalId(row.get(0)?),
        row_version: row.get(1)?,
        entry: TerminalEntry {
            name: row.get(2)?,
            staff: StaffId(row.get(3)?),
            branch: BranchId(row.get(4)?),
            ways: TerminalWays {
                terminator: Terminator::from_name(&terminator)
                    .ok_or_else(|| unknown(5, terminator))?,
                encoding: Encoding::from_name(&encoding).ok_or_else(|| unknown(6, encoding))?,
                keeps_excess: row.get(7)?,
                writeoff_type: row.get(8)?,
            },
            active: row.get(9)?,
        },
        login: row.get(10)?,
        branch_name: row.get(11)?,
    })
}

fn unavailable(error: impl std::fmt::Display) -> TerminalError {
    TerminalError::Unavailable(error.to_string())
}

impl SipTerminals for ElzevirStore {
    fn terminals(&self) -> Result<Vec<SipTerminal>, TerminalError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!("{SELECT} ORDER BY t.name"))?
                    .query_map([], terminal)?
                    .collect::<rusqlite::Result<_>>()
            })
            .map_err(unavailable)
    }

    fn terminal_of(&self, login: &str) -> Result<Option<SipTerminal>, TerminalError> {
        self.readers()
            .read(|c| {
                c.prepare_cached(&format!("{SELECT} WHERE a.login = ?1"))?
                    .query_row([login], terminal)
                    .optional()
            })
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn sort_rules(&self) -> Result<Vec<KeptSortRule>, TerminalError> {
        self.readers()
            .read(crate::sort_bins::rules)
            .map_err(unavailable)
    }

    fn sort_bin(
        &self,
        terminal: TerminalId,
        branch: BranchId,
        item: ItemId,
    ) -> Result<Option<String>, TerminalError> {
        self.readers()
            .read(|c| crate::sort_bins::bin(c, (terminal, branch), item))
            .map_err(unavailable)
    }

    fn change_terminals(
        &self,
        actor: Option<StaffId>,
        command: TerminalCommand,
    ) -> Result<TerminalOutput, TerminalError> {
        let command = WriteCommand::SipTerminals(command);
        let pending = match actor {
            Some(actor) => self.submit_as(actor.0, command),
            None => self.submit(command),
        }
        .map_err(|error| match error {
            SubmitError::Busy => TerminalError::Busy,
            SubmitError::Closed => unavailable(error),
        })?;
        match pending.wait() {
            Ok(WriteOutput::SipTerminals(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command answered")),
            Err(CommandFailed::Rejected(WriteRefusal::SipTerminals(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(TerminalError::Denied)
            }
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
