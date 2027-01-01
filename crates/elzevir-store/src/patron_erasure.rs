// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron's request to erase their data, on SQLite
//! (docs/specs/opac/patron-account.md, items 79 to 83).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patron_erasure::{
    ErasureCommand, ErasureObstacles, ErasureOutput, ErasureRequest, ErasureRequests, ErasureState,
    OwnErasure, checked_answer,
};
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

type Failed = CommandFailed<WriteRefusal>;

/// When records are merged, a request that waits on the one that goes moves to the one
/// kept, in place of an answered one there (item 83); what is left goes with the record.
pub(crate) const MERGED: [&str; 2] = [
    "DELETE FROM patron_erasure_requests
     WHERE patron_id = ?1 AND answered_at IS NOT NULL
       AND EXISTS (SELECT 1 FROM patron_erasure_requests
                   WHERE patron_id = ?2 AND answered_at IS NULL)",
    "UPDATE OR IGNORE patron_erasure_requests SET patron_id = ?1
     WHERE patron_id = ?2 AND answered_at IS NULL",
];

/// Runs the command inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    command: &ErasureCommand,
) -> Result<PatronOutput, Failed> {
    let output = match command {
        ErasureCommand::Ask { patron, at } => {
            ask(connection, *patron, *at)?;
            ErasureOutput::Asked(*patron)
        }
        ErasureCommand::Withdraw(patron) => {
            let gone = connection
                .execute(
                    "DELETE FROM patron_erasure_requests
                     WHERE patron_id = ?1 AND answered_at IS NULL",
                    [patron.0],
                )
                .map_err(StoreError::from)?;
            if gone == 0 {
                return Err(refused(PatronRefusal::NoDetailRequest));
            }
            ErasureOutput::Withdrawn(*patron)
        }
        ErasureCommand::Approve(patron) => {
            // A request taken back in the meantime is never carried out (item 82).
            if !waits(connection, *patron)? {
                return Err(refused(PatronRefusal::NoDetailRequest));
            }
            return crate::patron_privacy::anonymize(connection, *patron);
        }
        ErasureCommand::Decline { patron, answer, at } => {
            let answer = checked_answer(answer).map_err(refused)?;
            let answered = connection
                .execute(
                    "UPDATE patron_erasure_requests SET answered_at = ?2, answer = ?3
                     WHERE patron_id = ?1 AND answered_at IS NULL",
                    params![patron.0, at.as_second(), answer],
                )
                .map_err(StoreError::from)?;
            if answered == 0 {
                return Err(refused(PatronRefusal::NoDetailRequest));
            }
            ErasureOutput::Declined(*patron)
        }
    };
    Ok(PatronOutput::Erasure(output))
}

