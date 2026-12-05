// SPDX-License-Identifier: GPL-3.0-or-later
//! Local ISBN candidates for staff capture, using the catalog's existing match keys.

use elzevir_app::capture_lookup::{CaptureCatalog, LOCAL_LIMIT, LocalCandidate, LocalCandidates};
use elzevir_app::capture_matches::{CaptureMatches, FinalIsbns, MatchSnapshot, ReviewedMatch};
use elzevir_app::catalog::CatalogReadError;
use elzevir_domain::catalog::WorkId;
use elzevir_domain::catalog::{InstanceId, MatchRule};
use rusqlite::params;

use crate::ElzevirStore;

impl CaptureCatalog for ElzevirStore {
    fn isbn_candidates(&self, isbn: &str) -> Result<LocalCandidates, CatalogReadError> {
        self.readers()
            .read(|conn| {
                let mut query = conn.prepare_cached(
                    "SELECT k.instance_id, i.title FROM match_keys k
                 JOIN instances i ON i.id = k.instance_id
                 WHERE k.rule = ?1 AND k.key = ?2 ORDER BY k.instance_id LIMIT ?3",
                )?;
                let rows = query.query_map(
                    params![MatchRule::Isbn.code(), isbn, LOCAL_LIMIT + 1],
                    |row| {
                        Ok(LocalCandidate {
                            instance: InstanceId(row.get(0)?),
                            title: row.get(1)?,
                        })
                    },
                )?;
                let mut records = rows.collect::<rusqlite::Result<Vec<_>>>()?;
                let limit = LOCAL_LIMIT as usize;
                let has_more = records.len() > limit;
                records.truncate(limit);
                Ok(LocalCandidates { records, has_more })
            })
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }
}

impl CaptureMatches for ElzevirStore {
    fn capture_matches(&self, isbns: &FinalIsbns) -> Result<MatchSnapshot, CatalogReadError> {
        self.readers().read(|conn| final_matches(conn, isbns))
    }
}

/// Also usable on the writer's connection inside its confirmation savepoint.
pub(crate) fn final_matches(
    conn: &rusqlite::Connection,
    isbns: &FinalIsbns,
) -> Result<MatchSnapshot, CatalogReadError> {
    let keys = serde_json::to_string(isbns.keys()).map_err(|e| CatalogReadError(e.to_string()))?;
    let read = || -> rusqlite::Result<Vec<ReviewedMatch>> {
        let mut query = conn.prepare_cached(
            "SELECT i.id, i.row_version, w.id, w.row_version, i.title
             FROM instances i JOIN works w ON w.id = i.work_id
             WHERE i.id IN (SELECT k.instance_id FROM match_keys k
                 WHERE k.rule = ?1 AND k.key IN (SELECT value FROM json_each(?2)))
             ORDER BY i.id LIMIT ?3",
        )?;
        query
            .query_map(
                params![MatchRule::Isbn.code(), keys, LOCAL_LIMIT + 1],
                |row| {
                    Ok(ReviewedMatch {
                        instance: InstanceId(row.get(0)?),
                        instance_revision: row.get(1)?,
                        work: WorkId(row.get(2)?),
                        work_revision: row.get(3)?,
                        title: row.get(4)?,
                    })
                },
            )?
            .collect()
    };
    let mut candidates = read().map_err(|e| CatalogReadError(e.to_string()))?;
    let truncated = candidates.len() > LOCAL_LIMIT as usize;
    candidates.truncate(LOCAL_LIMIT as usize);
    Ok(MatchSnapshot {
        isbns: isbns.clone(),
        candidates,
        truncated,
    })
}
