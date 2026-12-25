// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public searched for and did not find
//! (docs/specs/opac/searches-without-result.md): the counts written in one go, and the
//! terms staff may see.

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::missed_searches::{
    KeepMissedSearches, MissedSearchBook, MissedSearchCommand, MissedSearchFailed,
    MissedSearchesError, MissedTerm, NoiseTerm, SHOWN_FROM, TERMS_PER_DAY,
};
use elzevir_app::staff::StaffId;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Applies one change of the searches without a result.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &MissedSearchCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    match command {
        MissedSearchCommand::Keep(kept) => write(connection, kept),
        MissedSearchCommand::MarkNoise { term, on } => mark(connection, term, *on),
        MissedSearchCommand::CountAgain { term } => connection
            .execute("DELETE FROM missed_search_noise WHERE term = ?1", [term])
            .map(|_| ()),
    }
    .map_err(StoreError::from)?;
    Ok(WriteOutput::MissedSearchesKept)
}

/// Forgets the counts of `term` and stops counting it until the mark expires.
fn mark(connection: &Connection, term: &str, on: Date) -> rusqlite::Result<()> {
    connection.execute("DELETE FROM missed_searches WHERE term = ?1", [term])?;
    connection.execute(
        "INSERT INTO missed_search_noise (term, day) VALUES (?1, ?2)
         ON CONFLICT (term) DO UPDATE SET day = excluded.day",
        params![term, on.to_string()],
    )?;
    Ok(())
}

/// Adds the counts and deletes the days and the marks past their period. A new term of a
/// day that already has its limit is left out, also when the server started again that day,
/// and so is noise.
fn write(connection: &Connection, kept: &KeepMissedSearches) -> rusqlite::Result<()> {
    let limit = i64::try_from(TERMS_PER_DAY).unwrap_or(i64::MAX);
    let mut more = connection.prepare_cached(
        "UPDATE missed_searches SET searches = searches + ?3 WHERE day = ?1 AND term = ?2",
    )?;
    let mut first = connection.prepare_cached(
        "INSERT INTO missed_searches (day, term, searches)
         SELECT ?1, ?2, ?3
         WHERE (SELECT count(*) FROM missed_searches WHERE day = ?1) < ?4
           AND NOT EXISTS (SELECT 1 FROM missed_search_noise WHERE term = ?2)",
    )?;
    for count in kept.counts.iter().filter(|count| count.day >= kept.before) {
        let day = count.day.to_string();
        if more.execute(params![day, count.term, count.searches])? == 0 {
            first.execute(params![day, count.term, count.searches, limit])?;
        }
    }
    let before = kept.before.to_string();
    connection.execute("DELETE FROM missed_searches WHERE day < ?1", [&before])?;
    connection.execute("DELETE FROM missed_search_noise WHERE day < ?1", [&before])?;
    Ok(())
}

/// The terms searched often enough to be shown since `?1`: the only place that reads them.
const SHOWN: &str = "SELECT term, sum(searches) AS total, count(*) AS days, max(day) AS last
     FROM missed_searches WHERE day >= ?1
     GROUP BY term HAVING total >= ?2";

impl MissedSearchBook for ElzevirStore {
    fn set_noise(
        &self,
        actor: StaffId,
        term: String,
        on: Option<Date>,
    ) -> Result<(), MissedSearchFailed> {
        let command = match on {
            Some(on) => MissedSearchCommand::MarkNoise { term, on },
            None => MissedSearchCommand::CountAgain { term },
        };
        let written = self
            .submit_as(actor.0, WriteCommand::MissedSearches(command))
            .map_err(|_| MissedSearchFailed::Unavailable)?
            .wait();
        match written {
            Ok(_) => Ok(()),
            Err(CommandFailed::Rejected(WriteRefusal::NotPermitted(_))) => {
                Err(MissedSearchFailed::NotPermitted)
            }
            Err(_) => Err(MissedSearchFailed::Unavailable),
        }
    }

    fn noise_terms(&self) -> Result<Vec<NoiseTerm>, MissedSearchesError> {
        self.readers()
            .read(|c| {
                c.prepare_cached("SELECT term, day FROM missed_search_noise ORDER BY term")?
                    .query_map([], |row| {
                        Ok(NoiseTerm {
                            term: row.get(0)?,
                            marked: day(row, 1)?,
                        })
                    })?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| MissedSearchesError(error.to_string()))
    }

    fn missed_terms(
        &self,
        since: Date,
        skip: usize,
        limit: usize,
    ) -> Result<(Vec<MissedTerm>, usize), MissedSearchesError> {
        let since = since.to_string();
        let shown_from = i64::try_from(SHOWN_FROM).unwrap_or(i64::MAX);
        let [limit, skip] = [limit, skip].map(|value| i64::try_from(value).unwrap_or(i64::MAX));
        self.readers()
            .read(|c| {
                let terms = c
                    .prepare_cached(&format!(
                        "{SHOWN} ORDER BY total DESC, last DESC, term LIMIT ?3 OFFSET ?4"
                    ))?
                    .query_map(params![since, shown_from, limit, skip], |row| {
                        Ok(MissedTerm {
                            term: row.get(0)?,
                            searches: count(row, 1)?,
                            days: count(row, 2)?,
                            last: day(row, 3)?,
                        })
                    })?
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                let all: i64 = c.query_row(
                    &format!("SELECT count(*) FROM ({SHOWN})"),
                    params![since, shown_from],
                    |row| row.get(0),
                )?;
                Ok((terms, usize::try_from(all).unwrap_or_default()))
            })
            .map_err(|error: rusqlite::Error| MissedSearchesError(error.to_string()))
    }

    fn oldest_missed_day(&self) -> Result<Option<Date>, MissedSearchesError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT day FROM missed_searches
                     UNION ALL SELECT day FROM missed_search_noise
                     ORDER BY day LIMIT 1",
                    [],
                    |row| day(row, 0),
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| MissedSearchesError(error.to_string()))
    }

    fn missed_before(&self, day: Date) -> Result<u64, MissedSearchesError> {
        self.readers()
            .read(|c| {
                c.query_row(
                    "SELECT count(*) FROM (SELECT term FROM missed_searches WHERE day < ?1
                                           UNION SELECT term FROM missed_search_noise WHERE day < ?1)",
                    [day.to_string()],
                    |row| count(row, 0),
                )
            })
            .map_err(|error: rusqlite::Error| MissedSearchesError(error.to_string()))
    }
}

/// Adds how many days they are kept, empty until the library chooses (item 19).
pub(crate) fn add_days_column(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'missed_search_days')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN missed_search_days INTEGER
                 CHECK (missed_search_days BETWEEN 0 AND 365);",
        )?;
    }
    Ok(())
}

fn count(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<u64> {
    row.get::<_, i64>(column)
        .map(|value| u64::try_from(value).unwrap_or_default())
}

fn day(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Date> {
    row.get::<_, String>(column)?.parse().map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(error),
        )
    })
}
