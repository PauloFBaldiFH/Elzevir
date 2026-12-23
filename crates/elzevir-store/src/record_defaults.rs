// SPDX-License-Identifier: GPL-3.0-or-later
//! The values a new record starts with, on SQLite
//! (docs/specs/catalog/record-creation.md, items 37 to 46).

use elzevir_app::catalog::NewRecord;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::record_defaults::{
    RecordDefaults, RecordDefaultsCommand, RecordDefaultsError, RecordDefaultsRefusal,
    RecordDefaultsStore,
};
use elzevir_app::staff::StaffId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::{CommandFailed, ElzevirStore, StoreError, SubmitError, WriteTx};

/// Applies a change to the sets.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &RecordDefaultsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    match command {
        RecordDefaultsCommand::Save {
            content,
            record,
            replaces,
        } => save(connection, content, record, *replaces)?,
        RecordDefaultsCommand::Remove {
            content,
            row_version,
        } => {
            let removed = connection
                .execute(
                    "DELETE FROM record_defaults WHERE content = ?1 AND row_version = ?2",
                    params![content, row_version],
                )
                .map_err(StoreError::from)?;
            if removed == 0 {
                return Err(refused(RecordDefaultsRefusal::Stale));
            }
        }
    }
    Ok(WriteOutput::RecordDefaults)
}

fn refused(refusal: RecordDefaultsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::RecordDefaults(refusal))
}

/// Keeps `record` as the set of `content`, over the set the person was told of: any other
/// one is refused with its version (item 40).
fn save(
    connection: &Connection,
    content: &str,
    record: &NewRecord,
    replaces: Option<i64>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let kept: Option<i64> = connection
        .query_row(
            "SELECT row_version FROM record_defaults WHERE content = ?1",
            [content],
            |row| row.get(0),
        )
        .optional()
        .map_err(StoreError::from)?;
    if let Some(row_version) = kept
        && replaces != Some(row_version)
    {
        return Err(refused(RecordDefaultsRefusal::Kept { row_version }));
    }
    let record = serde_json::to_string(record).map_err(StoreError::from)?;
    connection
        .execute(
            "INSERT INTO record_defaults (content, record) VALUES (?1, ?2)
             ON CONFLICT (content) DO UPDATE
             SET record = excluded.record, row_version = row_version + 1",
            params![content, record],
        )
        .map_err(StoreError::from)?;
    Ok(())
}

fn read(connection: &Connection) -> Result<Vec<RecordDefaults>, rusqlite::Error> {
    let mut statement = connection.prepare_cached(
        "SELECT content, record, row_version FROM record_defaults ORDER BY content",
    )?;
    let rows = statement.query_map([], |row| {
        let text: String = row.get(1)?;
        let record: NewRecord = serde_json::from_str(&text).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                1,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
        Ok(RecordDefaults {
            content: row.get(0)?,
            record,
            row_version: row.get(2)?,
        })
    })?;
    let mut sets = rows.collect::<Result<Vec<_>, _>>()?;
    for set in &mut sets {
        follow_authorities(connection, &mut set.record)?;
    }
    Ok(sets)
}

/// Writes each linked heading as its authority has it now; one whose authority is gone
/// keeps its words and loses the link (item 44).
fn follow_authorities(
    connection: &Connection,
    record: &mut NewRecord,
) -> Result<(), rusqlite::Error> {
    let heading = |sql: &str, id: i64, kind: i64| -> Result<Option<String>, rusqlite::Error> {
        connection
            .query_row_cached(sql, params![id, kind], |row| row.get(0))
            .optional()
    };
    for contribution in &mut record.contributions {
        let Some(agent) = contribution.authority else {
            continue;
        };
        let kind = i64::from(contribution.kind.code());
        match heading(
            "SELECT heading FROM agents WHERE id = ?1 AND kind = ?2",
            agent.0,
            kind,
        )? {
            Some(now) if now == contribution.heading => {}
            Some(now) => {
                contribution.heading = now;
                // Where the old name's parts started says nothing of the new one.
                contribution.name_parts.clear();
            }
            None => contribution.authority = None,
        }
    }
    for subject in &mut record.subjects {
        let Some(id) = subject.authority else {
            continue;
        };
        let kind = i64::from(subject.kind.code());
        match heading(
            "SELECT heading FROM subjects WHERE id = ?1 AND kind = ?2",
            id.0,
            kind,
        )? {
            Some(now) if now == subject.heading => {}
            Some(now) => {
                subject.heading = now;
                subject.name_parts.clear();
                subject.subdivisions.clear();
            }
            None => subject.authority = None,
        }
    }
    Ok(())
}

impl RecordDefaultsStore for ElzevirStore {
    fn record_defaults(&self) -> Result<Vec<RecordDefaults>, RecordDefaultsError> {
        self.readers()
            .read(read)
            .map_err(|error| RecordDefaultsError::Unavailable(error.to_string()))
    }

    fn change_record_defaults(
        &self,
        actor: StaffId,
        command: RecordDefaultsCommand,
    ) -> Result<(), RecordDefaultsError> {
        let pending = self
            .submit_as(actor.0, WriteCommand::RecordDefaults(command))
            .map_err(|error| match error {
                SubmitError::Busy => RecordDefaultsError::Busy,
                SubmitError::Closed => RecordDefaultsError::Unavailable(error.to_string()),
            })?;
        match pending.wait() {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::RecordDefaults(refusal))) => {
                Err(refusal.into())
            }
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(RecordDefaultsError::Denied)
            }
            Err(failure) => Err(RecordDefaultsError::Unavailable(failure.to_string())),
        }
    }
}
