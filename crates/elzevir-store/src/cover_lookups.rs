// SPDX-License-Identifier: GPL-3.0-or-later
//! The lookups of covers in outside sources (docs/specs/catalog/covers.md, items 20 to
//! 27): which Instances are candidates, and what a batch found: kept covers and outside
//! addresses.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::cover_lookup::{
    CoverCandidate, CoverCandidates, CoverLink, FoundCover, LastLookup, Looked, remembered_from,
};
use elzevir_app::cover_sketch::CoverSketch;
use elzevir_app::covers::CoverError;
use elzevir_domain::catalog::{IdentifierKind, InstanceId};
use jiff::Timestamp;
use rusqlite::{Connection, params};

use crate::covers::{add, bump, order, settle};
use crate::{CommandFailed, ElzevirStore, StoreError};

/// Keeps when each Instance was looked up and by which ISBN, and the covers found for
/// Instances that still have none; returns how many covers were kept.
pub(crate) fn keep(
    connection: &Connection,
    results: &[Looked],
    at: Timestamp,
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let mut kept = 0;
    for looked in results {
        let exists: bool = connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM instances WHERE id = ?1)",
                params![looked.instance.0],
                |row| row.get(0),
            )
            .map_err(StoreError::from)?;
        // The Instance was removed while the run looked it up.
        if !exists {
            continue;
        }
        let from = remembered_from(at, looked.found.is_some(), looked.partial);
        connection
            .execute(
                "INSERT INTO cover_lookups (instance_id, isbn, looked_at, blocked)
                 VALUES (?1, ?2, ?3, 0)
                 ON CONFLICT (instance_id) DO UPDATE SET
                     blocked = CASE WHEN isbn = excluded.isbn THEN blocked ELSE 0 END,
                     isbn = excluded.isbn, looked_at = excluded.looked_at",
                params![looked.instance.0, looked.isbn, from.as_second()],
            )
            .map_err(StoreError::from)?;
        // The library may have sent a cover while the run looked.
        if !order(connection, looked.instance)
            .map_err(StoreError::from)?
            .is_empty()
        {
            continue;
        }
        match &looked.found {
            Some(FoundCover::Kept { cover, source }) => {
                let id = add(connection, looked.instance, cover, source.clone(), None, at)?;
                settle(connection, looked.instance, &[id]).map_err(StoreError::from)?;
                kept += 1;
            }
            Some(FoundCover::Link(link)) => {
                link_to(connection, looked.instance, link, at).map_err(StoreError::from)?;
                kept += 1;
            }
            // Its own source may be the one that could not be asked, so the address stays.
            None if looked.partial => {}
            // An address the source no longer has is dropped (covers.md, item 27).
            None => {
                let dropped = connection
                    .execute(
                        "DELETE FROM cover_links WHERE instance_id = ?1",
                        params![looked.instance.0],
                    )
                    .map_err(StoreError::from)?;
                if dropped > 0 {
                    bump(connection, looked.instance).map_err(StoreError::from)?;
                }
            }
        }
    }
    Ok(kept)
}

/// Keeps `link` as the outside address of `instance`, with a new version for the
/// Instance when the address or its sketch changed.
fn link_to(
    connection: &Connection,
    instance: InstanceId,
    link: &CoverLink,
    at: Timestamp,
) -> rusqlite::Result<()> {
    let changed = connection.execute(
        "INSERT INTO cover_links (instance_id, source, address, found_at, sketch)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (instance_id) DO UPDATE SET
             source = excluded.source, address = excluded.address,
             found_at = excluded.found_at, sketch = excluded.sketch
         WHERE source <> excluded.source OR address <> excluded.address
            OR sketch IS NOT excluded.sketch",
        params![
            instance.0,
            link.source().as_str(),
            link.address(),
            at.as_second(),
            link.sketch().map(CoverSketch::as_str)
        ],
    )?;
    if changed > 0 {
        bump(connection, instance)?;
    }
    Ok(())
}

fn candidates(
    connection: &Connection,
    after: Option<InstanceId>,
    limit: usize,
) -> Result<Vec<CoverCandidate>, StoreError> {
    let isbn = i64::from(IdentifierKind::Isbn.code());
    let mut listed = connection.prepare_cached(
        "SELECT instances.id, lookup.isbn, lookup.looked_at, lookup.blocked
         FROM instances LEFT JOIN cover_lookups AS lookup ON lookup.instance_id = instances.id
         WHERE instances.id > ?1
           AND EXISTS (SELECT 1 FROM instance_identifiers
                       WHERE instance_id = instances.id AND kind = ?2)
           AND NOT EXISTS (SELECT 1 FROM covers WHERE instance_id = instances.id)
         ORDER BY instances.id LIMIT ?3",
    )?;
    let rows = listed
        .query_map(
            params![
                after.map_or(0, |instance| instance.0),
                isbn,
                i64::try_from(limit).unwrap_or(i64::MAX)
            ],
            |row| {
                Ok((
                    InstanceId(row.get(0)?),
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                    row.get::<_, Option<bool>>(3)?,
                ))
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut values = connection.prepare_cached(
        "SELECT value FROM instance_identifiers WHERE instance_id = ?1 AND kind = ?2
         ORDER BY position",
    )?;
    let mut found = Vec::with_capacity(rows.len());
    for (instance, last_isbn, looked_at, blocked) in rows {
        let isbns = values
            .query_map(params![instance.0, isbn], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let last = match (last_isbn, looked_at) {
            (Some(isbn), Some(at)) => Some(LastLookup {
                isbn,
                at: Timestamp::from_second(at).map_err(|e| StoreError::Sqlite(e.to_string()))?,
                blocked: blocked.unwrap_or(false),
            }),
            _ => None,
        };
        found.push(CoverCandidate {
            instance,
            isbns,
            last,
        });
    }
    Ok(found)
}

impl CoverCandidates for ElzevirStore {
    fn candidates(
        &self,
        after: Option<InstanceId>,
        limit: usize,
    ) -> Result<Vec<CoverCandidate>, CoverError> {
        self.readers()
            .read(|c| candidates(c, after, limit))
            .map_err(|e| CoverError::Unavailable(e.to_string()))
    }
}
