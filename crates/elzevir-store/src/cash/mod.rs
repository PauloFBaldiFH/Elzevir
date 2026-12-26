// SPDX-License-Identifier: GPL-3.0-or-later
//! The cash registers and their sessions, on SQLite
//! (docs/specs/circulation/cash-register.md, items 1 to 30).

pub(crate) mod lines;
mod read;

use elzevir_app::cash::{
    ByAt, CashCommand, CashDesk, CashError, CashOutput, CashRefusal, CashRegister, CashRegisterId,
    CashSession, CashSessionId, CashUses, EndedUse, MovementWay, RegisterChange, RegisterDetails,
    SessionState, closes_alone,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::reports::Period;
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::cash::{CountOutcome, compare};
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::policy::MoneyLimit;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::staff_profiles::{Standing, standing};
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

const fn refused(refusal: CashRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::Cash(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// Which payment methods are cash. A method named so already is marked; running it again
/// changes nothing.
pub(crate) fn add_columns(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('patron_payment_methods')
                        WHERE name = 'is_cash')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch(
        "ALTER TABLE patron_payment_methods ADD COLUMN is_cash INTEGER NOT NULL DEFAULT 0
             CHECK (is_cash IN (0, 1));
         UPDATE patron_payment_methods SET is_cash = 1
             WHERE lower(name) IN ('cash', 'dinheiro', 'em dinheiro')",
    )
}

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(tx: &WriteTx<'_>, command: &CashCommand) -> Result<WriteOutput, Failed> {
    let command = command.checked().map_err(refused)?;
    let output = match &command {
        CashCommand::AddRegister { desk, register } => add(tx.connection(), *desk, register)?,
        CashCommand::ChangeRegister {
            desk,
            register,
            row_version,
            change,
        } => change_register(tx.connection(), (*desk, *register), *row_version, change)?,
        CashCommand::Open {
            desk,
            register,
            float,
        } => open(tx, (*desk, *register), *float)?,
        CashCommand::Move {
            desk,
            session,
            way,
            amount,
            reason,
            send,
        } => {
            let amount = match way {
                MovementWay::In => amount.0,
                MovementWay::Out => -amount.0,
            };
            move_money(tx, (*desk, *session), amount, (reason, send.as_str()))?
        }
        CashCommand::Count {
            desk,
            session,
            counted,
            after,
        } => count(tx, (*desk, *session), *counted, *after)?,
        CashCommand::Explain {
            desk,
            session,
            reason,
            after,
        } => explain(tx, (*desk, *session), reason, *after)?,
    };
    Ok(WriteOutput::Cash(output))
}

/// Another register of the branch has the name.
fn name_taken(
    connection: &Connection,
    branch: BranchId,
    name: &str,
    but: Option<CashRegisterId>,
) -> Result<(), Failed> {
    let taken = connection
        .prepare_cached(
            "SELECT 1 FROM cash_registers WHERE branch_id = ?1 AND name = ?2 AND id IS NOT ?3",
        )
        .and_then(|mut query| query.exists(params![branch.0, name, but.map(|register| register.0)]))
        .map_err(storage)?;
    if taken {
        Err(refused(CashRefusal::NameTaken))
    } else {
        Ok(())
    }
}

fn add(
    connection: &Connection,
    branch: BranchId,
    details: &RegisterDetails,
) -> Result<CashOutput, Failed> {
    let known = connection
        .prepare_cached("SELECT 1 FROM branches WHERE id = ?1")
        .and_then(|mut query| query.exists([branch.0]))
        .map_err(storage)?;
    if !known {
        return Err(refused(CashRefusal::UnknownBranch));
    }
    name_taken(connection, branch, &details.name, None)?;
    connection
        .execute_cached(
            "INSERT INTO cash_registers (branch_id, name, description, float)
             VALUES (?1, ?2, ?3, ?4)",
            params![branch.0, details.name, details.description, details.float.0],
        )
        .map_err(storage)?;
    Ok(CashOutput::Register(CashRegisterId(
        connection.last_insert_rowid(),
    )))
}

/// The register, when it is of `branch`.
fn register_at(
    connection: &Connection,
    (branch, register): (BranchId, CashRegisterId),
) -> Result<CashRegister, Failed> {
    read::register(connection, register)
        .map_err(storage)?
        .filter(|found| found.branch == branch)
        .ok_or_else(|| refused(CashRefusal::UnknownRegister))
}

/// Refuses while the register takes money, naming who opened it and when.
fn not_taking_money(connection: &Connection, register: &CashRegister) -> Result<(), Failed> {
    let Some(session) = register.open else {
        return Ok(());
    };
    let opened: ByAt = read::opened(connection, session).map_err(storage)?;
    Err(refused(CashRefusal::AlreadyOpen(Box::new(opened))))
}

/// Koha: `Koha::Cash::Register::make_default`, `drop_default`, `admin/cash_registers.pl`.
fn change_register(
    connection: &Connection,
    at: (BranchId, CashRegisterId),
    row_version: i64,
    change: &RegisterChange,
) -> Result<CashOutput, Failed> {
    let register = register_at(connection, at)?;
    if register.row_version != row_version {
        return Err(refused(CashRefusal::Stale));
    }
    let id = register.id.0;
    match change {
        RegisterChange::Details(details) => {
            name_taken(
                connection,
                register.branch,
                &details.name,
                Some(register.id),
            )?;
            connection.execute_cached(
                "UPDATE cash_registers SET name = ?2, description = ?3, float = ?4 WHERE id = ?1",
                params![id, details.name, details.description, details.float.0],
            )
        }
        RegisterChange::Default(true) if register.archived => {
            return Err(refused(CashRefusal::Archived));
        }
        RegisterChange::Default(is_default) => {
            if *is_default {
                connection
                    .execute_cached(
                        "UPDATE cash_registers SET is_default = 0, row_version = row_version + 1
                         WHERE branch_id = ?1 AND is_default = 1 AND id <> ?2",
                        params![register.branch.0, id],
                    )
                    .map_err(storage)?;
            }
            connection.execute_cached(
                "UPDATE cash_registers SET is_default = ?2 WHERE id = ?1",
                params![id, is_default],
            )
        }
        RegisterChange::Archived(archived) => {
            if *archived {
                not_taking_money(connection, &register)?;
            }
            connection.execute_cached(
                "UPDATE cash_registers SET is_archived = ?2, is_default = is_default AND NOT ?2
                 WHERE id = ?1",
                params![id, archived],
            )
        }
    }
    .and_then(|_| {
        connection.execute_cached(
            "UPDATE cash_registers SET row_version = row_version + 1 WHERE id = ?1",
            [id],
        )
    })
    .map_err(storage)?;
    Ok(CashOutput::Register(register.id))
}

fn open(
    tx: &WriteTx<'_>,
    at: (BranchId, CashRegisterId),
    float: Money,
) -> Result<CashOutput, Failed> {
    let connection = tx.connection();
    let register = register_at(connection, at)?;
    if register.archived {
        return Err(refused(CashRefusal::Archived));
    }
    not_taking_money(connection, &register)?;
    connection
        .execute_cached(
            "INSERT INTO cash_sessions (register_id, float, opened_by, opened_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![register.id.0, float.0, tx.actor(), tx.at()?.to_string()],
        )
        .map_err(storage)?;
    Ok(CashOutput::Opened(CashSessionId(
        connection.last_insert_rowid(),
    )))
}

/// Where a session of `branch` is, and how many times it was counted.
fn session_at(
    connection: &Connection,
    (branch, session): (BranchId, CashSessionId),
) -> Result<(SessionState, u32), Failed> {
    let found: Option<(String, u32)> = connection
        .prepare_cached(
            "SELECT s.state, (SELECT count(*) FROM cash_counts c WHERE c.session_id = s.id)
             FROM cash_sessions s JOIN cash_registers r ON r.id = s.register_id
             WHERE s.id = ?1 AND r.branch_id = ?2",
        )
        .and_then(|mut query| {
            query
                .query_row([session.0, branch.0], |row| Ok((row.get(0)?, row.get(1)?)))
                .optional()
        })
        .map_err(storage)?;
    let (state, counts) = found.ok_or_else(|| refused(CashRefusal::UnknownSession))?;
    let state = SessionState::parse(&state)
        .ok_or_else(|| StoreError::Sqlite(format!("a cash session is `{state}`")))?;
    Ok((state, counts))
}

fn move_money(
    tx: &WriteTx<'_>,
    at: (BranchId, CashSessionId),
    amount: i64,
    (reason, send): (&str, &str),
) -> Result<CashOutput, Failed> {
    let connection = tx.connection();
    let (state, _) = session_at(connection, at)?;
    let session = at.1;
    // The same form again, even after the count, says what the first sending did (item 22).
    let known = connection
        .prepare_cached("SELECT 1 FROM cash_movements WHERE send_id = ?1 AND session_id = ?2")
        .and_then(|mut query| query.exists(params![send, session.0]))
        .map_err(storage)?;
    if known {
        return Ok(CashOutput::Moved(session));
    }
    if state != SessionState::Open {
        return Err(refused(CashRefusal::NotOpen));
    }
    connection
        .execute_cached(
            "INSERT INTO cash_movements (session_id, amount, reason, moved_by, moved_at, send_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                session.0,
                amount,
                reason,
                tx.actor(),
                tx.at()?.to_string(),
                send
            ],
        )
        .map_err(storage)?;
    Ok(CashOutput::Moved(session))
}

/// Whether the account behind the command closes what others opened. A person at the server
/// itself, with no staff account, may do everything (staff-profiles.md, item 10).
fn closes_others(tx: &WriteTx<'_>) -> Result<bool, Failed> {
    let Some(actor) = tx.actor() else {
        return Ok(true);
    };
    Ok(match standing(tx.connection(), actor)? {
        Standing::NoAccount => true,
        Standing::Active(granted) => granted.contains(&Permission::CloseCashOfOthers),
        Standing::Disabled => false,
    })
}

/// A session that somebody counts or explains: not closed, with as many counts as the person
/// had read, and opened by them unless they close others' (item 32).
fn being_closed(
    tx: &WriteTx<'_>,
    at: (BranchId, CashSessionId),
    after: u32,
) -> Result<SessionState, Failed> {
    let connection = tx.connection();
    let (state, counts) = session_at(connection, at)?;
    if state == SessionState::Closed {
        return Err(refused(CashRefusal::Closed));
    }
    if counts != after {
        return Err(refused(CashRefusal::CountedMeanwhile));
    }
    let own = connection
        .prepare_cached("SELECT 1 FROM cash_sessions WHERE id = ?1 AND opened_by = ?2")
        .and_then(|mut query| query.exists(params![at.1.0, tx.actor()]))
        .map_err(storage)?;
    if !own && !closes_others(tx)? {
        let opened = read::opened(connection, at.1).map_err(storage)?;
        return Err(refused(CashRefusal::OpenedByOther(Box::new(opened))));
    }
    Ok(state)
}

/// Refuses the reason of a difference that who counted does not close alone (item 33).
fn second_person(tx: &WriteTx<'_>, session: CashSessionId) -> Result<(), Failed> {
    let connection = tx.connection();
    let limit = tx.circulation_policy()?.difference_closed_alone();
    let (difference, counted_by): (i64, Option<i64>) = connection
        .prepare_cached(
            "SELECT c.counted - s.expected, c.counted_by
             FROM cash_counts c JOIN cash_sessions s ON s.id = c.session_id
             WHERE c.session_id = ?1 ORDER BY c.number DESC LIMIT 1",
        )
        .and_then(|mut query| query.query_row([session.0], |row| Ok((row.get(0)?, row.get(1)?))))
        .map_err(storage)?;
    let difference = Money(difference);
    let MoneyLimit::Above(most) = limit.value else {
        return Ok(());
    };
    if closes_alone(difference, limit.value) || (counted_by != tx.actor() && closes_others(tx)?) {
        return Ok(());
    }
    Err(refused(CashRefusal::SecondPerson {
        difference,
        limit: most,
        origin: limit.source,
    }))
}

fn count(
    tx: &WriteTx<'_>,
    at: (BranchId, CashSessionId),
    counted: Money,
    after: u32,
) -> Result<CashOutput, Failed> {
    let connection = tx.connection();
    being_closed(tx, at, after)?;
    let session = at.1;
    let expected = read::expected(connection, session).map_err(storage)?;
    let now = tx.at()?.to_string();
    let write = || {
        connection.execute_cached(
            "INSERT INTO cash_counts (session_id, number, counted, counted_by, counted_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session.0, after + 1, counted.0, tx.actor(), now],
        )?;
        connection.execute_cached(
            "UPDATE cash_sessions SET state = 'counted', expected = ?2 WHERE id = ?1",
            params![session.0, expected.0],
        )
    };
    write().map_err(storage)?;
    let difference = match compare(counted, expected) {
        CountOutcome::Even => {
            close(tx, session, "", &now).map_err(storage)?;
            Money(0)
        }
        CountOutcome::Off(difference) => difference,
    };
    Ok(CashOutput::Counted {
        session,
        difference,
    })
}

fn explain(
    tx: &WriteTx<'_>,
    at: (BranchId, CashSessionId),
    reason: &str,
    after: u32,
) -> Result<CashOutput, Failed> {
    if being_closed(tx, at, after)? == SessionState::Open {
        return Err(refused(CashRefusal::NotCounted));
    }
    second_person(tx, at.1)?;
    close(tx, at.1, reason, &tx.at()?.to_string()).map_err(storage)?;
    Ok(CashOutput::Closed(at.1))
}

fn close(
    tx: &WriteTx<'_>,
    session: CashSessionId,
    reason: &str,
    now: &str,
) -> rusqlite::Result<usize> {
    tx.connection().execute_cached(
        "UPDATE cash_sessions SET state = 'closed', closed_by = ?2, closed_at = ?3, reason = ?4
         WHERE id = ?1",
        params![session.0, tx.actor(), now, reason],
    )
}

fn unavailable(error: impl std::fmt::Display) -> CashError {
    CashError::Unavailable(error.to_string())
}

impl CashDesk for ElzevirStore {
    fn registers(&self, branch: Option<BranchId>) -> Result<Vec<CashRegister>, CashError> {
        self.readers()
            .read(|connection| read::registers(connection, branch))
            .map_err(unavailable)
    }

    fn session(&self, session: CashSessionId) -> Result<Option<CashSession>, CashError> {
        self.readers()
            .read(|connection| read::session(connection, session))
            .map_err(unavailable)
    }

    fn uses(&self, register: CashRegisterId, offset: usize) -> Result<CashUses, CashError> {
        self.readers()
            .read(|connection| read::uses(connection, register, offset))
            .map_err(unavailable)
    }

    fn ended(&self, period: Period) -> Result<Vec<EndedUse>, CashError> {
        self.readers()
            .read(|connection| read::ended(connection, period))
            .map_err(unavailable)
    }

    fn change_cash(&self, actor: StaffId, command: CashCommand) -> Result<CashOutput, CashError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::Cash(command))
            .map_err(|error| match error {
                SubmitError::Busy => CashError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match pending.wait() {
            Ok(WriteOutput::Cash(output)) => Ok(output),
            Ok(_) => Err(unavailable("another command's answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Cash(refusal))) => Err(refusal.into()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => Err(CashError::Denied),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
