// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.give_due_date`: a new due date for a loan whose stored one cannot be read
//! (docs/specs/operations/tasks.md, item 19a).

use elzevir_app::circulation_rules::{CirculationCommand, CirculationDeskError, CirculationOutput};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::staff::StaffId;
use elzevir_app::unread_loans::{
    GiveDueDate, GiveDueDateRefusal, MOST_SHOWN, UnreadLoan, UnreadLoanDesk, UnreadLoans,
};
use elzevir_domain::catalog::ItemId;
use elzevir_domain::moment::stored;
use jiff::Zoned;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::{CommandFailed, ElzevirStore, StoreError};

/// The moment in column `at`, when it is one.
fn moment(row: &Row<'_>, at: usize) -> rusqlite::Result<Option<Zoned>> {
    Ok(match row.get_ref(at)? {
        ValueRef::Text(text) => std::str::from_utf8(text)
            .ok()
            .and_then(|text| stored(text).ok()),
        _ => None,
    })
}

/// Every open loan whose due date cannot be read, the oldest first.
///
/// The page and the hub ask this each time they open: the loans of a day share their due time,
/// so the distinct ones are few, and the loans are read only when one of those is bad.
fn unread(connection: &Connection) -> rusqlite::Result<Vec<i64>> {
    let mut dues = connection.prepare_cached("SELECT DISTINCT due FROM loans")?;
    let mut dues = dues.query([])?;
    let mut bad = false;
    while let Some(row) = dues.next()? {
        if moment(row, 0)?.is_none() {
            bad = true;
            break;
        }
    }
    if !bad {
        return Ok(Vec::new());
    }
    let mut loans = connection.prepare_cached("SELECT id, due FROM loans ORDER BY id")?;
    let mut loans = loans.query([])?;
    let mut found = Vec::new();
    while let Some(row) = loans.next()? {
        if moment(row, 1)?.is_none() {
            found.push(row.get(0)?);
        }
    }
    Ok(found)
}

/// How many there are, and the first of them.
fn read(connection: &Connection) -> rusqlite::Result<UnreadLoans> {
    let loans = unread(connection)?;
    let first = loans
        .iter()
        .take(MOST_SHOWN)
        .map(|loan| {
            connection
                .prepare_cached(
                    "SELECT i.id, n.title, i.barcode, l.issued_at
                     FROM loans l JOIN items i ON i.id = l.item_id
                                  JOIN instances n ON n.id = i.instance_id
                     WHERE l.id = ?1",
                )?
                .query_row([loan], |row| {
                    Ok(UnreadLoan {
                        item: ItemId(row.get(0)?),
                        title: row.get(1)?,
                        barcode: row.get(2)?,
                        lent: moment(row, 3)?.map(|lent| lent.date()),
                    })
                })
        })
        .collect::<rusqlite::Result<_>>()?;
    Ok(UnreadLoans {
        total: loans.len(),
        first,
    })
}

/// Applies `circ.give_due_date` inside the writer's transaction. It is no renewal: it spends
/// none and charges nothing.
pub(crate) fn apply(
    connection: &Connection,
    asked: &GiveDueDate,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let storage = |error: rusqlite::Error| CommandFailed::from(StoreError::from(error));
    let refused = |refusal: GiveDueDateRefusal| {
        CommandFailed::Rejected(WriteRefusal::Circulation(refusal.into()))
    };
    let loan: Option<(i64, Option<Zoned>)> = connection
        .prepare_cached("SELECT id, due FROM loans WHERE item_id = ?1")
        .and_then(|mut loan| {
            loan.query_row([asked.item.0], |row| Ok((row.get(0)?, moment(row, 1)?)))
                .optional()
        })
        .map_err(storage)?;
    let Some((loan, None)) = loan else {
        return Err(refused(GiveDueDateRefusal::NothingToMend));
    };
    let due = asked.due().map_err(refused)?;
    connection
        .prepare_cached("UPDATE loans SET due = ?2 WHERE id = ?1")
        .and_then(|mut update| update.execute(params![loan, due.to_string()]))
        .map_err(storage)?;
    Ok(WriteOutput::Circulation(CirculationOutput::DueDateGiven(
        due,
    )))
}

impl UnreadLoanDesk for ElzevirStore {
    fn unread_loans(&self) -> Result<UnreadLoans, CirculationDeskError> {
        self.readers()
            .read(read)
            .map_err(|error| CirculationDeskError::Unavailable(error.to_string()))
    }

    fn give_due_date(
        &self,
        actor: StaffId,
        asked: GiveDueDate,
    ) -> Result<Zoned, CirculationDeskError> {
        let command = WriteCommand::Circulation(CirculationCommand::GiveDueDate(asked));
        match crate::loan_desk::wait(self.submit_as(actor.0, command))? {
            CirculationOutput::DueDateGiven(due) => Ok(due),
            _ => Err(CirculationDeskError::Unavailable(
                "the writer answered with another result".to_owned(),
            )),
        }
    }
}
