// SPDX-License-Identifier: GPL-3.0-or-later
//! The records of the OAI-PMH repository (docs/specs/opac/oai-pmh.md, items 7 to 8a, 13
//! and 15).

use std::collections::BTreeMap;

use elzevir_app::oai::{Datestamp, OaiCatalog, OaiHeader, OaiSet, OaiUnavailable};
use elzevir_domain::catalog::InstanceId;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::ElzevirStore;
use crate::catalog::ReadFailure;

/// The headers from Instance `?1` on, each with its date and whether it goes out as deleted:
/// the Instances of the catalog and the ones that left it, whose line in the bin stays even
/// when nothing can bring them back (item 8a). A number is in one of the two tables only.
const HEADERS: &str = "SELECT i.id AS id, d.changed_at AS changed_at,
            EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = i.id) AS deleted
     FROM instances AS i JOIN instance_datestamps AS d ON d.instance_id = i.id
     WHERE i.id >= ?1 AND i.id <= ?2
     UNION ALL
     SELECT b.id, b.deleted_at, 1 FROM deleted_instances AS b WHERE b.id >= ?1 AND b.id <= ?2";

impl OaiCatalog for ElzevirStore {
    fn earliest(&self) -> Result<Option<Datestamp>, OaiUnavailable> {
        self.readers()
            .read(|c| {
                let earliest: Option<String> = c.query_row(
                    "SELECT min(at) FROM (SELECT min(changed_at) AS at FROM instance_datestamps
                                          UNION ALL
                                          SELECT min(deleted_at) FROM deleted_instances)",
                    [],
                    |row| row.get(0),
                )?;
                Ok::<_, ReadFailure>(earliest.and_then(|text| Datestamp::parse(&text)))
            })
            .map_err(unavailable)
    }

    fn header(&self, instance: InstanceId) -> Result<Option<OaiHeader>, OaiUnavailable> {
        self.readers()
            .read(|c| {
                Ok::<_, ReadFailure>(
                    c.prepare_cached(HEADERS)?
                        .query_row(params![instance.0, instance.0], header)
                        .optional()?
                        .flatten(),
                )
            })
            .map_err(unavailable)
    }

    fn headers(
        &self,
        from_id: i64,
        from: Option<&Datestamp>,
        until: Option<&Datestamp>,
        set: Option<&str>,
        limit: usize,
    ) -> Result<Vec<OaiHeader>, OaiUnavailable> {
        let from = from.map(Datestamp::as_str);
        let until = until.map(Datestamp::as_str);
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        self.readers()
            .read(|c| match set {
                Some(set) => headers_of_set(c, from_id, from, until, set, limit),
                None => headers(c, from_id, from, until, limit),
            })
            .map_err(unavailable)
    }

    fn sends_items(&self) -> Result<bool, OaiUnavailable> {
        self.readers()
            .read(crate::harvest_items::sent)
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn oai_sets(&self) -> Result<Vec<OaiSet>, OaiUnavailable> {
        self.readers()
            .read(crate::oai_sets::sets)
            .map_err(|error: rusqlite::Error| unavailable(error))
    }

    fn sets_of(
        &self,
        instances: &[InstanceId],
    ) -> Result<BTreeMap<InstanceId, Vec<String>>, OaiUnavailable> {
        self.readers()
            .read(|c| crate::oai_sets::specs_of(c, instances))
            .map_err(|error: rusqlite::Error| unavailable(error))
    }
}

fn headers(
    c: &Connection,
    from_id: i64,
    from: Option<&str>,
    until: Option<&str>,
    limit: i64,
) -> Result<Vec<OaiHeader>, ReadFailure> {
    let mut statement = c.prepare_cached(&format!(
        "SELECT id, changed_at, deleted FROM ({HEADERS})
         WHERE (?3 IS NULL OR changed_at >= ?3) AND (?4 IS NULL OR changed_at <= ?4)
         ORDER BY id LIMIT ?5"
    ))?;
    let rows = statement.query_map(params![from_id, i64::MAX, from, until, limit], header)?;
    let mut found = Vec::new();
    for row in rows {
        found.extend(row?);
    }
    Ok(found)
}

/// The same page for the records of the set `set` and of the ones below it, whether they
/// are in it or were (item 11c). A record in it carries its own date, which moved when it
/// entered; one that left, the date it left.
fn headers_of_set(
    c: &Connection,
    from_id: i64,
    from: Option<&str>,
    until: Option<&str>,
    set: &str,
    limit: i64,
) -> Result<Vec<OaiHeader>, ReadFailure> {
    let mut statement = c.prepare_cached(
        "SELECT id, changed_at, deleted FROM (
             SELECT r.instance_id AS id,
                    CASE WHEN r.present = 1 THEN coalesce(d.changed_at, b.deleted_at, r.changed_at)
                         ELSE r.changed_at END AS changed_at,
                    r.present = 0 OR i.id IS NULL
                        OR EXISTS (SELECT 1 FROM opac_hidden_instances h WHERE h.id = i.id)
                        AS deleted
             FROM (SELECT instance_id, max(present) AS present, max(changed_at) AS changed_at
                   FROM oai_set_records
                   WHERE instance_id >= ?1
                     AND set_id IN (SELECT id FROM oai_sets
                                    WHERE spec = ?5
                                       OR substr(spec, 1, length(?5) + 1) = ?5 || ':')
                   GROUP BY instance_id) AS r
             LEFT JOIN instances AS i ON i.id = r.instance_id
             LEFT JOIN instance_datestamps AS d ON d.instance_id = i.id
             LEFT JOIN deleted_instances AS b ON b.id = r.instance_id)
         WHERE (?2 IS NULL OR changed_at >= ?2) AND (?3 IS NULL OR changed_at <= ?3)
         ORDER BY id LIMIT ?4",
    )?;
    let rows = statement.query_map(params![from_id, from, until, limit, set], header)?;
    let mut found = Vec::new();
    for row in rows {
        found.extend(row?);
    }
    Ok(found)
}

/// A header; `None` when the stored time is not one (never written by the triggers).
fn header(row: &Row<'_>) -> rusqlite::Result<Option<OaiHeader>> {
    let instance = InstanceId(row.get(0)?);
    let changed_at: String = row.get(1)?;
    let deleted: bool = row.get(2)?;
    Ok(Datestamp::parse(&changed_at).map(|datestamp| OaiHeader {
        instance,
        datestamp,
        deleted,
    }))
}

fn unavailable(error: impl std::fmt::Display) -> OaiUnavailable {
    OaiUnavailable(error.to_string())
}
