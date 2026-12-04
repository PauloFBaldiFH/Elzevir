// SPDX-License-Identifier: GPL-3.0-or-later
//! Local ISBN candidates for staff capture, using the catalog's existing match keys.

use elzevir_app::capture_lookup::{CaptureCatalog, LOCAL_LIMIT, LocalCandidate, LocalCandidates};
use elzevir_app::catalog::CatalogReadError;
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
