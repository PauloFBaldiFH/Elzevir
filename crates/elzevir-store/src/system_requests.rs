// SPDX-License-Identifier: GPL-3.0-or-later
//! The writes of other systems, each once for its key, on `SQLite`
//! (docs/specs/operations/staff-api.md, item 15).

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patrons::PatronRefusal;
use elzevir_app::staff::StaffId;
use elzevir_app::system_requests::{
    Earlier, HOURS_KEPT, Made, Once, OnceError, RequestKey, SystemRequests,
};
use elzevir_domain::patron::PatronId;
use jiff::Timestamp;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements as _;
use crate::staff_profiles::Failed;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError};

/// The first second of the requests that still count at `now`.
fn first(now: Timestamp) -> i64 {
    now.as_second().saturating_sub(HOURS_KEPT * 3600)
}

fn earlier(
    db: &Connection,
    by: StaffId,
    key: &RequestKey,
    now: Timestamp,
) -> rusqlite::Result<Option<Earlier>> {
    db.query_row_cached(
        "SELECT content, made, patron_id FROM system_requests
         WHERE staff_id = ?1 AND request_key = ?2 AND at >= ?3",
        params![by.0, key.as_str(), first(now)],
        |row| {
            let made: String = row.get(1)?;
            let made: Made = serde_json::from_str(&made).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(1, Type::Text, Box::new(error))
            })?;
            Ok(Earlier {
                content: row.get(0)?,
                // Two records of one person may have become one since.
                made: made.now_of(PatronId(row.get(2)?)),
            })
        },
    )
    .optional()
}

/// Refuses a request whose key wrote before, so that two at once write once: the second waits
/// for the writer, and finds the first.
pub(crate) fn check(db: &Connection, once: &Once) -> Result<(), Failed> {
    match earlier(db, once.by, &once.key, once.at).map_err(StoreError::from)? {
        Some(_) => Err(CommandFailed::Rejected(WriteRefusal::RequestRepeated)),
        None => Ok(()),
    }
}

/// Keeps what the request made, in the transaction that made it, and forgets the old ones.
pub(crate) fn keep(db: &Connection, once: &Once, output: &WriteOutput) -> Result<(), Failed> {
    let made = Made::by(&once.command, output)
        .ok_or_else(|| StoreError::Sqlite("a request made nothing to answer with".to_owned()))?;
    let json = serde_json::to_string(&made)
        .map_err(|error| StoreError::Sqlite(format!("what a request made: {error}")))?;
    db.execute_cached(
        "DELETE FROM system_requests WHERE at < ?1",
        [first(once.at)],
    )
    .map_err(StoreError::from)?;
    db.execute_cached(
        "INSERT INTO system_requests (staff_id, request_key, content, at, patron_id, made)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            once.by.0,
            once.key.as_str(),
            once.content,
            once.at.as_second(),
            made.patron().0,
            json,
        ],
    )
    .map_err(StoreError::from)?;
    Ok(())
}

fn unavailable(error: impl std::fmt::Display) -> OnceError {
    OnceError::Unavailable(error.to_string())
}

impl SystemRequests for ElzevirStore {
    fn earlier(
        &self,
        by: StaffId,
        key: &RequestKey,
        now: Timestamp,
    ) -> Result<Option<Earlier>, OnceError> {
        self.readers()
            .read(|db| earlier(db, by, key, now))
            .map_err(unavailable)
    }

    fn write(&self, once: Once) -> Result<Made, OnceError> {
        let command = once.command.clone();
        let written = self
            .write_in_turn(once.by.0, WriteCommand::Once(Box::new(once)))
            .map_err(|error| match error {
                SubmitError::Busy => OnceError::Busy,
                SubmitError::Closed => unavailable(error),
            })?;
        match written {
            Ok(output) => Made::by(&command, &output)
                .ok_or_else(|| unavailable("the writer answered with another result")),
            Err(CommandFailed::Rejected(refusal)) => Err(match refusal {
                WriteRefusal::RequestRepeated => OnceError::Repeated,
                WriteRefusal::Patrons(refusal) => refusal.into(),
                WriteRefusal::Circulation(refusal) => refusal.into(),
                WriteRefusal::PatronOutOfSight(branch) => PatronRefusal::OtherBranch(branch).into(),
                other => unavailable(other),
            }),
            Err(failure) => Err(unavailable(failure)),
        }
    }
}
