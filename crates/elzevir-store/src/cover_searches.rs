// SPDX-License-Identifier: GPL-3.0-or-later
//! The searches of covers without an ISBN (docs/specs/catalog/covers.md, items 30 and 31):
//! the Instances due, and what each search found.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::cover_lookup::search::{LastSearch, SearchCandidate, SearchCandidates, Searched};
use elzevir_app::cover_lookup::{FoundCover, remembered_from};
use elzevir_app::covers::CoverError;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use jiff::Timestamp;
use rusqlite::{Connection, params};

use crate::covers::{add, order, settle};
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Keeps when each Instance was searched and with which values, and the covers found for
/// Instances that still have no cover and no outside address; returns how many covers
/// were kept.
pub(crate) fn keep(
    connection: &Connection,
    results: &[Searched],
    at: Timestamp,
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let mut kept = 0;
    for searched in results {
        let instance = searched.instance;
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ?1)",
                params![instance.0],
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        // The Instance was removed while the run searched it.
        if !exists {
            continue;
        }
        let from = remembered_from(at, searched.found.is_some(), searched.partial);
        connection
            .execute(
                "INSERT INTO cover_searches (instance_id, fingerprint, searched_at, blocked)
                 VALUES (?1, ?2, ?3, 0)
                 ON CONFLICT (instance_id) DO UPDATE SET
                     blocked = CASE WHEN fingerprint = excluded.fingerprint
                                    THEN blocked ELSE 0 END,
                     fingerprint = excluded.fingerprint, searched_at = excluded.searched_at",
                params![instance.0, searched.fingerprint, from.as_second()],
            )
            .map_err(StoreError::from)?;
        let Some(FoundCover::Kept { cover, source }) = &searched.found else {
            continue;
        };
        // The library may have sent a cover, or a lookup found an address, meanwhile.
        let linked: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM cover_links WHERE instance_id = ?1)",
                params![instance.0],
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        if linked
            || !order(connection, instance)
                .map_err(StoreError::from)?
                .is_empty()
        {
            continue;
        }
        let id = add(connection, instance, cover, source.clone(), None, at)?;
        settle(connection, instance, &[id]).map_err(StoreError::from)?;
        kept += 1;
    }
    Ok(kept)
}

/// A candidate's row before its ISBNs are read.
struct Row {
    instance: InstanceId,
    title: String,
    publisher: Option<String>,
    date: Option<String>,
    author: Option<String>,
    fingerprint: Option<String>,
    searched_at: Option<i64>,
    blocked: Option<bool>,
}

fn candidates(
    connection: &Connection,
    after: Option<InstanceId>,
    limit: usize,
) -> Result<Vec<SearchCandidate>, StoreError> {
    let mut listed = connection.prepare_cached(
        "SELECT instances.id, instances.title, instances.publisher, instances.date,
                (SELECT agents.heading FROM contributions
                 JOIN agents ON agents.id = contributions.agent_id
                 WHERE contributions.work_id = instances.work_id
                   AND contributions.is_primary = 1
                 ORDER BY contributions.position LIMIT 1),
                search.fingerprint, search.searched_at, search.blocked
         FROM instances
         LEFT JOIN cover_searches AS search ON search.instance_id = instances.id
         WHERE instances.id > ?1
           AND instances.publisher IS NOT NULL AND instances.date IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM covers WHERE instance_id = instances.id)
           AND NOT EXISTS (SELECT 1 FROM cover_links WHERE instance_id = instances.id)
         ORDER BY instances.id LIMIT ?2",
    )?;
    let rows = listed
        .query_map(
            params![
                after.map_or(0, |instance| instance.0),
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok(Row {
                    instance: InstanceId(row.get(0)?),
                    title: row.get(1)?,
                    publisher: row.get(2)?,
                    date: row.get(3)?,
                    author: row.get(4)?,
                    fingerprint: row.get(5)?,
                    searched_at: row.get(6)?,
                    blocked: row.get(7)?,
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let isbn = i64::from(IdentifierKind::Isbn.code());
    let mut values = connection.prepare_cached(
        "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2
         ORDER BY position",
    )?;
    let mut found = Vec::with_capacity(rows.len());
    for row in rows {
        let isbns = values
            .query_map(params![row.instance.0, isbn], |value| value.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let last = match (row.fingerprint, row.searched_at) {
            (Some(fingerprint), Some(at)) => Some(LastSearch {
                fingerprint,
                at: Timestamp::from_second(at).map_err(|e| StoreError::Sqlite(e.to_string()))?,
                blocked: row.blocked.unwrap_or(false),
            }),
            _ => None,
        };
        found.push(SearchCandidate {
            instance: row.instance,
            isbns,
            title: row.title,
            author: row.author,
            publisher: row.publisher,
            date: row.date,
            last,
        });
    }
    Ok(found)
}

impl SearchCandidates for ElzevirStore {
    fn search_candidates(
        &self,
        after: Option<InstanceId>,
        limit: usize,
    ) -> Result<Vec<SearchCandidate>, CoverError> {
        self.readers()
            .read(|c| candidates(c, after, limit))
            .map_err(|e| CoverError::Unavailable(e.to_string()))
    }
}
