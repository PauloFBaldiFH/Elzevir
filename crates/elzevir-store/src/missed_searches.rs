// SPDX-License-Identifier: GPL-3.0-or-later
//! What the public searched for and did not find
//! (docs/specs/opac/searches-without-result.md): the counts written in one go, and the
//! terms staff may see.

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::missed_searches::{
    KeepMissedSearches, MissedSearchReader, MissedSearchesError, MissedTerm, SHOWN_FROM,
    TERMS_PER_DAY,
};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::writer::WriteTx;
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Adds the counts and deletes the days past their period. A new term of a day that already
/// has its limit is left out, also when the server started again that day.
pub(crate) fn keep(
    tx: &WriteTx<'_>,
    kept: &KeepMissedSearches,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    write(tx.connection(), kept).map_err(StoreError::from)?;
    Ok(WriteOutput::MissedSearchesKept)
}

fn write(connection: &Connection, kept: &KeepMissedSearches) -> rusqlite::Result<()> {
    let limit = i64::try_from(TERMS_PER_DAY).unwrap_or(i64::MAX);
    let mut more = connection.prepare_cached(
        "UPDATE missed_searches SET searches = searches + ?3 WHERE day = ?1 AND term = ?2",
    )?;
    let mut first = connection.prepare_cached(
        "INSERT INTO missed_searches (day, term, searches)
         SELECT ?1, ?2, ?3
         WHERE (SELECT count(*) FROM missed_searches WHERE day = ?1) < ?4",
    )?;
    for count in kept.counts.iter().filter(|count| count.day >= kept.before) {
        let day = count.day.to_string();
        if more.execute(params![day, count.term, count.searches])? == 0 {
            first.execute(params![day, count.term, count.searches, limit])?;
        }
    }
    connection.execute(
        "DELETE FROM missed_searches WHERE day < ?1",
        params![kept.before.to_string()],
    )?;
    Ok(())
}

/// The terms searched often enough to be shown since `?1`: the only place that reads them.
const SHOWN: &str = "SELECT term, sum(searches) AS total, count(*) AS days, max(day) AS last
     FROM missed_searches WHERE day >= ?1
     GROUP BY term HAVING total >= ?2";

impl MissedSearchReader for ElzevirStore {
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
                    "SELECT day FROM missed_searches ORDER BY day LIMIT 1",
                    [],
                    |row| day(row, 0),
                )
                .optional()
            })
            .map_err(|error: rusqlite::Error| MissedSearchesError(error.to_string()))
    }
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
