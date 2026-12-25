// SPDX-License-Identifier: GPL-3.0-or-later
//! The last discovery of servers to copy records from
//! (docs/specs/catalog/copy-cataloging.md, items 41 to 41e).

use elzevir_app::server_discovery::{
    Candidate, Discovered, Discoveries, DiscoveryCommand, NextStep, Outcome, Progress, RunState,
    server_key, shared_name,
};
use elzevir_app::source_servers::{ServerEntry, ServerError};
use jiff::Timestamp;
use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use crate::ElzevirStore;

/// Applies `command`. What a step brings after a pause is kept, and a test of a server that
/// a new start forgot changes nothing.
pub(crate) fn apply(db: &Connection, command: &DiscoveryCommand) -> rusqlite::Result<()> {
    match command {
        DiscoveryCommand::Start { countries } => {
            db.execute("DELETE FROM discovered_servers", [])?;
            db.execute(
                "INSERT OR REPLACE INTO server_discovery
                     (id, state, started, countries, pages, pages_failed)
                 VALUES (1, 'running', strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?1, 0, 0)",
                [countries.join(",")],
            )?;
        }
        DiscoveryCommand::Pause => turn(db, RunState::Running, RunState::Paused)?,
        DiscoveryCommand::Resume => turn(db, RunState::Paused, RunState::Running)?,
        DiscoveryCommand::Finished => turn(db, RunState::Running, RunState::Finished)?,
        DiscoveryCommand::PageRead { page, found } => {
            let page = i64::try_from(*page).unwrap_or(i64::MAX);
            let read = db.execute(
                "UPDATE server_discovery SET pages = pages + 1, pages_failed = pages_failed + ?2
                 WHERE pages = ?1",
                params![page, found.is_none()],
            )?;
            if read == 1 {
                for candidate in found.iter().flatten() {
                    keep(db, candidate)?;
                }
            }
        }
        DiscoveryCommand::Tested { key, verdict, day } => {
            db.execute(
                "UPDATE discovered_servers SET outcome = ?2, verdict = ?3, checked = ?4
                 WHERE key = ?1",
                params![
                    key,
                    Outcome::of(verdict).as_str(),
                    json(verdict)?,
                    day.to_string()
                ],
            )?;
        }
    }
    Ok(())
}

fn turn(db: &Connection, from: RunState, to: RunState) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE server_discovery SET state = ?2 WHERE state = ?1",
        [from.as_str(), to.as_str()],
    )?;
    Ok(())
}

/// Keeps a server found, or counts more libraries for one that another page had.
fn keep(db: &Connection, candidate: &Candidate) -> rusqlite::Result<()> {
    let key = server_key(&candidate.entry);
    let mut entry = candidate.entry.clone();
    let known: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM discovered_servers WHERE key = ?1)",
        [&key],
        |row| row.get(0),
    )?;
    if known {
        entry.name = shared_name(&entry);
    }
    let libraries = i64::try_from(candidate.names.len().max(1)).unwrap_or(i64::MAX);
    let place = candidate.places.first().map_or("", String::as_str);
    db.execute(
        "INSERT INTO discovered_servers (key, entry, libraries, place) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (key) DO UPDATE SET entry = excluded.entry,
             libraries = libraries + excluded.libraries",
        params![key, json(&entry)?, libraries, place],
    )?;
    Ok(())
}

fn json(value: &impl serde::Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

fn unknown(column: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        Type::Text,
        format!("unknown {column} in the discovery of servers").into(),
    )
}

fn parsed<T: serde::de::DeserializeOwned>(row: &Row<'_>, column: &str) -> rusqlite::Result<T> {
    let text: String = row.get(column)?;
    serde_json::from_str(&text).map_err(|_| unknown(column))
}

fn count(row: &Row<'_>, column: &str) -> rusqlite::Result<usize> {
    let count: i64 = row.get(column)?;
    usize::try_from(count).map_err(|_| unknown(column))
}

fn progress(db: &Connection) -> rusqlite::Result<Option<Progress>> {
    let run = db
        .prepare_cached("SELECT * FROM server_discovery")?
        .query_row([], |row| {
            let state: String = row.get("state")?;
            let started: String = row.get("started")?;
            let countries: String = row.get("countries")?;
            Ok(Progress {
                state: RunState::from_name(&state).ok_or_else(|| unknown("state"))?,
                started: started
                    .parse::<Timestamp>()
                    .map_err(|_| unknown("started"))?,
                countries: countries
                    .split(',')
                    .filter(|country| !country.is_empty())
                    .map(str::to_owned)
                    .collect(),
                pages: count(row, "pages")?,
                pages_failed: count(row, "pages_failed")?,
                servers: 0,
                tested: std::collections::BTreeMap::new(),
            })
        })
        .optional()?;
    let Some(mut run) = run else { return Ok(None) };
    let mut sums = db.prepare_cached(
        "SELECT outcome, COUNT(*) AS servers FROM discovered_servers GROUP BY outcome",
    )?;
    let mut rows = sums.query([])?;
    while let Some(row) = rows.next()? {
        let servers = count(row, "servers")?;
        run.servers = run.servers.saturating_add(servers);
        if let Some(outcome) = row.get::<_, Option<String>>("outcome")? {
            let outcome = Outcome::from_name(&outcome).ok_or_else(|| unknown("outcome"))?;
            run.tested.insert(outcome, servers);
        }
    }
    Ok(Some(run))
}

fn next_step(db: &Connection) -> rusqlite::Result<Option<NextStep>> {
    let pages: Option<usize> = db
        .prepare_cached("SELECT pages FROM server_discovery WHERE state = 'running'")?
        .query_row([], |row| count(row, "pages"))
        .optional()?;
    let Some(pages) = pages else { return Ok(None) };
    if pages < Progress::all_pages() {
        return Ok(Some(NextStep::Page(pages)));
    }
    let next: Option<ServerEntry> = db
        .prepare_cached(
            "SELECT entry FROM discovered_servers WHERE outcome IS NULL ORDER BY key LIMIT 1",
        )?
        .query_row([], |row| parsed(row, "entry"))
        .optional()?;
    Ok(Some(next.map_or(NextStep::Finish, |entry| {
        NextStep::Server(Box::new(entry))
    })))
}

fn discovered(db: &Connection, outcome: Outcome) -> rusqlite::Result<Vec<Discovered>> {
    let mut found: Vec<Discovered> = db
        .prepare_cached("SELECT * FROM discovered_servers WHERE outcome = ?1")?
        .query_map([outcome.as_str()], |row| {
            let checked: String = row.get("checked")?;
            Ok(Discovered {
                entry: parsed(row, "entry")?,
                libraries: count(row, "libraries")?,
                place: row.get("place")?,
                verdict: parsed(row, "verdict")?,
                checked: checked.parse().map_err(|_| unknown("checked"))?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    found.sort_by_cached_key(|one| {
        let country = one.entry.country.clone();
        (country.is_none(), country, one.entry.name.to_lowercase())
    });
    Ok(found)
}

impl Discoveries for ElzevirStore {
    fn progress(&self) -> Result<Option<Progress>, ServerError> {
        self.readers()
            .read(progress)
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }

    fn next_step(&self) -> Result<Option<NextStep>, ServerError> {
        self.readers()
            .read(next_step)
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }

    fn discovered(&self, outcome: Outcome) -> Result<Vec<Discovered>, ServerError> {
        self.readers()
            .read(|db| discovered(db, outcome))
            .map_err(|_: rusqlite::Error| ServerError::Unavailable)
    }
}
