// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.change_saved_search`: searches the team saves under a name
//! (docs/specs/catalog/advanced-search.md, items 54 to 56).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::listing::sort_key;
use elzevir_app::saved_searches::{
    SavedSearch, SavedSearchChange, SavedSearchId, SavedSearchRefusal, checked,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

fn refusal(refusal: SavedSearchRefusal) -> CommandFailed<WriteRefusal> {
    refused(CatalogRefusal::SavedSearch(refusal))
}

/// `catalog.change_saved_search`. It touches no record, so the work lists never show it.
pub(crate) fn change_saved_search(
    tx: &WriteTx<'_>,
    change: &SavedSearchChange,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let change = checked(change.clone()).map_err(refusal)?;
    if let Some(search) = change.search() {
        known(connection, search)?;
    }
    let search = match change {
        SavedSearchChange::Create { name, address } => {
            if name_taken(connection, &name, None)? {
                return Err(refusal(SavedSearchRefusal::NameTaken));
            }
            connection
                .execute(
                    "INSERT INTO saved_searches (name, address) VALUES (?1, ?2)",
                    params![name, address],
                )
                .map_err(StoreError::from)?;
            return Ok(CatalogOutput::SavedSearchChanged(SavedSearchId(
                connection.last_insert_rowid(),
            )));
        }
        SavedSearchChange::Rename { search, name } => {
            if name_taken(connection, &name, Some(search))? {
                return Err(refusal(SavedSearchRefusal::NameTaken));
            }
            connection
                .execute(
                    "UPDATE saved_searches SET name = ?2, row_version = row_version + 1
                     WHERE id = ?1",
                    params![search.0, name],
                )
                .map_err(StoreError::from)?;
            search
        }
        SavedSearchChange::Replace { search, address } => {
            connection
                .execute(
                    "UPDATE saved_searches SET address = ?2, row_version = row_version + 1
                     WHERE id = ?1",
                    params![search.0, address],
                )
                .map_err(StoreError::from)?;
            search
        }
        SavedSearchChange::Delete { search } => {
            connection
                .execute(
                    "DELETE FROM saved_searches WHERE id = ?1",
                    params![search.0],
                )
                .map_err(StoreError::from)?;
            search
        }
    };
    Ok(CatalogOutput::SavedSearchChanged(search))
}

/// Whether a saved search other than `own` has `name`, case aside in any script.
fn name_taken(
    connection: &Connection,
    name: &str,
    own: Option<SavedSearchId>,
) -> Result<bool, StoreError> {
    let wanted = name.to_lowercase();
    let mut statement = connection.prepare_cached("SELECT id, name FROM saved_searches")?;
    let names = statement.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    for stored in names {
        let (id, stored) = stored?;
        if Some(SavedSearchId(id)) != own && stored.to_lowercase() == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}

fn known(
    connection: &Connection,
    search: SavedSearchId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let found = connection
        .query_row(
            "SELECT 1 FROM saved_searches WHERE id = ?1",
            params![search.0],
            |_| Ok(()),
        )
        .optional()
        .map_err(StoreError::from)?;
    found.ok_or_else(|| refusal(SavedSearchRefusal::Unknown))
}

/// Every saved search, in name order with case and accents aside (SQLite's `NOCASE`
/// would put `Ávidos` after `Poesia`).
pub(crate) fn saved_searches(c: &Connection) -> Result<Vec<SavedSearch>, rusqlite::Error> {
    let mut statement = c.prepare_cached("SELECT id, name, address FROM saved_searches")?;
    let mut searches = statement
        .query_map([], |row| {
            Ok(SavedSearch {
                id: SavedSearchId(row.get(0)?),
                name: row.get(1)?,
                address: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    searches.sort_by_cached_key(|search| (sort_key(&search.name), search.id));
    Ok(searches)
}
