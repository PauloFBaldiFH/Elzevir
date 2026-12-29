// SPDX-License-Identifier: GPL-3.0-or-later
//! The session of each account line that moves money
//! (docs/specs/circulation/cash-register.md, items 14 to 25). The accounts ask for it before
//! they write the line, in the same transaction.

use elzevir_app::cash::{CashRegisterId, CashSessionId, NoCashSession};
use elzevir_app::modules::ModuleSwitches;
use elzevir_data::module::Module;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::policy::{CirculationPolicy, Source};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::StoreError;
use crate::cached::CachedStatements;

/// Where the money of a line goes: the session, and whether it is in the drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Place {
    session: CashSessionId,
    in_drawer: bool,
}

/// What the library asks of a line that moves money (docs/specs/circulation/cash-register.md,
/// items 24 to 27 and 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Demand {
    /// The library has no cash register, or the money was taken where none was seen: the line
    /// goes to no session.
    Nothing,
    /// Money in cash goes to an open session.
    Cash,
    /// Every line goes to one, from where the library decided it.
    Every(Source),
}

/// What the library asks now.
pub(crate) fn demand(modules: &ModuleSwitches, policy: &CirculationPolicy) -> Demand {
    let every = policy.require_cash_session();
    if !modules.is_on(Module::Cash) {
        Demand::Nothing
    } else if every.value {
        Demand::Every(every.source)
    } else {
        Demand::Cash
    }
}

/// The refusal of a line that found no open session; `None` when it needs none.
fn needed(demand: Demand, is_cash: Option<bool>, why: NoCashSession) -> Option<NoCashSession> {
    match demand {
        Demand::Every(source) => Some(NoCashSession::Required(source)),
        Demand::Cash if is_cash == Some(true) => Some(why),
        Demand::Cash | Demand::Nothing => None,
    }
}

/// Why a line has no place: the desk's refusal, or a failure of the storage.
pub(crate) enum NoPlace {
    /// The line is refused.
    Refused(NoCashSession),
    /// The database failed.
    Storage(StoreError),
}

impl From<rusqlite::Error> for NoPlace {
    fn from(error: rusqlite::Error) -> Self {
        Self::Storage(error.into())
    }
}

/// The place of a line written now at `register` of the branch `desk`. `is_cash` is what its
/// method says, and `None` when it states none, which counts as cash in a session (item 17)
/// and needs none (item 25). `Ok(None)` is a line of no session.
///
/// Koha: `Koha::Account::pay`, `Koha::Account::Line::payout` (`RegisterRequired`).
pub(crate) fn place(
    connection: &Connection,
    (register, desk): (Option<CashRegisterId>, BranchId),
    is_cash: Option<bool>,
    demand: Demand,
) -> Result<Option<Place>, NoPlace> {
    let without = |why| match needed(demand, is_cash, why) {
        Some(refusal) => Err(NoPlace::Refused(refusal)),
        None => Ok(None),
    };
    if demand == Demand::Nothing {
        return Ok(None);
    }
    let Some(register) = register else {
        return without(NoCashSession::NoRegister);
    };
    let open: Option<Option<i64>> = connection
        .prepare_cached(
            "SELECT (SELECT s.id FROM cash_sessions s
                     WHERE s.register_id = r.id AND s.state = 'open')
             FROM cash_registers r
             WHERE r.id = ?1 AND r.branch_id = ?2 AND r.is_archived = 0",
        )?
        .query_row([register.0, desk.0], |row| row.get(0))
        .optional()?;
    match open {
        None => Err(NoPlace::Refused(NoCashSession::UnknownRegister)),
        Some(None) => without(NoCashSession::NotOpen),
        Some(Some(session)) => Ok(Some(Place {
            session: CashSessionId(session),
            in_drawer: is_cash.unwrap_or(true),
        })),
    }
}

/// The place of the void of `credit` (item 18): the session of the payment while it takes
/// money, and otherwise the one open now at the register. `Ok(None)` when the credit was in
/// no session.
pub(crate) fn place_of_void(
    connection: &Connection,
    credit: i64,
    at: (Option<CashRegisterId>, BranchId),
    demand: Demand,
) -> Result<Option<Place>, NoPlace> {
    if demand == Demand::Nothing {
        return Ok(None);
    }
    let paid: Option<(i64, bool, bool)> = connection
        .prepare_cached(
            "SELECT c.session_id, c.in_drawer, s.state = 'open'
             FROM cash_session_lines c JOIN cash_sessions s ON s.id = c.session_id
             WHERE c.line_id = ?1",
        )?
        .query_row([credit], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .optional()?;
    match paid {
        None => Ok(None),
        Some((session, in_drawer, true)) => Ok(Some(Place {
            session: CashSessionId(session),
            in_drawer,
        })),
        Some((_, in_drawer, false)) => place(connection, at, Some(in_drawer), demand),
    }
}

/// Takes `line`, for which no money left, out of its session while that one takes money (item
/// 18a). One that was counted keeps it: the count found the money there and said so.
pub(crate) fn withdraw(connection: &Connection, line: i64) -> rusqlite::Result<()> {
    connection.execute_cached(
        "DELETE FROM cash_session_lines
         WHERE line_id = ?1
           AND session_id IN (SELECT id FROM cash_sessions WHERE state = 'open')",
        [line],
    )?;
    Ok(())
}

/// Keeps `line` in its place.
pub(crate) fn keep(
    connection: &Connection,
    line: i64,
    place: Option<Place>,
) -> rusqlite::Result<()> {
    if let Some(Place { session, in_drawer }) = place {
        connection.execute_cached(
            "INSERT INTO cash_session_lines (line_id, session_id, in_drawer)
             VALUES (?1, ?2, ?3)",
            params![line, session.0, in_drawer],
        )?;
    }
    Ok(())
}
