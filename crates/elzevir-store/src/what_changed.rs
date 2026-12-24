// SPDX-License-Identifier: GPL-3.0-or-later
//! The screens and choices each version of this installation had, on `SQLite`
//! (docs/specs/operations/what-changed.md, items 1 to 5).

use elzevir_app::what_changed::{
    Entry, EntryKind, KEPT_VERSIONS, Photograph, PhotographReadError, RecordPhotograph,
};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;
use crate::{ElzevirStore, WriteTx};

/// Records what the running version has, in place of what the same version had, and forgets
/// the versions gone back from and those past [`KEPT_VERSIONS`]. Koha keeps no such record:
/// `about.pl` only shows the release's text.
pub(crate) fn record(tx: &WriteTx<'_>, ask: &RecordPhotograph) -> rusqlite::Result<()> {
    let connection = tx.connection();
    for version in &ask.undone {
        connection.execute_cached(
            "DELETE FROM release_photographs WHERE version = ?1",
            [version],
        )?;
    }
    connection.execute_cached(
        "INSERT INTO release_photographs (version, first_at) VALUES (?1, ?2)
         ON CONFLICT (version) DO NOTHING",
        params![ask.photograph.version, ask.at.to_string()],
    )?;
    let id: i64 = connection.query_row(
        "SELECT id FROM release_photographs WHERE version = ?1",
        [&ask.photograph.version],
        |row| row.get(0),
    )?;
    connection.execute_cached("DELETE FROM release_entries WHERE photograph = ?1", [id])?;
    for entry in &ask.photograph.entries {
        connection.execute_cached(
            "INSERT INTO release_entries (photograph, kind, key, factory, english, portuguese)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                entry.kind.as_str(),
                entry.key,
                entry.factory,
                entry.english,
                entry.portuguese
            ],
        )?;
    }
    connection.execute_cached(
        "DELETE FROM release_photographs WHERE id NOT IN
             (SELECT id FROM release_photographs ORDER BY id DESC LIMIT ?1)",
        [i64::try_from(KEPT_VERSIONS).unwrap_or(i64::MAX)],
    )?;
    Ok(())
}

fn photograph(connection: &Connection, version: &str) -> rusqlite::Result<Option<Photograph>> {
    let Some(id) = connection
        .prepare_cached("SELECT id FROM release_photographs WHERE version = ?1")?
        .query_row([version], |row| row.get::<_, i64>(0))
        .optional()?
    else {
        return Ok(None);
    };
    let mut entries = connection
        .prepare_cached(
            "SELECT kind, key, factory, english, portuguese FROM release_entries
             WHERE photograph = ?1",
        )?
        .query_map([id], |row| {
            let kind: String = row.get(0)?;
            Ok(Entry {
                kind: EntryKind::from_name(&kind).ok_or_else(|| {
                    rusqlite::Error::InvalidColumnType(0, kind, rusqlite::types::Type::Text)
                })?,
                key: row.get(1)?,
                factory: row.get(2)?,
                english: row.get(3)?,
                portuguese: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    entries.sort();
    Ok(Some(Photograph {
        version: version.to_owned(),
        entries,
    }))
}

impl ElzevirStore {
    /// The versions this installation remembers, oldest first.
    ///
    /// # Errors
    /// When the database cannot be read.
    pub fn photographed_versions(&self) -> Result<Vec<String>, PhotographReadError> {
        self.readers()
            .read(|c| {
                c.prepare_cached("SELECT version FROM release_photographs ORDER BY id")?
                    .query_map([], |row| row.get(0))?
                    .collect()
            })
            .map_err(|error: rusqlite::Error| PhotographReadError(error.to_string()))
    }

    /// What `version` had, when this installation remembers it.
    ///
    /// # Errors
    /// When the database cannot be read.
    pub fn photograph(&self, version: &str) -> Result<Option<Photograph>, PhotographReadError> {
        self.readers()
            .read(|c| photograph(c, version))
            .map_err(|error: rusqlite::Error| PhotographReadError(error.to_string()))
    }
}