/// Item 80: a request that waits keeps its day; an answered one starts again.
fn ask(connection: &Connection, patron: PatronId, at: Timestamp) -> Result<(), Failed> {
    let known = connection
        .query_row(
            "SELECT 1 FROM patrons WHERE id = ?1 AND anonymized_at IS NULL",
            [patron.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    if known.is_none() {
        return Err(refused(PatronRefusal::UnknownPatron));
    }
    connection
        .execute(
            "INSERT INTO patron_erasure_requests (patron_id, asked_at) VALUES (?1, ?2)
             ON CONFLICT (patron_id) DO UPDATE
                 SET asked_at = excluded.asked_at, answered_at = NULL, answer = NULL,
                     closed_at = NULL
                 WHERE answered_at IS NOT NULL",
            params![patron.0, at.as_second()],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

fn waits(connection: &Connection, patron: PatronId) -> Result<bool, StoreError> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM patron_erasure_requests WHERE patron_id = ?1 AND answered_at IS NULL",
            [patron.0],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The columns [`obstacles_at`] reads, of the patron `p`.
const OBSTACLES: &str = "(SELECT count(*) FROM loans WHERE patron_id = p.id),
     (SELECT count(*) FROM holds WHERE patron_id = p.id)
       + (SELECT count(*) FROM bookings WHERE patron_id = p.id),
     (SELECT coalesce(sum(outstanding), 0) FROM account_lines WHERE patron_id = p.id)";

/// The obstacles in the three columns from `first` on. A credit is not a debt.
fn obstacles_at(row: &Row<'_>, first: usize) -> rusqlite::Result<ErasureObstacles> {
    let count = |index: usize| -> rusqlite::Result<u64> {
        Ok(u64::try_from(row.get::<_, i64>(index)?).unwrap_or(0))
    };
    Ok(ErasureObstacles {
        loans: count(first)?,
        holds: count(first + 1)?,
        owed: Money(row.get::<_, i64>(first + 2)?.max(0)),
    })
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(second).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The requests that wait, oldest first.
pub(crate) fn requests(
    connection: &Connection,
    sight: Option<&str>,
) -> rusqlite::Result<Vec<ErasureRequest>> {
    // From the requests, which are few, as `patron_details::requests` reads its own.
    let mut statement = connection.prepare_cached(&format!(
        "SELECT p.id, coalesce(p.preferred_name, p.first_name), p.surname, p.cardnumber, r.asked_at, {OBSTACLES}
         FROM patron_erasure_requests r CROSS JOIN patrons p ON p.id = r.patron_id
         WHERE r.answered_at IS NULL AND p.anonymized_at IS NULL
           AND (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))
         ORDER BY r.asked_at, p.id"
    ))?;
    statement
        .query_map([sight], |row| {
            let first: Option<String> = row.get(1)?;
            let surname: String = row.get(2)?;
            Ok(ErasureRequest {
                patron: PatronId(row.get(0)?),
                name: first.map_or_else(|| surname.clone(), |first| format!("{first} {surname}")),
                cardnumber: row.get(3)?,
                asked_at: at(row.get(4)?),
                obstacles: obstacles_at(row, 5)?,
            })
        })?
        .collect()
}

/// The patron's own request and what stands in the way.
fn own(
    connection: &Connection,
    patron: PatronId,
    reflection_days: u32,
) -> rusqlite::Result<Option<OwnErasure>> {
    connection
        .prepare_cached(&format!(
            "SELECT r.asked_at, r.answered_at, r.answer, r.closed_at IS NOT NULL, {OBSTACLES}
             FROM patrons p LEFT JOIN patron_erasure_requests r ON r.patron_id = p.id
             WHERE p.id = ?1 AND p.anonymized_at IS NULL"
        ))?
        .query_row([patron.0], |row| {
            let asked: Option<i64> = row.get(0)?;
            let answered: Option<(i64, String)> = row.get::<_, Option<i64>>(1)?.zip(row.get(2)?);
            let state = match (asked, answered) {
                (_, Some((answered_at, answer))) => Some(ErasureState::Declined {
                    answered_at: at(answered_at),
                    answer,
                }),
                (Some(asked), None) => Some(ErasureState::Waiting {
                    asked_at: at(asked),
                }),
                (None, None) => None,
            };
            Ok(OwnErasure {
                state,
                obstacles: obstacles_at(row, 4)?,
                reflection_days,
                closed: row.get(3)?,
            })
        })
        .optional()
}

impl ErasureRequests for ElzevirStore {
    fn own(&self, patron: PatronId) -> Result<Option<OwnErasure>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                own(c, patron, policy.unsubscribe_reflection_days().value)
            })
            .map_err(|error: rusqlite::Error| PatronAccountError(error.to_string()))
    }

    fn send(
        &self,
        command: ErasureCommand,
    ) -> Result<Result<ErasureOutput, PatronRefusal>, PatronAccountError> {
        let unavailable = |error: &dyn std::fmt::Display| PatronAccountError(error.to_string());
        if matches!(
            command,
            ErasureCommand::Approve(_) | ErasureCommand::Decline { .. }
        ) {
            return Err(unavailable(&"only the staff answer a request"));
        }
        // The patron acts, not a staff member (item 80).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::Erasure(command)))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(WriteOutput::Patrons(PatronOutput::Erasure(output))) => Ok(Ok(output)),
            Ok(_) => Err(unavailable(&"unexpected answer")),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }

    fn waiting(&self, actor: StaffId) -> Result<Vec<ErasureRequest>, PatronAccountError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                Ok(requests(c, sight.as_deref())?)
            })
            .map_err(|error: StoreError| PatronAccountError(error.to_string()))
    }
}
