// SPDX-License-Identifier: GPL-3.0-or-later
//! The searches patrons keep on their accounts, on SQLite
//! (docs/specs/opac/own-searches.md, section 1a).

use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::kept_searches::{
    KEPT_DAYS, KeptSearch, KeptSearchCommand, KeptSearches, MOST_KEPT,
};
use elzevir_app::patron_account::PatronAccountError;
use elzevir_app::patrons::{PatronCommand, PatronOutput, PatronRefusal};
use elzevir_domain::patron::PatronId;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use rusqlite::{Connection, OptionalExtension, params};

use crate::patrons::refused;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Runs a command inside the writer's transaction.
pub(crate) fn apply(
    connection: &Connection,
    command: &KeptSearchCommand,
) -> Result<PatronOutput, CommandFailed<WriteRefusal>> {
    let patron = command.patron();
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
    write(connection, command).map_err(StoreError::from)?;
    Ok(PatronOutput::KeptSearchesChanged(patron))
}

fn write(connection: &Connection, command: &KeptSearchCommand) -> rusqlite::Result<()> {
    match command {
        KeptSearchCommand::Choose {
            patron,
            keeps: true,
            at,
        } => connection.execute(
            "INSERT INTO patron_search_keepers (patron_id, since) VALUES (?1, ?2)
             ON CONFLICT (patron_id) DO NOTHING",
            params![patron.0, at.as_second()],
        )?,
        // The searches go with it.
        KeptSearchCommand::Choose { patron, .. } => connection.execute(
            "DELETE FROM patron_search_keepers WHERE patron_id = ?1",
            [patron.0],
        )?,
        KeptSearchCommand::Add { patron, search, at } => {
            // Who stopped keeping them meanwhile has no row to select.
            connection.execute(
                "INSERT INTO patron_searches (keeper_id, address, said, found, made_at)
                 SELECT patron_id, ?2, ?3, ?4, ?5 FROM patron_search_keepers
                  WHERE patron_id = ?1
                 ON CONFLICT (keeper_id, address) DO UPDATE
                    SET said = excluded.said, found = excluded.found,
                        made_at = excluded.made_at",
                params![
                    patron.0,
                    search.address,
                    search.said,
                    i64::try_from(search.found).unwrap_or(i64::MAX),
                    at.as_millisecond()
                ],
            )?;
            connection.execute(
                "DELETE FROM patron_searches WHERE keeper_id = ?1 AND address NOT IN (
                     SELECT address FROM patron_searches WHERE keeper_id = ?1
                      ORDER BY made_at DESC, address LIMIT ?2)",
                params![patron.0, i64::try_from(MOST_KEPT).unwrap_or(i64::MAX)],
            )?
        }
        KeptSearchCommand::Forget { patron, address } => connection.execute(
            "DELETE FROM patron_searches
              WHERE keeper_id = ?1 AND (?2 IS NULL OR address = ?2)",
            params![patron.0, address],
        )?,
    };
    Ok(())
}

/// Forgets the searches last made too long before `today` (item 11).
pub(crate) fn purge(connection: &Connection, today: Date) -> rusqlite::Result<usize> {
    let days = jiff::Span::new().days(i64::from(KEPT_DAYS));
    let Some(oldest) = today
        .checked_sub(days)
        .ok()
        .and_then(|day| day.to_zoned(TimeZone::UTC).ok())
    else {
        return Ok(0);
    };
    connection.execute(
        "DELETE FROM patron_searches WHERE made_at < ?1",
        [oldest.timestamp().as_millisecond()],
    )
}

fn keeps(connection: &Connection, patron: PatronId) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT 1 FROM patron_search_keepers WHERE patron_id = ?1")?
        .exists([patron.0])
}

fn kept(connection: &Connection, patron: PatronId) -> rusqlite::Result<Option<Vec<KeptSearch>>> {
    if !keeps(connection, patron)? {
        return Ok(None);
    }
    connection
        .prepare_cached(
            "SELECT address, said, found FROM patron_searches WHERE keeper_id = ?1
             ORDER BY made_at DESC, address",
        )?
        .query_map([patron.0], |row| {
            Ok(KeptSearch {
                address: row.get(0)?,
                said: row.get(1)?,
                found: usize::try_from(row.get::<_, i64>(2)?).unwrap_or_default(),
            })
        })?
        .collect::<rusqlite::Result<_>>()
        .map(Some)
}

fn unavailable(error: &dyn std::fmt::Display) -> PatronAccountError {
    PatronAccountError(error.to_string())
}

impl KeptSearches for ElzevirStore {
    fn keeps(&self, patron: PatronId) -> Result<bool, PatronAccountError> {
        self.readers()
            .read(|connection| keeps(connection, patron))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn kept(&self, patron: PatronId) -> Result<Option<Vec<KeptSearch>>, PatronAccountError> {
        self.readers()
            .read(|connection| kept(connection, patron))
            .map_err(|error: rusqlite::Error| unavailable(&error))
    }

    fn change(
        &self,
        command: KeptSearchCommand,
    ) -> Result<Result<(), PatronRefusal>, PatronAccountError> {
        // The patron acts, not a staff member (item 14).
        let pending = self
            .submit(WriteCommand::Patrons(PatronCommand::KeptSearches(command)))
            .map_err(|error| unavailable(&error))?;
        match pending.wait() {
            Ok(_) => Ok(Ok(())),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Ok(Err(refusal)),
            Err(failure) => Err(unavailable(&failure)),
        }
    }
}
